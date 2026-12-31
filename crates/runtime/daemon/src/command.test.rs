#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use super::{Command, DEV_LISTEN, DEV_ROOT, RemoteAsk, parse};

fn args(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

#[test]
fn every_form_parses() {
    let node = "/etc/agentrun/config.toml";
    assert_eq!(
        parse(args(&format!("--config {node}"))).unwrap(),
        Command::Run { config: path(node) }
    );
    assert_eq!(
        parse(args(&format!("remote --config {node}"))).unwrap(),
        Command::Remote { config: path(node) }
    );
    assert_eq!(
        parse(args(&format!("net --config {node}"))).unwrap(),
        Command::Net { config: path(node) }
    );
    let id = "0190f3a27c4e7d1a9a7b2f1c3d4e5f60";
    assert_eq!(
        parse(args(&format!(
            "egress --settings /s/settings.json --id {id} --socket /run/agentrun/net/e/x/m.sock"
        )))
        .unwrap(),
        Command::Egress {
            settings: path("/s/settings.json"),
            id: id.parse().unwrap(),
            socket: path("/run/agentrun/net/e/x/m.sock"),
        }
    );
    assert_eq!(
        parse(args("mount-server --dir /var/lib/agentrun/mount-server")).unwrap(),
        Command::MountServer {
            dir: path("/var/lib/agentrun/mount-server")
        }
    );
    assert!(parse(args("mount-server")).is_err());
    assert_eq!(
        parse(args(&format!("--check --config {node}"))).unwrap(),
        Command::Check { config: path(node) }
    );
    assert_eq!(
        parse(args("--doctor --json")).unwrap(),
        Command::Doctor {
            config: None,
            json: true,
            proofs: true
        }
    );
    assert_eq!(
        parse(args(&format!("--doctor --no-proofs --config {node}"))).unwrap(),
        Command::Doctor {
            config: Some(path(node)),
            json: false,
            proofs: false
        }
    );
    assert_eq!(
        parse(args(&format!("--setup-host --dry-run --config {node}"))).unwrap(),
        Command::SetupHost {
            config: Some(path(node)),
            dry: true
        }
    );
    assert_eq!(
        parse(args("--setup-host")).unwrap(),
        Command::SetupHost {
            config: None,
            dry: false
        }
    );
    assert_eq!(
        parse(args("--dev /tmp/x --listen 127.0.0.1:9000")).unwrap(),
        Command::Dev {
            root: path("/tmp/x"),
            listen: "127.0.0.1:9000".parse().unwrap()
        }
    );
    assert_eq!(
        parse(args("--dev")).unwrap(),
        Command::Dev {
            root: path(DEV_ROOT),
            listen: DEV_LISTEN.parse().unwrap()
        }
    );
}

#[test]
fn the_order_of_flags_does_not_matter() {
    assert_eq!(
        parse(args("--config /c --check")).unwrap(),
        Command::Check { config: path("/c") }
    );
    assert_eq!(
        parse(args("--listen 127.0.0.1:1 --dev")).unwrap(),
        Command::Dev {
            root: path(DEV_ROOT),
            listen: "127.0.0.1:1".parse().unwrap()
        }
    );
}

#[test]
fn a_flag_a_form_does_not_take_is_refused() {
    for line in [
        "",
        "--check",
        "--config",
        "--config /c --json",
        "--config /c --listen 127.0.0.1:1",
        "--config /c extra",
        "--config /c --config /d",
        "--check --config /c --json",
        "--setup-host --json",
        "--dev /a /b",
        "--dev --config /c",
        "--dev --listen nowhere",
        "--doctor --dev",
        "--verbose",
        "remote",
        "remote --config /c --dev",
        "net --settings /s",
        "egress --settings /s --id 1 --socket /m",
        "egress --settings /s --id 0190f3a2-7c4e-7d1a-9a7b-2f1c3d4e5f60 --socket /m",
        "egress --settings /s --socket /m",
        "control --config /c",
        "remote-ask --socket /s",
        "remote-ask serving",
        "remote-ask --socket /s stop",
        "remote-ask --socket /s serving close-backings",
        "remote-ask --socket /s --config /c serving",
        "remote-ask --socket /s --socket /t serving",
        "claims",
        "claims --config /c --delete",
        "claims --config /c artifacts/x",
    ] {
        assert!(parse(args(line)).is_err(), "{line:?} parsed");
    }
}

#[test]
fn each_form_names_itself() {
    assert_eq!(parse(args("net --config /c")).unwrap().form(), "net");
    assert_eq!(parse(args("--config /c")).unwrap().form(), "control");
    assert_eq!(parse(args("--dev")).unwrap().form(), "dev");
}

#[test]
fn the_confined_children_and_the_warm_up_parse() {
    let operation = "0190f3a27c4e7d1a9a7b2f1c3d4e5f60";
    assert_eq!(
        parse(args(&format!(
            "toolkit-build --operation {operation} --out /t/image --work /t/work --unpack tar_gz --owner 1000:1000 --netns /run/netns/empty --user 990:991 --heap-mib 512"
        )))
        .unwrap(),
        Command::ToolkitBuild {
            operation: operation.parse().unwrap(),
            out: path("/t/image"),
            work: path("/t/work"),
            source: super::SourceForm::TarGz,
            owner: (1000, 1000),
            max_image_bytes: None,
            confinement: super::Confinement {
                held: Some(super::Held {
                    netns: path("/run/netns/empty"),
                    user: (990, 991),
                }),
                heap_mib: 512,
            },
        }
    );
    assert!(parse(args("toolkit-build --out /t/image --work /t/work")).is_err());
    assert!(
        parse(args(&format!(
            "toolkit-build --operation {operation} --out /t/i --work /w --owner 1000"
        )))
        .is_err()
    );
    assert_eq!(
        parse(args(
            "layer-encode --plan /p.json --out /l.tar --direct-out /d.tar --unconfined"
        ))
        .unwrap(),
        Command::LayerEncode {
            plan: path("/p.json"),
            out: path("/l.tar"),
            direct_out: path("/d.tar"),
            confinement: super::Confinement {
                held: None,
                heap_mib: super::DEFAULT_HEAP_MIB,
            },
        }
    );
    let node = "/etc/agentrun/config.toml";
    // The runbook's form: both sets, read from the cell.
    assert_eq!(
        parse(args(&format!(
            "--warm-up-templates --warm-up-toolkits --config {node}"
        )))
        .unwrap(),
        Command::WarmUp {
            config: path(node),
            templates: Some(None),
            toolkits: Some(None),
        }
    );
    // The control process page's form: a set from its file.
    assert_eq!(
        parse(args(&format!(
            "--warm-up-templates /t.json --config {node}"
        )))
        .unwrap(),
        Command::WarmUp {
            config: path(node),
            templates: Some(Some(path("/t.json"))),
            toolkits: None,
        }
    );
    assert!(parse(args("--warm-up-toolkits")).is_err());
    assert!(parse(args(&format!("--warm-up-toolkits --dev --config {node}"))).is_err());
}

#[test]
fn the_claims_are_shown_or_one_row_of_them_is_deleted() {
    let command = parse(args("claims --config /c")).unwrap();
    assert_eq!(command.form(), "claims");
    assert_eq!(
        command,
        Command::Claims {
            config: path("/c"),
            delete: None
        }
    );
    assert_eq!(
        parse(args("claims --config /c --delete artifacts/x")).unwrap(),
        Command::Claims {
            config: path("/c"),
            delete: Some("artifacts/x".to_owned())
        }
    );
}

#[test]
fn each_remote_ask_parses_wherever_its_word_stands() {
    let socket = "/run/agentrun/remote.sock";
    for (line, ask) in [
        (
            format!("remote-ask --socket {socket} serving"),
            RemoteAsk::Serving,
        ),
        (
            format!("remote-ask serving --socket {socket}"),
            RemoteAsk::Serving,
        ),
        (
            format!("remote-ask --socket {socket} close-backings"),
            RemoteAsk::CloseBackings,
        ),
    ] {
        let command = parse(args(&line)).unwrap();
        assert_eq!(
            command,
            Command::RemoteAsk {
                socket: path(socket),
                ask
            },
            "{line}"
        );
        assert_eq!(command.form(), "remote-ask");
    }
    assert_eq!(RemoteAsk::CloseBackings.word(), "close-backings");
}

#[test]
fn the_network_process_logs_through_the_lossy_writer_and_each_process_names_itself() {
    use agentrun_telemetry::LogWriter;
    let node = "/etc/agentrun/config.toml";
    let net = parse(args(&format!("net --config {node}"))).unwrap();
    assert_eq!(net.log_writer(), LogWriter::Lossy);
    assert_eq!(net.service(), "agentrund-net");
    let control = parse(args(&format!("--config {node}"))).unwrap();
    assert_eq!(control.log_writer(), LogWriter::Stderr);
    assert_eq!(control.service(), "agentrund");
    let remote = parse(args(&format!("remote --config {node}"))).unwrap();
    assert_eq!(
        (remote.log_writer(), remote.service()),
        (LogWriter::Stderr, "agentrund-remote")
    );
}

#[test]
fn a_child_says_where_it_goes_and_as_whom_or_that_it_goes_nowhere() {
    let encode = |confinement: &str| {
        parse(args(&format!(
            "layer-encode --plan /p.json --out /l.tar --direct-out /d.tar {confinement}"
        )))
    };
    for forgotten in [
        "",
        "--heap-mib 512",
        "--netns /run/netns/empty",
        "--user 990:990",
        "--unconfined --user 990:990",
        "--netns /run/netns/empty --user 0:990",
        "--netns /run/netns/empty --user 990:0",
    ] {
        assert!(encode(forgotten).is_err(), "{forgotten:?} was taken");
    }
    // What the control process writes is what the child reads.
    for held in [
        None,
        Some(super::Held {
            netns: PathBuf::from("/run/netns/empty"),
            user: (990, 991),
        }),
    ] {
        let said = super::Confinement {
            held,
            heap_mib: 512,
        };
        let words: Vec<_> = said
            .words()
            .into_iter()
            .map(|word| word.into_string().unwrap())
            .collect();
        let Command::LayerEncode { confinement, .. } = encode(&words.join(" ")).unwrap() else {
            panic!("not an encode");
        };
        assert_eq!(confinement, said);
    }
}

#[test]
fn a_build_is_told_what_its_source_is() {
    use super::SourceForm;
    let operation = "0190f3a27c4e7d1a9a7b2f1c3d4e5f60";
    let build = |source: &str| {
        parse(args(&format!(
            "toolkit-build --operation {operation} --out i --work w --unconfined {source}"
        )))
    };
    for form in [
        SourceForm::Tar,
        SourceForm::TarGz,
        SourceForm::Zip,
        SourceForm::File("kit.zip".to_owned()),
    ] {
        let Command::ToolkitBuild { source, .. } = build(&form.words().join(" ")).unwrap() else {
            panic!("not a build");
        };
        assert_eq!(source, form);
    }
    for refused in ["", "--unpack rar", "--unpack tar --file tool"] {
        assert!(build(refused).is_err(), "{refused:?} was taken");
    }
}
