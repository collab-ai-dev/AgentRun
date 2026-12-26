//! The protobuf generation: which schemas each wire crate is generated from, with what
//! configuration, and the driver that runs the vendored `protoc`, `prost-build` and
//! `tonic-prost-build` over them.
//!
//! Every crate's generated code lands in its checked-in directory `src/generated/` with a
//! manifest over the schemas, this generator and the generated files, and the crate gets the
//! build script that checks the manifest. Nothing here depends on the host beyond the vendored
//! `protoc`; the same inputs give the same bytes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use prost::Message as _;
use prost_build::Module;
use prost_types::{FileDescriptorProto, FileDescriptorSet};
use snafu::{OptionExt, ResultExt, ensure};

use crate::error::{
    DescriptorSetSnafu, GenerateSnafu, MissingSchemaSnafu, ProtocFailedSnafu, ProtocMissingSnafu,
    ProtocRunSnafu, ReadSnafu, Result, TempDirSnafu,
};
use crate::manifest::{GeneratedManifest, MANIFEST_FILE, label};

/// The directories of canonical schemas, relative to the repository root. Each is an include
/// root: a schema imports another by its file name.
pub const SCHEMA_DIRS: [&str; 2] = ["specs/proto", "crates/runtime/node-channel/proto"];

/// A crate's checked-in directory of generated files, relative to the crate.
pub const GENERATED_DIR: &str = "src/generated";

/// The crate's own schemas and their imports, compiled, without source information: what a test
/// or a reflection service reads the generated messages through.
pub const DESCRIPTOR_SET_FILE: &str = "file_descriptor_set.bin";

/// The build script every generated crate gets: it checks the manifest and writes nothing.
pub const BUILD_SCRIPT: &str = include_str!("../templates/build.rs");

/// The generator's own files whose change changes what it writes, relative to the repository
/// root. Each generated crate's manifest covers them.
pub const GENERATOR_SOURCES: [&str; 3] = [
    "crates/tools/codegen/src/generate.rs",
    "crates/tools/codegen/src/manifest.rs",
    "crates/tools/codegen/templates/build.rs",
];

/// One crate whose protobuf code is generated.
#[derive(Clone, Copy, Debug)]
pub struct GeneratedCrate {
    /// The crate's directory, relative to the repository root.
    pub dir: &'static str,
    /// The schema files whose code this crate holds, by the name `protoc` gives them.
    pub schemas: &'static [&'static str],
    /// Whether gRPC clients and servers are generated for the schemas' services.
    pub services: bool,
    /// Whether every map is a `BTreeMap`, so an encoding never varies with map order.
    pub ordered_maps: bool,
    /// Packages another crate holds, by protobuf path and Rust path.
    pub extern_paths: &'static [(&'static str, &'static str)],
    /// Fields generated as `bytes::Bytes`, so a frame's payload is never copied.
    pub bytes: &'static [&'static str],
    /// Whether the crate's descriptor set is written beside its code.
    pub descriptor_set: bool,
    /// Messages that hold a secret: the crate writes their `Debug` itself.
    pub hidden: &'static [&'static str],
}

/// Every generated crate. The fact plane's packages are generated once, in the fact wire, and
/// the placement protocol refers to them by extern path.
pub const CRATES: [GeneratedCrate; 4] = [
    GeneratedCrate {
        dir: "crates/common/fact-wire",
        schemas: &["common.proto", "facts.proto"],
        services: true,
        ordered_maps: true,
        extern_paths: &[],
        bytes: &[],
        descriptor_set: true,
        hidden: &[],
    },
    GeneratedCrate {
        dir: "crates/common/placement-wire",
        schemas: &["placement.proto"],
        services: true,
        ordered_maps: true,
        extern_paths: &[
            (".agentrun.common.v1", "::agentrun_fact_wire::common::v1"),
            (".agentrun.node.v1", "::agentrun_fact_wire::node::v1"),
        ],
        bytes: &[],
        descriptor_set: true,
        hidden: &[],
    },
    GeneratedCrate {
        dir: "crates/runtime/node-channel",
        schemas: &["remote-channel.proto", "net-channel.proto"],
        services: false,
        ordered_maps: false,
        extern_paths: &[],
        bytes: &[],
        descriptor_set: true,
        hidden: &[".agentrun.net.v1.SdkRoute"],
    },
    GeneratedCrate {
        dir: "crates/common/guest-wire",
        schemas: &["agent.proto"],
        services: false,
        ordered_maps: false,
        extern_paths: &[],
        // The seven stream byte fields of the guest wire.
        bytes: &[
            ".agentrun.agent.v1.ExecutionInput.data",
            ".agentrun.agent.v1.SessionInput.data",
            ".agentrun.agent.v1.ExecutionOutput.data",
            ".agentrun.agent.v1.SessionOutput.data",
            ".agentrun.agent.v1.ResponseData.data",
            ".agentrun.agent.v1.FileInput.data",
            ".agentrun.agent.v1.FileOutput.data",
        ],
        descriptor_set: false,
        hidden: &[],
    },
];

/// One file the generator writes, relative to the repository root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputFile {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
}

/// Runs the vendored `protoc` over every schema of [`SCHEMA_DIRS`], with source information
/// (the generated code's comments come from it).
pub fn compile_schemas(root: &Path) -> Result<FileDescriptorSet> {
    let protoc = protoc_bin_vendored::protoc_bin_path().context(ProtocMissingSnafu)?;
    let scratch = tempfile::tempdir().context(TempDirSnafu)?;
    let output = scratch.path().join("schemas.binpb");
    let mut command = Command::new(protoc);
    command
        .current_dir(scratch.path())
        .env_remove("PROTOC_INCLUDE")
        .arg("--include_imports")
        .arg("--include_source_info")
        .arg("-o")
        .arg(&output);
    let mut files = Vec::new();
    for dir in SCHEMA_DIRS {
        let dir = root.join(dir);
        command.arg("-I").arg(&dir);
        files.extend(schema_files(&dir)?);
    }
    command.args(&files);
    let result = command.output().context(ProtocRunSnafu)?;
    ensure!(
        result.status.success(),
        ProtocFailedSnafu {
            stderr: String::from_utf8_lossy(&result.stderr).into_owned(),
        }
    );
    let bytes = std::fs::read(&output).context(ReadSnafu { path: &output })?;
    FileDescriptorSet::decode(bytes.as_slice()).context(DescriptorSetSnafu)
}

/// The `.proto` files of `dir`, sorted.
fn schema_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).context(ReadSnafu { path: dir })? {
        let path = entry.context(ReadSnafu { path: dir })?.path();
        if path.extension().is_some_and(|e| e == "proto") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Everything the generator writes for every crate: each crate's generated files, its
/// manifest and its build script.
pub fn generate(root: &Path) -> Result<Vec<OutputFile>> {
    let set = compile_schemas(root)?;
    let mut outputs = Vec::new();
    for spec in &CRATES {
        outputs.extend(generate_crate(root, &set, spec)?);
    }
    Ok(outputs)
}

fn generate_crate(
    root: &Path,
    set: &FileDescriptorSet,
    spec: &GeneratedCrate,
) -> Result<Vec<OutputFile>> {
    let files = closure(set, spec.schemas)?;
    let generated_dir = Path::new(spec.dir).join(GENERATED_DIR);
    let mut outputs = BTreeMap::new();

    let mut config = prost_build::Config::new();
    if spec.ordered_maps {
        config.btree_map(["."]);
    }
    config.bytes(spec.bytes);
    if !spec.hidden.is_empty() {
        config.skip_debug(spec.hidden);
    }
    for (proto, rust) in spec.extern_paths {
        config.extern_path(*proto, *rust);
    }
    if spec.services {
        config.service_generator(
            tonic_prost_build::configure()
                .build_client(true)
                .build_server(true)
                .build_transport(false)
                .service_generator(),
        );
    }
    let own: BTreeSet<Module> = files
        .iter()
        .filter(|file| spec.schemas.contains(&file.name()))
        .map(|file| Module::from_protobuf_package_name(file.package()))
        .collect();
    let requests = files
        .iter()
        .map(|file| {
            (
                Module::from_protobuf_package_name(file.package()),
                (*file).clone(),
            )
        })
        .collect();
    let modules: HashMap<Module, String> = config
        .generate(requests)
        .context(GenerateSnafu { package: spec.dir })?;
    for (module, code) in modules {
        if own.contains(&module) {
            let name = module.to_file_name_or("_");
            outputs.insert(generated_dir.join(name), code.into_bytes());
        }
    }

    if spec.descriptor_set {
        let stripped = FileDescriptorSet {
            file: files
                .iter()
                .map(|file| FileDescriptorProto {
                    source_code_info: None,
                    ..(*file).clone()
                })
                .collect(),
        };
        outputs.insert(
            generated_dir.join(DESCRIPTOR_SET_FILE),
            stripped.encode_to_vec(),
        );
    }
    outputs.insert(
        Path::new(spec.dir).join("build.rs"),
        BUILD_SCRIPT.as_bytes().to_vec(),
    );

    let mut manifest = GeneratedManifest::new();
    for file in &files {
        let path = schema_path(root, file.name())?;
        let bytes = std::fs::read(root.join(&path)).context(ReadSnafu { path: &path })?;
        manifest.insert(label(&generated_dir, &path), &bytes);
    }
    for source in GENERATOR_SOURCES {
        let path = root.join(source);
        let bytes = std::fs::read(&path).context(ReadSnafu { path: &path })?;
        manifest.insert(label(&generated_dir, Path::new(source)), &bytes);
    }
    for (path, bytes) in &outputs {
        manifest.insert(label(&generated_dir, path), bytes);
    }
    outputs.insert(
        generated_dir.join(MANIFEST_FILE),
        manifest.render().into_bytes(),
    );

    Ok(outputs
        .into_iter()
        .map(|(path, bytes)| OutputFile { path, bytes })
        .collect())
}

/// The files `schemas` name and every file they import, in the set's order (imports first).
fn closure<'a>(
    set: &'a FileDescriptorSet,
    schemas: &[&str],
) -> Result<Vec<&'a FileDescriptorProto>> {
    let by_name: HashMap<&str, &FileDescriptorProto> =
        set.file.iter().map(|file| (file.name(), file)).collect();
    let mut wanted = BTreeSet::new();
    let mut stack: Vec<&str> = schemas.to_vec();
    while let Some(name) = stack.pop() {
        let file = by_name
            .get(name)
            .context(MissingSchemaSnafu { file: name })?;
        if wanted.insert(name) {
            stack.extend(file.dependency.iter().map(String::as_str));
        }
    }
    Ok(set
        .file
        .iter()
        .filter(|file| wanted.contains(file.name()))
        .collect())
}

/// Where a schema file `protoc` names `name` lives, relative to the repository root.
fn schema_path(root: &Path, name: &str) -> Result<PathBuf> {
    SCHEMA_DIRS
        .iter()
        .map(|dir| Path::new(dir).join(name))
        .find(|path| root.join(path).is_file())
        .context(MissingSchemaSnafu { file: name })
}
