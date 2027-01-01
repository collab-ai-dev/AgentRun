//! The pager's counters.

use agentrun_metrics::{Collection, Counter};

/// The pagers' metrics; the remote process registers [`METRICS`] in its registry.
#[derive(Collection)]
#[metrics(prefix = "agentrun_pager_")]
pub struct PagerMetrics {
    /// Faults read from the descriptors.
    faults_total: Counter,
    /// Pages installed with data.
    pages_served_total: Counter,
    /// Pages installed as zero.
    zero_pages_total: Counter,
    /// Ranges the guests discarded.
    removed_ranges_total: Counter,
    /// Installs deferred while a removal was unread.
    deferred_installs_total: Counter,
    /// Faults that waited for a span in flight.
    coalesced_faults_total: Counter,
    /// Pages playback installed.
    playback_pages_total: Counter,
    /// Frames of compressed generations decoded.
    decoded_frames_total: Counter,
    /// Frame reads answered from frames a generation keeps.
    kept_frame_reads_total: Counter,
    /// Frame reads answered by the decode that another reader of the generation ran.
    shared_decodes_total: Counter,
}

impl std::fmt::Debug for PagerMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PagerMetrics")
            .field("faults", &self.faults_total.value())
            .finish()
    }
}

impl PagerMetrics {
    pub fn fault(&self) {
        self.faults_total.inc();
    }

    pub fn served(&self, pages: u64) {
        self.pages_served_total.add(pages);
    }

    pub fn zeroed(&self, pages: u64) {
        self.zero_pages_total.add(pages);
    }

    pub fn removed(&self) {
        self.removed_ranges_total.inc();
    }

    pub fn deferred(&self) {
        self.deferred_installs_total.inc();
    }

    pub fn coalesced(&self) {
        self.coalesced_faults_total.inc();
    }

    pub fn played(&self, pages: u64) {
        self.playback_pages_total.add(pages);
    }

    pub fn decoded_frames(&self, frames: u64) {
        self.decoded_frames_total.add(frames);
    }

    pub fn kept_frame_reads(&self, frames: u64) {
        self.kept_frame_reads_total.add(frames);
    }

    pub fn shared_decodes(&self, frames: u64) {
        self.shared_decodes_total.add(frames);
    }

    /// Frames decoded since the process started.
    pub fn frames_decoded(&self) -> u64 {
        self.decoded_frames_total.value()
    }

    /// Frame reads answered from kept frames since the process started.
    pub fn frames_kept(&self) -> u64 {
        self.kept_frame_reads_total.value()
    }

    /// Pages a playback installed since the process started.
    pub fn pages_played(&self) -> u64 {
        self.playback_pages_total.value()
    }

    /// Ranges the guest gave back since the process started.
    pub fn ranges_removed(&self) -> u64 {
        self.removed_ranges_total.value()
    }

    /// Faults counted since the process started.
    pub fn faults(&self) -> u64 {
        self.faults_total.value()
    }
}

/// The metrics of this process's pagers.
pub static METRICS: PagerMetrics = PagerMetrics::new();

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
