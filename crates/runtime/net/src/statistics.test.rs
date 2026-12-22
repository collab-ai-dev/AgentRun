#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn link(root: &std::path::Path, name: &str, values: [&str; 4]) {
    let dir = root.join("class/net").join(name).join("statistics");
    std::fs::create_dir_all(&dir).unwrap();
    for (file, value) in ["rx_bytes", "rx_packets", "tx_bytes", "tx_packets"]
        .into_iter()
        .zip(values)
    {
        std::fs::write(dir.join(file), value).unwrap();
    }
}

fn view(root: &std::path::Path) -> LinkView {
    LinkView::over(std::fs::File::open(root).unwrap().into())
}

#[test]
fn a_link_s_counters_are_its_four_statistics_files() {
    let dir = tempfile::tempdir().unwrap();
    link(
        dir.path(),
        "t1",
        ["1200\n", "7\n", "18446744073709551615\n", "0\n"],
    );
    let view = view(dir.path());
    assert_eq!(
        view.counters(&IfName::new("t1").unwrap()).unwrap(),
        LinkCounters {
            rx_bytes: 1_200,
            rx_packets: 7,
            tx_bytes: u64::MAX,
            tx_packets: 0,
        }
    );
    // A link that is gone, and a value that is no number, answer no counters.
    assert!(view.counters(&IfName::new("t2").unwrap()).is_err());
    link(dir.path(), "t3", ["1\n", "x\n", "1\n", "1\n"]);
    assert!(view.counters(&IfName::new("t3").unwrap()).is_err());
}

/// Needs Linux (`fsopen` of a sysfs) and root: the view mounts a sysfs of its namespace. Skipped
/// where not root.
#[cfg(target_os = "linux")]
#[test]
fn a_view_of_the_namespace_reads_its_loopback() {
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: a view of a namespace's links needs root");
        return;
    }
    let view = LinkView::of_current_namespace().unwrap();
    let counters = view.counters(&IfName::new("lo").unwrap()).unwrap();
    // What the loopback receives is what it sent.
    assert_eq!(counters.rx_bytes > 0, counters.rx_packets > 0);
}

#[test]
fn a_view_lists_the_namespace_s_links() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["lo", "at0aa0123456789"] {
        link(dir.path(), name, ["0\n", "0\n", "0\n", "0\n"]);
    }
    let mut names = view(dir.path()).names().unwrap();
    names.sort();
    assert_eq!(
        names,
        [
            IfName::new("at0aa0123456789").unwrap(),
            IfName::new("lo").unwrap()
        ]
    );
    let empty = tempfile::tempdir().unwrap();
    assert!(view(empty.path()).names().is_err());
}
