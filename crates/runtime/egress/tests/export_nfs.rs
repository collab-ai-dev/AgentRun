#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The export server against a real NFS client: Linux's kernel client mounts the two trees over
//! TCP from the server on a loopback port, as a guest mounts them from its gateway, and reads a
//! toolkit image built as a node builds one; and a live socket takes a new mark.
//!
//! Needs Linux, root (`mount`, `SO_MARK`) and the kernel's NFS client. Skipped, saying why,
//! where one is missing.

#[cfg(target_os = "linux")]
fn root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().nth(1).map(|id| id == "0"))
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
#[test]
fn the_kernel_client_mounts_and_reads_a_toolkit_from_the_export_server() {
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;

    use agentrun_egress::exports::{ExportConnection, ExportService, READS_PER_EXECUTION};
    use agentrun_egress::{AdmissionKey, Moved};
    use agentrun_image_builder::{ToolkitBounds, ToolkitImage, ToolkitOwner};
    use agentrun_node_channel::net::v1 as wire;
    use sha2::Digest as _;

    if !root() {
        eprintln!("skipped: mounting needs root");
        return;
    }
    // Whoever runs the test loads the client (`modprobe nfsv3`): a test changes no host's kernel.
    if !std::fs::read_to_string("/proc/filesystems")
        .unwrap()
        .contains("\tnfs\n")
    {
        eprintln!("skipped: this kernel has no NFS client");
        return;
    }

    // A toolkit built as a node builds one.
    let mut source = tar::Builder::new(Vec::new());
    let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 253) as u8).collect();
    let mut add = |path: &str, mode: u32, data: &[u8]| {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Regular);
        header.set_mode(mode);
        header.set_size(data.len() as u64);
        header.set_mtime(1_700_000_000);
        source.append_data(&mut header, path, data).unwrap();
    };
    add("bin/tool", 0o755, b"#!/bin/sh\necho tool\n");
    add("share/big.bin", 0o644, &big);
    for i in 0..300 {
        add(&format!("many/f{i:03}"), 0o644, b"x");
    }
    let mut link = tar::Header::new_gnu();
    link.set_entry_type(tar::EntryType::Symlink);
    link.set_mode(0o777);
    link.set_size(0);
    source
        .append_link(&mut link, "lib/tool", "../bin/tool")
        .unwrap();
    let source = source.into_inner().unwrap();
    let work = tempfile::tempdir().unwrap();
    let image_path = work.path().join("image.erofs");
    ToolkitImage {
        operation: [5; 16],
        owner: ToolkitOwner { uid: 0, gid: 0 },
        bounds: ToolkitBounds::default(),
    }
    .build(&mut &source[..], work.path(), &image_path)
    .unwrap();
    let image = std::fs::read(&image_path).unwrap();
    let digest: [u8; 32] = sha2::Sha256::digest(&image).into();

    // The server with the image as mount 0 and as the export `tools`, as the worker holds them.
    let service = ExportService::new();
    let key = AdmissionKey {
        epoch: "e1".into(),
        mark: 1,
    };
    {
        let mut tables = service.write();
        let file = std::fs::File::open(&image_path).unwrap();
        tables.add_image(
            &wire::ExportImage {
                digest: digest.to_vec(),
                length: image.len() as u64,
            },
            Some(file.into()),
        );
        tables
            .set_table(
                &key,
                &[
                    wire::ExportEntry {
                        index: 0,
                        tree: wire::ExportTree::Mounts as i32,
                        name: "0".into(),
                        digest: digest.to_vec(),
                        toolkit: "tk".into(),
                    },
                    wire::ExportEntry {
                        index: 1,
                        tree: wire::ExportTree::Exports as i32,
                        name: "tools".into(),
                        digest: digest.to_vec(),
                        toolkit: "tk".into(),
                    },
                ],
            )
            .unwrap();
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let cut = tokio_util::sync::CancellationToken::new();
    {
        let service = Arc::clone(&service);
        let key = key.clone();
        let cut = cut.clone();
        runtime.spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                stream.set_nodelay(true).unwrap();
                let connection = ExportConnection {
                    service: Arc::clone(&service),
                    key: key.clone(),
                    execution_reads: Arc::new(tokio::sync::Semaphore::new(READS_PER_EXECUTION)),
                    cut: cut.clone(),
                };
                tokio::spawn(async move {
                    let _ = connection.serve(stream, &Moved::default()).await;
                });
            }
        });
    }

    struct Mounted(std::path::PathBuf);
    impl Drop for Mounted {
        fn drop(&mut self) {
            let _ = rustix::mount::unmount(&self.0, rustix::mount::UnmountFlags::DETACH);
        }
    }
    let mount = |tree: &str, at: &Path, cache: &str| {
        std::fs::create_dir_all(at).unwrap();
        // The call and the options a guest's agent mounts the trees with.
        let options = format!(
            "vers=3,addr=127.0.0.1,proto=tcp,port={port},mountaddr=127.0.0.1,mountvers=3,mountproto=tcp,mountport={port},{cache},nocto,noacl,hard,nolock,rsize=1048576"
        );
        rustix::mount::mount(
            format!("127.0.0.1:{tree}"),
            at,
            "nfs",
            rustix::mount::MountFlags::RDONLY,
            std::ffi::CString::new(options).unwrap().as_c_str(),
        )
        .unwrap_or_else(|error| panic!("mount {tree}: {error}"));
        Mounted(at.to_path_buf())
    };
    let mounts = work.path().join("mounts");
    let _mounts = mount(
        "/mounts",
        &mounts,
        "acregmin=3600,acregmax=3600,acdirmin=3600,acdirmax=3600,lookupcache=all",
    );
    let exports = work.path().join("exports");
    let _exports = mount(
        "/exports",
        &exports,
        "acregmin=3600,acregmax=3600,lookupcache=positive",
    );

    assert_eq!(
        std::fs::read_to_string(mounts.join("0/bin/tool")).unwrap(),
        "#!/bin/sh\necho tool\n"
    );
    assert_eq!(std::fs::read(mounts.join("0/share/big.bin")).unwrap(), big);
    assert_eq!(
        std::fs::read_link(mounts.join("0/lib/tool")).unwrap(),
        Path::new("../bin/tool")
    );
    assert_eq!(
        std::fs::read_to_string(mounts.join("0/lib/tool")).unwrap(),
        "#!/bin/sh\necho tool\n"
    );
    let mut many: Vec<String> = std::fs::read_dir(mounts.join("0/many"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    many.sort();
    assert_eq!(many.len(), 300);
    assert_eq!(many[0], "f000");
    let root: Vec<String> = std::fs::read_dir(&mounts)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(root, ["0"]);
    assert_eq!(
        std::fs::read_to_string(exports.join("tools/bin/tool")).unwrap(),
        "#!/bin/sh\necho tool\n"
    );
    // An export that comes later is in the listing once the client asks for the directory's
    // attributes again: a second here, 30 s with a guest's options.
    let checked = work.path().join("checked");
    let _checked = mount(
        "/exports",
        &checked,
        "acregmin=3600,acregmax=3600,acdirmin=1,acdirmax=1,lookupcache=positive",
    );
    let listed = || {
        let mut names: Vec<String> = std::fs::read_dir(&checked)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    assert_eq!(listed(), ["tools"]);
    let later = wire::ExportEntry {
        index: 2,
        tree: wire::ExportTree::Exports as i32,
        name: "later".into(),
        digest: digest.to_vec(),
        toolkit: "tk".into(),
    };
    service.write().add_entries(&key, &[later]).unwrap();
    let asked = std::time::Instant::now();
    while listed() != ["later", "tools"] {
        assert!(asked.elapsed().as_secs() < 20, "{:?}", listed());
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    // The trees are read-only.
    let refused = std::fs::write(mounts.join("0/new"), b"x").unwrap_err();
    assert_eq!(refused.raw_os_error(), Some(30), "EROFS: {refused}");
    // The tool runs from the mount.
    let output = Command::new(mounts.join("0/bin/tool")).output().unwrap();
    assert_eq!(output.stdout, b"tool\n");
    cut.cancel();
}

#[cfg(target_os = "linux")]
#[test]
fn a_live_socket_takes_its_new_mark() {
    use std::os::fd::OwnedFd;

    if !root() {
        eprintln!("skipped: SO_MARK needs CAP_NET_ADMIN");
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let socket = OwnedFd::from(stream.try_clone().unwrap());
    agentrun_egress::sys::set_mark(&socket, 0x1234).unwrap();
    assert_eq!(socket2::SockRef::from(&stream).mark().unwrap(), 0x1234);
    agentrun_egress::sys::set_mark(&socket, 0x99).unwrap();
    assert_eq!(socket2::SockRef::from(&stream).mark().unwrap(), 0x99);
}
