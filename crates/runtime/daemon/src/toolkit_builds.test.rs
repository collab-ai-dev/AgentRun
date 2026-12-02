use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_internal_api::models as internal;

use super::*;

#[test]
fn a_source_url_names_its_scheme_host_port_and_path_and_no_query() {
    let url = SourceUrl::parse("HTTPS://Tools.Example:8443/kits/tool.tar.gz?X-Amz-Signature=s#f")
        .unwrap();
    assert_eq!(url.scheme, "https");
    assert_eq!(url.host, "tools.example");
    assert_eq!(url.port, Some(8443));
    assert_eq!(url.path, "/kits/tool.tar.gz");
    assert_eq!(url.file_name(), Some("tool.tar.gz"));
    let bucket = SourceUrl::parse("s3://bucket/a/b.tar").unwrap();
    assert_eq!(
        (bucket.host.as_str(), bucket.path.as_str()),
        ("bucket", "/a/b.tar")
    );
    assert!(SourceUrl::parse("ftp://x/y").is_err());
    assert!(SourceUrl::parse("https://user@host/x").is_err());
    assert!(SourceUrl::parse("no-scheme").is_err());
    assert!(SourceUrl::parse("https://[::1]:443/x").unwrap().host == "::1");
}

#[test]
fn only_allowed_hosts_and_reachable_addresses_are_fetched() {
    let allowed = vec!["tools.example".to_owned()];
    assert!(host_allowed("TOOLS.example", &allowed));
    assert!(!host_allowed("other.example", &allowed));
    assert!(address_allowed(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7))));
    for denied in [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)),
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V4(Ipv4Addr::BROADCAST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V6("fe80::1".parse().unwrap()),
        IpAddr::V6("::ffff:127.0.0.1".parse().unwrap()),
    ] {
        assert!(!address_allowed(denied), "{denied}");
    }
}

fn entries(tar: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = tar::Archive::new(tar);
    archive
        .entries()
        .unwrap()
        .map(|entry| {
            let mut entry = entry.unwrap();
            let name = entry.path().unwrap().display().to_string();
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
            (name, bytes)
        })
        .collect()
}

fn one_tar(name: &str, data: &[u8]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    builder.append_data(&mut header, name, data).unwrap();
    builder.into_inner().unwrap()
}

#[test]
fn each_format_becomes_one_tar_stream() {
    use internal::NodeToolkitFormat as F;
    let tar = one_tar("bin/tool", b"#!/bin/sh\n");
    assert_eq!(tar_of(tar.clone(), F::Tar, true, "x").unwrap(), tar);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar).unwrap();
    let gz = gz.finish().unwrap();
    assert_eq!(
        entries(&tar_of(gz.clone(), F::TarGz, true, "x").unwrap()),
        vec![("bin/tool".to_owned(), b"#!/bin/sh\n".to_vec())]
    );
    // An archive not extracted, and a file, are one entry named by the URL.
    assert_eq!(
        entries(&tar_of(gz.clone(), F::TarGz, false, "kit.tar.gz").unwrap()),
        vec![("kit.tar.gz".to_owned(), gz)]
    );
    assert_eq!(
        entries(&tar_of(b"data".to_vec(), F::File, true, "tool").unwrap()),
        vec![("tool".to_owned(), b"data".to_vec())]
    );
    assert!(
        tar_of(Vec::new(), F::Zip, true, "x").is_err(),
        "an empty zip archive"
    );
    assert!(tar_of(Vec::new(), F::Directory, true, "x").is_err());
}

struct Fixed(Vec<u8>);

impl SourceFetch for Fixed {
    fn fetch(
        &self,
        _source: &internal::NodeToolkitSource,
        _deadline: Instant,
    ) -> Result<Vec<u8>, String> {
        Ok(self.0.clone())
    }
}

fn request(url: &str) -> internal::NodeToolkitBuildRequest {
    serde_json::from_value(serde_json::json!({
        "operation_id": agentrun_identity::Uuid::now_v7(),
        "toolkit": "art1-t0a1b2c3-0123456789abcdef0123456789abcdef",
        "tenant_id": "t0a1b2c3",
        "source": {"url": url},
        "format": "tar",
        "extract": true,
        "owner": {"uid": 1000, "gid": 1000},
        "max_image_bytes": 1 << 20,
        "deadline_ms": 0,
        "allowed_hosts": ["tools.example"],
    }))
    .unwrap()
}

/// A child that copies its standard input to `--out` and reports it as the image.
fn fake_child(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let script = dir.join("agentrund");
    std::fs::write(
        &script,
        r#"#!/bin/sh
out=""
while [ $# -gt 0 ]; do
  if [ "$1" = "--out" ]; then out="$2"; fi
  shift
done
cat > "$out"
size=$(wc -c < "$out" | tr -d ' ')
digest=$(shasum -a 256 "$out" 2>/dev/null || sha256sum "$out")
printf '{"digest":"sha256:%s","size_bytes":%s}\n' "${digest%% *}" "$size"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[test]
fn a_build_runs_the_child_over_the_stream_and_keeps_the_image() {
    let dir = tempfile::tempdir().unwrap();
    let toolkits = dir.path().join("toolkits");
    std::fs::create_dir_all(&toolkits).unwrap();
    let source = one_tar("bin/tool", b"#!/bin/sh\n");
    let builder = DaemonToolkitBuilder {
        fetch: Arc::new(Fixed(source.clone())),
        child: ChildCommand {
            program: fake_child(dir.path()),
            confinement: Vec::new(),
        },
        toolkits: toolkits.clone(),
        remote: None,
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    // A host off the allow list is refused before any fetch.
    let refused = builder
        .build(&request("https://elsewhere.example/kit.tar"), deadline)
        .unwrap_err();
    assert!(refused.contains("not allowed"), "{refused}");
    // The image is built and kept; this node has no remote process to store it.
    let failed = builder
        .build(&request("https://tools.example/kit.tar"), deadline)
        .unwrap_err();
    assert!(failed.contains("no remote process"), "{failed}");
    let digest = format!("sha256:{}", hex::encode(sha2::Sha256::digest(&source)));
    let kept = agentrun_node::toolkits::toolkit_path(&toolkits, &digest).unwrap();
    assert_eq!(std::fs::read(kept).unwrap(), source);
    assert!(
        !toolkits.join(".builds").read_dir().unwrap().any(|_| true),
        "the work directory is removed"
    );
    // An image past its bound is refused.
    let mut small = request("https://tools.example/kit.tar");
    small.max_image_bytes = 16;
    let past = builder.build(&small, deadline).unwrap_err();
    assert!(past.contains("past its bound"), "{past}");
}
