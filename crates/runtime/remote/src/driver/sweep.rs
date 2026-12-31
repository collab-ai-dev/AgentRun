//! The one sweep of the devices that gone processes left on the host. It runs on the thread
//! `device-sweep` after every device that a gone process served was taken in hand or given up.
//!
//! 1. The started devices, by their records ([`super::hand`]): each is stopped and deleted, on a
//!    thread of its own, where the mark and the disk's number still say that it is the recorded
//!    one. A started device that nobody serves holds up every sync of the host.
//! 2. The started devices of a node that is gone from the host for good, by their marks: its
//!    records went with its directories, and no process of it comes to take them back or to stop
//!    them. This part runs again each [`GONE_NODES_EVERY`] while the process serves.
//! 3. The devices that were added and never started, by their marks, paced against the starts of
//!    this process as a refill is; the stock's stale records; the marks' files that no device
//!    carries any more.
//!
//! All parts run on this one thread, one after the other: of two threads each could find a
//! device in the other's hands and leave it there. A device is only touched under the lock of its
//! mark, and with its ID in this process's hands. A mark that a living process holds is asked
//! after again.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_ublk::{
    DeviceMark, MayDelete, SWEEP_RETRIES, SWEEP_RETRY_GAP, SystemClock, TURN_WAIT, delete_device,
    node_is_gone, teardown,
};
use agentrun_ublk_sys::UblkDeviceInfo;

use super::hand::{InHand, StartedRecord};
use super::stock::{PlaneStock, StockParts, unstarted};
use crate::metrics::METRICS;
use crate::records::Loaded;

/// How long the sweep waits for one started device's stop before it goes on with the next one:
/// the delete waits for whatever has the device open.
const STOP_WAIT: Duration = Duration::from_secs(10);

/// How often the devices of nodes that are gone are looked for.
const GONE_NODES_EVERY: Duration = Duration::from_secs(60 * 60);

/// The sweep thread: one pass, then again [`SWEEP_RETRY_GAP`] apart, at most [`SWEEP_RETRIES`]
/// times, while one asks to run again. Then, on the first such thread (`stays`), the devices of
/// gone nodes from time to time, until the stock stops.
pub(super) fn sweep(stock: &Weak<PlaneStock>, stays: bool) {
    passes(stock);
    if !stays {
        return;
    }
    let mut last = Instant::now();
    loop {
        // Parked, it keeps nothing of the stock; whoever stops the stock wakes it.
        std::thread::park_timeout(GONE_NODES_EVERY.saturating_sub(last.elapsed()));
        let Some(stock) = stock.upgrade().filter(|stock| !stock.stopped()) else {
            return;
        };
        if last.elapsed() >= GONE_NODES_EVERY {
            sweep_gone_nodes(&stock);
            stock.parts().marks.settle(borne(stock.parts()).as_ref());
            last = Instant::now();
        }
    }
}

fn passes(stock: &Weak<PlaneStock>) {
    for round in 0..=SWEEP_RETRIES {
        let Some(stock) = stock.upgrade() else {
            return;
        };
        let again = !stock.stopped() && pass(&stock);
        if !again || round == SWEEP_RETRIES || stock.stopped_within(SWEEP_RETRY_GAP) {
            stock.sweep_ended();
            return;
        }
    }
}

/// One pass; answers whether to run again.
fn pass(stock: &Arc<PlaneStock>) -> bool {
    let mut again = false;
    for dev_id in stock.parts().hands.recorded() {
        if stock.stopped() {
            return false;
        }
        let Some(hand) = stock.parts().hands.try_enter(dev_id) else {
            // This process has it, and writes its record itself.
            continue;
        };
        stock.left_started(dev_id, true);
        again |= sweep_started(stock, hand);
    }
    again |= sweep_gone_nodes(stock);
    let left = sweep_unstarted(stock);
    stock.parts().marks.settle(borne(stock.parts()).as_ref());
    again | left
}

/// What is known of the device that a record names.
enum Seen {
    /// It is gone, or its delete was sent already and it goes with its last opener.
    Gone,
    /// It is there, with a disk or without.
    There { disk: bool },
    /// The kernel does not say.
    Unsure,
}

fn look(parts: &StockParts, dev_id: u32, record: &StartedRecord) -> Seen {
    let info = match parts.control.info(dev_id) {
        Ok(info) => info,
        Err(errno) if errno == rustix::io::Errno::NODEV.raw_os_error() => return Seen::Gone,
        Err(_) => return Seen::Unsure,
    };
    if info.ublksrv_flags != record.mark {
        return Seen::Gone;
    }
    let (Ok(devices), Ok(disk)) = (parts.host.devices(), parts.host.disk(dev_id)) else {
        return Seen::Unsure;
    };
    let is_another = match (record.disk_sequence, disk) {
        (Some(recorded), Some(disk)) => recorded != disk.sequence,
        _ => false,
    };
    if is_another || !devices.contains(&dev_id) {
        return Seen::Gone;
    }
    Seen::There {
        disk: disk.is_some(),
    }
}

/// Stops and deletes the started device in `hand`, where its record still names it; answers
/// whether to look at it again.
fn sweep_started(stock: &Arc<PlaneStock>, hand: InHand) -> bool {
    let parts = stock.parts();
    let dev_id = hand.dev_id();
    let done = |hand: InHand| {
        hand.gone();
        stock.left_started(dev_id, false);
        false
    };
    let record = match parts.hands.record(dev_id) {
        Loaded::Record(record) => record,
        Loaded::Absent => return done(hand),
        Loaded::OtherMajor(_) | Loaded::Unreadable(_) => {
            tracing::warn!(
                dev_id,
                "a started device's record cannot be read; the device stays"
            );
            hand.let_go();
            return false;
        }
    };
    let Some(mark) = DeviceMark::new(record.mark) else {
        return done(hand);
    };
    match look(parts, dev_id, &record) {
        Seen::Gone => return done(hand),
        Seen::There { .. } => {}
        Seen::Unsure => {
            hand.let_go();
            return true;
        }
    }
    match parts.marks.may_delete(mark, true) {
        Ok(MayDelete::Yes) => {}
        Ok(MayDelete::Never) => {
            hand.let_go();
            return false;
        }
        Ok(MayDelete::NotNow) | Err(_) => {
            hand.let_go();
            return true;
        }
    }
    // Once more, now that nobody else may delete it.
    let disk = match look(parts, dev_id, &record) {
        Seen::Gone => return done(hand),
        Seen::There { disk } => disk,
        Seen::Unsure => {
            hand.let_go();
            return true;
        }
    };
    stop(stock, hand, disk);
    false
}

/// Stops and deletes the started devices of processes whose node is gone from the host for good.
/// A node whose directory stands may come back for its devices, whatever its records say. Answers
/// whether to run again: such a process still lives.
fn sweep_gone_nodes(stock: &Arc<PlaneStock>) -> bool {
    let parts = stock.parts();
    let mut again = false;
    let mut by_mark: BTreeMap<DeviceMark, Vec<u32>> = BTreeMap::new();
    for (dev_id, info) in observe(parts).unwrap_or_default() {
        let mark = DeviceMark::new(info.ublksrv_flags).filter(|mark| !parts.marks.holds(*mark));
        if let Some(mark) = mark.filter(|_| !unstarted(&info)) {
            by_mark.entry(mark).or_default().push(dev_id);
        }
    }
    // The lock comes second: the next process of a node that is not gone needs it itself.
    by_mark.retain(|mark, _| node_is_gone(parts.marks.dir(), *mark));
    for (mark, devices) in by_mark {
        match parts.marks.may_delete(mark, true) {
            Ok(MayDelete::Yes) => {}
            Ok(MayDelete::Never) => continue,
            Ok(MayDelete::NotNow) | Err(_) => {
                again = true;
                continue;
            }
        }
        for dev_id in devices {
            if stock.stopped() {
                return false;
            }
            let Some(hand) = parts.hands.try_enter(dev_id) else {
                continue;
            };
            let is_theirs =
                |info: UblkDeviceInfo| info.ublksrv_flags == mark.value() && !unstarted(&info);
            match (parts.control.info(dev_id), parts.host.disk(dev_id)) {
                (Ok(info), Ok(disk)) if is_theirs(info) => {
                    tracing::warn!(
                        dev_id,
                        mark = %mark.file_name(),
                        "a node that is gone from this host left a started device; it is stopped"
                    );
                    METRICS.gone_nodes_devices_total.inc();
                    stock.left_started(dev_id, true);
                    stop(stock, hand, disk.is_some());
                }
                _ => hand.let_go(),
            }
        }
    }
    again
}

/// Stops the device in `hand`, which has a `disk` or none, and deletes it, on a thread of its
/// own: the delete waits for whatever has the device open, and this waits [`STOP_WAIT`] at most.
fn stop(stock: &Arc<PlaneStock>, hand: InHand, disk: bool) {
    let dev_id = hand.dev_id();
    let (ended, wait) = sync_channel(1);
    let deleter = Arc::clone(stock);
    let spawned = std::thread::Builder::new()
        .name("device-sweep-stop".to_owned())
        .spawn(move || {
            let parts = deleter.parts();
            let control = parts.control.as_ref();
            let _turn = parts.turns.stop_turn(TURN_WAIT);
            let deleted = if disk {
                teardown(control, &SystemClock, dev_id, || ()).map(|_| ())
            } else {
                delete_device(control, dev_id)
            };
            match deleted {
                Ok(()) => {
                    hand.gone();
                    deleter.left_started(dev_id, false);
                    tracing::debug!(dev_id, "the sweep stopped a gone process's device");
                }
                Err(error) => {
                    tracing::warn!(dev_id, %error, "a gone process's started device cannot be deleted");
                }
            }
            let _ = ended.send(());
        });
    if let Err(error) = spawned {
        tracing::warn!(dev_id, %error, "no thread stops a gone process's device");
        return;
    }
    if wait.recv_timeout(STOP_WAIT).is_err() {
        tracing::warn!(
            dev_id,
            "something has a gone process's device open; it goes with it"
        );
    }
}

/// Deletes the unstarted devices of gone processes, and removes what says nothing any more.
/// Answers whether to run again: a process that the stock's records name still lives, or a
/// deletion waited out a start.
fn sweep_unstarted(stock: &Arc<PlaneStock>) -> bool {
    let parts = stock.parts();
    let mut again = false;
    let yields_until = stock.pass();
    // The records first, then the devices: a recorded device was added before its record.
    let records = stock.records();
    let observed = match observe(parts) {
        Ok(observed) => observed,
        Err(error) => {
            tracing::debug!(%error, "the sweep cannot list the host's devices");
            return true;
        }
    };
    for (dev_id, mark) in &records {
        let is_stale = match (observed.get(dev_id), mark) {
            (Some(info), Some(mark)) => info.ublksrv_flags != mark.value() || !unstarted(info),
            _ => true,
        };
        if is_stale && !parts.hands.holds(*dev_id) {
            stock.remove_record(*dev_id);
        }
    }
    let named: BTreeSet<DeviceMark> = records.iter().filter_map(|(_, mark)| *mark).collect();
    let mut by_mark: BTreeMap<DeviceMark, Vec<u32>> = BTreeMap::new();
    for (dev_id, info) in &observed {
        // A device of this process is in hand a moment after it was added.
        let mark = DeviceMark::new(info.ublksrv_flags).filter(|mark| *mark != parts.marks.own());
        if let Some(mark) = mark.filter(|_| unstarted(info) && !parts.hands.holds(*dev_id)) {
            by_mark.entry(mark).or_default().push(*dev_id);
        }
    }
    for (mark, devices) in by_mark {
        match parts.marks.may_delete(mark, false) {
            Ok(MayDelete::Yes) => {
                for dev_id in devices {
                    again |= !delete_gone(stock, dev_id, mark, yields_until);
                }
            }
            Ok(MayDelete::NotNow) => again |= named.contains(&mark),
            Ok(MayDelete::Never) => {}
            Err(error) => {
                tracing::debug!(mark = %mark.file_name(), %error, "the sweep cannot read a mark");
            }
        }
    }
    take_unborne(parts, &observed);
    again
}

/// Deletes `dev_id` of the gone `mark`, whose lock this process holds: paced against starts, and
/// only where the device read again is still that mark's unstarted device. Answers whether the
/// device needs nothing more.
fn delete_gone(stock: &PlaneStock, dev_id: u32, mark: DeviceMark, yields_until: Instant) -> bool {
    if !stock.paced(yields_until) {
        return false;
    }
    let parts = stock.parts();
    let Some(hand) = parts.hands.try_enter(dev_id) else {
        return true;
    };
    let is_theirs = |info: UblkDeviceInfo| info.ublksrv_flags == mark.value() && unstarted(&info);
    if !parts.control.info(dev_id).is_ok_and(is_theirs) {
        hand.let_go();
        return true;
    }
    match delete_device(parts.control.as_ref(), dev_id) {
        Ok(()) => {
            tracing::debug!(dev_id, mark = %mark.file_name(), "the sweep deleted a gone process's device");
            stock.remove_record(dev_id);
            hand.gone();
            true
        }
        Err(error) => {
            tracing::debug!(dev_id, %error, "the sweep cannot delete a device");
            hand.let_go();
            false
        }
    }
}

/// The host's devices as the driver tells of them, read once.
fn observe(parts: &StockParts) -> agentrun_ublk::Result<BTreeMap<u32, UblkDeviceInfo>> {
    let devices = parts.host.devices()?.into_iter();
    let told = devices.filter_map(|dev_id| Some((dev_id, parts.control.info(dev_id).ok()?)));
    Ok(told.collect())
}

/// The marks that the host's devices carry; none where the host cannot be read.
fn borne(parts: &StockParts) -> Option<BTreeSet<u64>> {
    let observed = observe(parts).ok()?;
    Some(observed.values().map(|info| info.ublksrv_flags).collect())
}

/// Takes the locks of the gone marks that no device of `observed` carries: their files go where
/// the host, read again, says so too.
fn take_unborne(parts: &StockParts, observed: &BTreeMap<u32, UblkDeviceInfo>) {
    let Ok(entries) = std::fs::read_dir(parts.marks.dir()) else {
        return;
    };
    let borne: BTreeSet<u64> = observed.values().map(|info| info.ublksrv_flags).collect();
    let marks = entries
        .filter_map(|entry| DeviceMark::parse(entry.ok()?.file_name().to_str()?))
        .filter(|mark| !parts.marks.holds(*mark) && !borne.contains(&mark.value()));
    for mark in marks {
        let _ = parts.marks.may_delete(mark, false);
    }
}

#[cfg(test)]
#[path = "sweep.test.rs"]
mod tests;
