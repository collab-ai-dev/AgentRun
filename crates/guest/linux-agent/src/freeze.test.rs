use std::sync::Arc;

use super::*;

const TABLE: &str = "\
22 1 0:20 / / rw,relatime - overlay overlay rw,lowerdir=/run/agentrun-storage/lower,upperdir=/run/agentrun-storage/root/upper
23 22 0:21 / /proc rw,nosuid - proc proc rw
24 22 0:22 / /run rw,nosuid - tmpfs tmpfs rw
25 24 254:0 / /run/agentrun-storage/root rw,relatime - ext4 /dev/vda rw
26 24 254:16 / /run/agentrun-storage/lower ro,relatime - erofs /dev/vdb ro
27 22 254:32 / /mnt/scratch rw,relatime - xfs /dev/vdc rw
28 22 254:0 /upper/home /home rw,relatime - ext4 /dev/vda rw
29 22 254:48 / /data ro,relatime - ext4 /dev/vdd ro
30 22 0:40 / /mnt/share rw - virtiofs share rw
";

#[derive(Default)]
struct Calls {
    frozen: Vec<String>,
    thawed: Vec<String>,
}

struct Fake {
    table: String,
    calls: Arc<parking_lot::Mutex<Calls>>,
    refuse_freeze: Option<String>,
    refuse_thaw: Arc<parking_lot::Mutex<Option<String>>>,
    not_frozen: bool,
}

impl Fake {
    fn new(table: &str) -> Fake {
        Fake {
            table: table.to_owned(),
            calls: Arc::default(),
            refuse_freeze: None,
            refuse_thaw: Arc::default(),
            not_frozen: false,
        }
    }
}

/// A descriptor that names a mount point: a file whose content is the point.
fn held(point: &str) -> OwnedFd {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("point");
    std::fs::write(&path, point).unwrap();
    OwnedFd::from(std::fs::File::open(&path).unwrap())
}

fn point_of(held: &OwnedFd) -> String {
    use std::io::{Read, Seek};
    let mut file = std::fs::File::from(held.try_clone().unwrap());
    file.rewind().unwrap();
    let mut point = String::new();
    file.read_to_string(&mut point).unwrap();
    point
}

impl FreezeSystem for Fake {
    fn mount_table(&self) -> io::Result<String> {
        Ok(self.table.clone())
    }

    fn freeze(&self, point: &str) -> io::Result<OwnedFd> {
        if self.refuse_freeze.as_deref() == Some(point) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        self.calls.lock().frozen.push(point.to_owned());
        Ok(held(point))
    }

    fn thaw(&self, held: &OwnedFd) -> io::Result<()> {
        let point = point_of(held);
        if self.refuse_thaw.lock().as_deref() == Some(point.as_str()) {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        self.calls.lock().thawed.push(point);
        if self.not_frozen {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        Ok(())
    }
}

#[test]
fn a_freeze_takes_each_writable_disk_filesystem_once_outermost_first() {
    assert_eq!(
        freeze_points(&parse_mountinfo(TABLE)),
        vec!["/mnt/scratch", "/run/agentrun-storage/root"]
    );
}

#[test]
fn a_freeze_answers_what_it_froze_and_a_thaw_walks_it_back() {
    let fake = Fake::new(TABLE);
    let calls = Arc::clone(&fake.calls);
    let freezer = Freezer::new(Box::new(fake));
    let before = freezer.check_holds();
    let quiesced = freezer.quiesce().unwrap();
    assert!(freezer.check_holds().held);
    assert_eq!(
        quiesced.frozen,
        vec!["/mnt/scratch", "/run/agentrun-storage/root"]
    );
    assert_eq!(quiesced.thaws_at_reseed, Some(true));
    assert!(freezer.holds());
    // A second freeze while one holds answers it as it stands, and freezes nothing again.
    assert_eq!(freezer.quiesce().unwrap().frozen, quiesced.frozen);
    assert_eq!(calls.lock().frozen.len(), 2);
    let thawed = freezer.thaw().unwrap();
    assert_eq!(
        thawed.thawed,
        vec!["/run/agentrun-storage/root", "/mnt/scratch"]
    );
    assert_eq!(calls.lock().thawed, thawed.thawed);
    assert!(!freezer.holds());
    // A check that failed across it tells nothing, though nothing holds it any more.
    let after = freezer.check_holds();
    assert!(!after.held && !before.tells(after));
    // A thaw with nothing frozen answers at once.
    assert!(freezer.thaw().unwrap().thawed.is_empty());
}

#[test]
fn a_freeze_that_fails_thaws_what_it_took_and_answers_an_error() {
    let mut fake = Fake::new(TABLE);
    fake.refuse_freeze = Some("/run/agentrun-storage/root".to_owned());
    let calls = Arc::clone(&fake.calls);
    let freezer = Freezer::new(Box::new(fake));
    let error = freezer.quiesce().unwrap_err();
    assert!(
        error.message.contains("/run/agentrun-storage/root"),
        "{error:?}"
    );
    assert_eq!(calls.lock().thawed, vec!["/mnt/scratch"]);
    assert!(!freezer.holds());
}

#[test]
fn a_guest_with_nothing_to_freeze_answers_unsupported() {
    let freezer = Freezer::new(Box::new(Fake::new(
        "22 1 0:20 / / rw - virtiofs root rw\n23 22 0:21 / /proc rw - proc proc rw\n",
    )));
    let error = freezer.quiesce().unwrap_err();
    assert_eq!(
        error.code,
        agentrun_guest_wire::operations::AgentErrorCode::Unsupported
    );
}

#[test]
fn a_failed_thaw_stays_tracked_and_the_next_thaw_takes_it() {
    let fake = Fake::new(TABLE);
    let refuse = Arc::clone(&fake.refuse_thaw);
    let freezer = Freezer::new(Box::new(fake));
    freezer.quiesce().unwrap();
    *refuse.lock() = Some("/mnt/scratch".to_owned());
    assert!(freezer.thaw().is_err());
    assert_eq!(freezer.frozen(), vec!["/mnt/scratch"]);
    *refuse.lock() = None;
    assert_eq!(freezer.thaw().unwrap().thawed, vec!["/mnt/scratch"]);
    assert!(!freezer.holds());
}

#[test]
fn a_filesystem_the_kernel_says_is_not_frozen_counts_as_thawed() {
    let mut fake = Fake::new(TABLE);
    fake.not_frozen = true;
    let freezer = Freezer::new(Box::new(fake));
    freezer.quiesce().unwrap();
    assert_eq!(freezer.thaw().unwrap().thawed.len(), 2);
    assert!(!freezer.holds());
}
