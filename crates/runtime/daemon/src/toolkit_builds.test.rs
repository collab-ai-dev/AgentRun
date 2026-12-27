use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_internal_api::models as internal;

use super::*;

#[test]
fn only_allowed_hosts_and_reachable_addresses_are_fetched() {
    let allowed = vec!["tools.example".to_owned()];
    assert!(host_allowed("TOOLS.example", &allowed));
    assert!(!host_allowed("other.example", &allowed));
    let admits = |filter: &AddressFilter, address: &str| filter.admits(address.parse().unwrap());
    let closed = reachable(Arc::new(DenySet::new(&[], &[], &[]).unwrap()));
    assert!(admits(&closed, "203.0.113.7") && admits(&closed, "2001:db8::7"));
    for denied in [
        "127.0.0.1",
        "169.254.169.254",
        "0.0.0.0",
        "255.255.255.255",
        "224.0.0.1",
        "::1",
        "fe80::1",
        "::ffff:127.0.0.1",
        // The store or a node's control port, under an allowed name.
        "10.0.0.5",
        "::ffff:10.0.0.5",
        "fd00::1",
        // The same address through a translator.
        "64:ff9b::10.0.0.5",
    ] {
        assert!(!admits(&closed, denied), "{denied}");
    }
    // A registry inside a private range that the operator opened, and an address it closed.
    let cidr = |text: &str| agentrun_network_policy::Cidr::parse(text).unwrap();
    let opened = DenySet::new(&[cidr("10.9.0.0/16")], &[cidr("203.0.113.0/24")], &[]).unwrap();
    let opened = reachable(Arc::new(opened));
    assert!(admits(&opened, "10.9.1.1") && !admits(&opened, "10.8.1.1"));
    assert!(!admits(&opened, "203.0.113.7"));
}

#[test]
fn a_source_at_a_private_address_is_refused_before_a_dial() {
    let fetch = HttpSourceFetch::new(Arc::new(DenySet::new(&[], &[], &[]).unwrap()));
    let deadline = Instant::now() + Duration::from_secs(20);
    for url in [
        "https://10.0.0.5/kit.tar",
        "https://[::ffff:10.0.0.5]/kit.tar",
        "https://localhost/kit.tar",
    ] {
        let source = internal::NodeToolkitSource {
            url: url.to_owned(),
            ..internal::NodeToolkitSource::default()
        };
        let refused = fetch.fetch(&source, deadline, &mut io::sink()).unwrap_err();
        assert!(refused.contains("may be dialled"), "{url}: {refused}");
    }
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
fn a_source_goes_to_the_child_as_it_was_fetched_with_what_it_is() {
    use internal::NodeToolkitFormat as F;
    let form = |format, extract| {
        let mut asked = request("https://tools.example/kit.tar.gz");
        (asked.format, asked.extract) = (format, extract);
        source_form(&asked, "kit.tar.gz")
    };
    assert_eq!(form(F::Tar, true), SourceForm::Tar);
    assert_eq!(form(F::TarGz, true), SourceForm::TarGz);
    assert_eq!(form(F::Zip, true), SourceForm::Zip);
    // The listing made a tar stream already.
    assert_eq!(form(F::Directory, true), SourceForm::Tar);
    // An archive not extracted, and a file, are one file named by the URL.
    for (format, extract) in [(F::File, true), (F::TarGz, false), (F::Zip, false)] {
        assert_eq!(
            form(format, extract),
            SourceForm::File("kit.tar.gz".to_owned())
        );
    }
    // This process unpacks nothing.
    let source = include_str!("toolkit_builds.rs");
    for reader in ["GzDecoder", "tar_of_zip", "tar::Archive"] {
        assert!(
            !source.contains(reader),
            "the control process names {reader}"
        );
    }
}

struct Fixed(Vec<u8>);

impl SourceFetch for Fixed {
    fn fetch(
        &self,
        _source: &internal::NodeToolkitSource,
        _deadline: Instant,
        into: &mut dyn Write,
    ) -> Result<(), String> {
        into.write_all(&self.0).map_err(|error| error.to_string())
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

/// A child that copies its standard input to `--out` and reports it as the image. As the real
/// child does, it spills into `--work` and makes no directory: a work directory that does not
/// exist fails it.
fn child(dir: &Path) -> ChildCommand {
    child_at(fake_child(dir))
}

fn child_at(program: PathBuf) -> ChildCommand {
    ChildCommand {
        program,
        confinement: Confinement {
            held: None,
            heap_mib: 512,
        },
    }
}

fn fake_child(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let script = dir.join("agentrund");
    std::fs::write(
        &script,
        r#"#!/bin/sh
out=""
work=""
while [ $# -gt 0 ]; do
  if [ "$1" = "--out" ]; then out="$2"; fi
  if [ "$1" = "--work" ]; then work="$2"; fi
  shift
done
if [ ! -d "$work" ]; then
  echo "cannot create the filtered stream $work/toolkit.tar" >&2
  exit 1
fi
cp /dev/null "$work/toolkit.tar"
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
        child: child(dir.path()),
        toolkits: toolkits.clone(),
        store: None,
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    // A host off the allow list is refused before any fetch, and so is an allowed one without
    // TLS and a bucket whose name is on the list.
    let mut bucket = request("s3://tools.example/kit.tar");
    bucket.source.endpoint = Some("https://s3.example".to_owned());
    for (asked, why) in [
        (request("https://elsewhere.example/kit.tar"), "not allowed"),
        (
            request("http://tools.example/kit.tar"),
            "neither https nor s3",
        ),
        (bucket, "s3.example is not allowed"),
    ] {
        let refused = builder.build(&asked, deadline).unwrap_err();
        assert!(refused.contains(why), "{refused}");
    }
    // The image is built and kept; this node has no durable origin to store it in.
    let failed = builder
        .build(&request("https://tools.example/kit.tar"), deadline)
        .unwrap_err();
    assert!(failed.contains("no durable origin"), "{failed}");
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

#[test]
fn a_build_makes_the_spill_directory_its_child_writes_in() {
    let dir = tempfile::tempdir().unwrap();
    let toolkits = dir.path().join("toolkits");
    std::fs::create_dir_all(&toolkits).unwrap();
    let builder = DaemonToolkitBuilder {
        fetch: Arc::new(Fixed(one_tar("bin/tool", b"#!/bin/sh\n"))),
        child: child(dir.path()),
        toolkits,
        store: None,
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    // The child ran to its end: the build stops only where this node has no durable origin.
    let failed = builder
        .build(&request("https://tools.example/kit.tar"), deadline)
        .unwrap_err();
    assert!(!failed.contains("the build's child failed"), "{failed}");
    assert!(failed.contains("no durable origin"), "{failed}");
}

#[test]
fn a_listing_page_names_its_objects_under_the_prefix_and_its_next_token() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
  <Name>tools</Name><Prefix>kit/</Prefix><KeyCount>3</KeyCount>
  <IsTruncated>true</IsTruncated>
  <NextContinuationToken>tok&amp;1</NextContinuationToken>
  <Contents><Key>kit/</Key><Size>0</Size></Contents>
  <Contents><Key>kit/bin/run.sh</Key><Size>12</Size></Contents>
  <Contents><Key>kit/a &amp; b.txt</Key><Size>3</Size></Contents>
</ListBucketResult>"#;
    let page = listing_page(xml, "kit/").unwrap();
    assert_eq!(
        page.objects,
        vec![
            ("kit/bin/run.sh".to_owned(), "bin/run.sh".to_owned(), 12),
            ("kit/a & b.txt".to_owned(), "a & b.txt".to_owned(), 3),
        ],
        "the prefix's own marker is no entry"
    );
    assert_eq!(page.next.as_deref(), Some("tok&1"));
    let last = listing_page(
        "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>kit/x</Key><Size>1</Size></Contents></ListBucketResult>",
        "kit/",
    )
    .unwrap();
    assert_eq!(last.next, None);
    // An entry without a size, or a key outside the prefix, is refused.
    assert!(
        listing_page(
            "<ListBucketResult><Contents><Key>kit/x</Key></Contents></ListBucketResult>",
            "kit/"
        )
        .is_err()
    );
    assert!(
        listing_page(
            "<ListBucketResult><Contents><Key>other/x</Key><Size>1</Size></Contents></ListBucketResult>",
            "kit/"
        )
        .is_err()
    );
}

#[test]
fn a_listed_prefix_becomes_one_tar_stream_of_files_0644_within_its_bounds() {
    let objects = vec![
        ("kit/bin/run.sh".to_owned(), "bin/run.sh".to_owned(), 5),
        ("kit/readme".to_owned(), "readme".to_owned(), 2),
    ];
    let mut read = Vec::new();
    let mut tar = Vec::new();
    directory_tar(&objects, 1 << 20, 16, &mut tar, |key| {
        read.push(key.to_owned());
        Ok(if key.ends_with("readme") {
            &b"xx"[..]
        } else {
            b"xxxxx"
        })
    })
    .unwrap();
    assert_eq!(read, vec!["kit/bin/run.sh", "kit/readme"]);
    let mut archive = tar::Archive::new(tar.as_slice());
    let mut seen = Vec::new();
    for entry in archive.entries().unwrap() {
        let entry = entry.unwrap();
        seen.push((
            entry.path().unwrap().display().to_string(),
            entry.header().mode().unwrap(),
            entry.header().size().unwrap(),
        ));
    }
    assert_eq!(
        seen,
        vec![
            ("bin/run.sh".to_owned(), 0o644, 5),
            ("readme".to_owned(), 0o644, 2)
        ]
    );
    // The listed sizes are checked against the bounds before any object is read.
    for (max_bytes, max_entries, why) in [(6, 16, "past"), (1 << 20, 1, "entries")] {
        let unread = |_: &str| -> Result<&[u8], String> { panic!("nothing is read") };
        let refused = directory_tar(&objects, max_bytes, max_entries, &mut io::sink(), unread);
        assert!(refused.unwrap_err().contains(why));
    }
    // An object that is not its listed size is refused, before more of it is read than that.
    for other in [&b"x"[..], &[b'x'; 6], &[b'x'; 4_096]] {
        let refused = directory_tar(&objects, 1 << 20, 16, &mut io::sink(), |_| Ok(other));
        let refused = refused.unwrap_err();
        assert!(refused.contains("not the 5 bytes"), "{refused}");
    }
}

/// Serves each connection's one request by `answer`: the target's body.
fn serve(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            let mut connection = connection.unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && connection.read(&mut byte).unwrap() == 1 {
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap();
            let body = answer(head.split(' ').nth(1).unwrap());
            let length = body.len();
            let head =
                format!("HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n");
            // A reader that had enough closes first.
            let _ = connection.write_all(head.as_bytes());
            let _ = connection.write_all(&body);
        }
    });
    origin
}

/// A sink that notes how much it was given, and the most at once.
#[derive(Default)]
struct Noted {
    bytes: usize,
    most: usize,
}

impl Write for Noted {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.bytes += data.len();
        self.most = self.most.max(data.len());
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The control process manages every sandbox of the node: it holds no source whole.
#[test]
fn a_source_is_written_as_it_arrives_and_not_past_its_bound() {
    const MIB: usize = 1 << 20;
    let anywhere = HttpSourceFetch {
        reachable: AddressFilter::new(|_| true),
    };
    let client = anywhere.client().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let origin = serve(|_| vec![b'x'; 24 * MIB]);
    let mut noted = Noted::default();
    let mut body = get(&client, None, &format!("{origin}/kit"), deadline).unwrap();
    io::copy(&mut body, &mut noted).unwrap();
    assert_eq!(noted.bytes, 24 * MIB);
    assert!(noted.most <= MIB, "{} bytes at once", noted.most);

    // What the server sends past the bound is not taken.
    let origin = serve(|_| vec![b'x'; 65 * MIB]);
    let mut body = get(&client, None, &format!("{origin}/kit"), deadline).unwrap();
    let mut noted = Noted::default();
    assert!(io::copy(&mut body, &mut noted).is_err());
    assert!(noted.bytes as u64 <= MAX_SOURCE_BYTES, "{}", noted.bytes);
}

#[test]
fn an_image_that_is_not_a_file_of_its_own_is_not_opened() {
    let dir = tempfile::tempdir().unwrap();
    let child = child(dir.path());
    let secret = dir.path().join("secret");
    std::fs::write(&secret, b"key").unwrap();
    let image = dir.path().join("image");
    std::os::unix::fs::symlink(&secret, &image).unwrap();
    assert!(child.take(&image).is_err(), "a link");
    std::fs::remove_file(&image).unwrap();
    std::fs::hard_link(&secret, &image).unwrap();
    assert!(child.take(&image).is_err(), "another name of a file");
    std::fs::remove_file(&secret).unwrap();
    child.take(&image).unwrap();
    assert!(child.take(dir.path()).is_err(), "a directory");
}

/// The daemon's variables hold its keys, and a child that never ends would hold a build's place.
#[test]
fn a_child_has_no_variable_of_this_process_and_ends_at_its_deadline() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let script = |text: &str| {
        let path = dir.path().join("agentrund");
        std::fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        child_at(path)
    };
    let soon = || Instant::now() + Duration::from_secs(30);
    let nothing = |command: &mut Command| {
        command.stdin(Stdio::null());
    };
    assert!(std::env::var_os("HOME").is_some());
    let said = script(r#"echo "[$HOME] $1""#)
        .run("toolkit-build", nothing, soon())
        .unwrap();
    assert_eq!(said.trim(), "[] toolkit-build");
    // More than a pipe holds, on both of them.
    let loud = "i=0; while [ $i -lt 3000 ]; do echo 0123456789012345678901234567890123456789; \
                echo 0123456789012345678901234567890123456789 >&2; i=$((i+1)); done";
    let said = script(loud).run("toolkit-build", nothing, soon()).unwrap();
    assert_eq!(said.len() as u64, SAID_BYTES);
    // The child's own child holds the pipes as well.
    let started = Instant::now();
    let late = script("sleep 60; echo done")
        .run(
            "toolkit-build",
            nothing,
            Instant::now() + Duration::from_millis(300),
        )
        .unwrap_err();
    assert!(late.contains("past its deadline"), "{late}");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_presigned_url_is_asked_with_its_query_and_without_its_fragment() {
    let (send, asked) = std::sync::mpsc::channel();
    let base = serve(move |target| {
        send.send(target.to_owned()).unwrap();
        b"the bytes".to_vec()
    });
    let anywhere = HttpSourceFetch {
        reachable: AddressFilter::new(|_| true),
    };
    let client = anywhere.client().unwrap();
    let url = format!("{base}/kit.tar?X-Amz-Signature=ab%2Fcd&x=1#part");
    let mut into = Vec::new();
    get(
        &client,
        None,
        &https_target(&url),
        Instant::now() + Duration::from_secs(10),
    )
    .unwrap()
    .read_to_end(&mut into)
    .unwrap();
    assert_eq!(into, b"the bytes");
    assert_eq!(
        asked.recv().unwrap(),
        "/kit.tar?X-Amz-Signature=ab%2Fcd&x=1"
    );
}

#[test]
fn an_object_is_asked_for_by_its_key_escaped_once() {
    for (url, target) in [
        ("s3://kits/a/kit.tar", "/kits/a/kit.tar"),
        ("s3://kits/my kit+1=.tar", "/kits/my%20kit%2B1%3D.tar"),
        ("s3://kits/my%20kit.tar", "/kits/my%20kit.tar"),
        ("s3://kits/100%25.tar", "/kits/100%25.tar"),
        ("s3://kits/\u{fc}.tar", "/kits/%C3%BC.tar"),
    ] {
        let url = SourceUrl::parse(url).unwrap();
        let asked = object_target("https://s3.example/", &url);
        assert_eq!(asked, format!("https://s3.example{target}"));
    }
}

/// The objects are asked for several at once and written in their order, the large one between
/// them too; a sibling whose name begins as the prefix does is not among them.
#[test]
fn a_prefix_is_read_in_its_order_and_ends_at_the_first_failure() {
    let anywhere = HttpSourceFetch {
        reachable: AddressFilter::new(|_| true),
    };
    let client = anywhere.client().unwrap();
    let names: Vec<String> = (0..20).map(|n| format!("f {n:02}+")).collect();
    let size_of = |n: usize| if n == 9 { 300 << 10 } else { n + 1 };
    let listing: String = (names.iter().enumerate())
        .map(|(n, name)| {
            let size = size_of(n);
            format!("<Contents><Key>a/kit/{name}</Key><Size>{size}</Size></Contents>")
        })
        .collect();
    let serve_kit = |lost: Option<usize>| {
        let (send, asked) = std::sync::mpsc::channel();
        let listing = format!("<ListBucketResult>{listing}</ListBucketResult>");
        let base = serve(move |target| {
            send.send(target.to_owned()).unwrap();
            let Some(object) = target.strip_prefix("/kits/a/kit/f%20") else {
                return listing.clone().into_bytes();
            };
            let n: usize = object.strip_suffix("%2B").unwrap().parse().unwrap();
            let short = usize::from(lost == Some(n));
            vec![b'a' + u8::try_from(n).unwrap(); size_of(n) - short]
        });
        (base, asked)
    };
    let read = |base: &str| {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut stream = Vec::new();
        read_prefix(
            &client,
            None,
            (base, "kits", "a/kit/"),
            deadline,
            &mut stream,
        )
        .map(|()| stream)
    };
    let (base, asked) = serve_kit(None);
    let stream = read(&base).unwrap();
    let listed = asked.recv().unwrap();
    assert!(listed.contains("prefix=a%2Fkit%2F"), "{listed}");
    let mut archive = tar::Archive::new(&stream[..]);
    for (n, entry) in archive.entries().unwrap().enumerate() {
        let mut entry = entry.unwrap();
        assert_eq!(entry.path().unwrap().to_str(), Some(&*names[n]));
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, vec![b'a' + u8::try_from(n).unwrap(); size_of(n)]);
    }
    assert_eq!(asked.try_iter().count(), 20);

    let (base, asked) = serve_kit(Some(2));
    let refused = read(&base).unwrap_err();
    assert!(refused.contains("is not the 3 bytes"), "{refused}");
    assert!(asked.try_iter().count() < 20);

    // A prefix that names nothing makes no empty toolkit.
    let base = serve(|_| b"<ListBucketResult></ListBucketResult>".to_vec());
    assert!(read(&base).unwrap_err().contains("lists no object"));
}
