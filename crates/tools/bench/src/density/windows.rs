//! The windows of a run: which places work in one, and what their figures say together.
//!
//! - The working places are one block, and the block moves on with each window: a guest that worked
//!   rests while others work, and what it keeps after its work adds up until every place has
//!   worked once. So the figures count from the window after that.
//! - A run is steady while what a guest costs does not rise from window to window.

use serde::Serialize;

/// Whether `place` of `places` works in the work window `window`, both from 0, where `percent` of
/// the places work at a time.
pub fn works(window: u32, place: u32, places: u32, percent: u32) -> bool {
    if places == 0 {
        return false;
    }
    let (places, place) = (u64::from(places), u64::from(place));
    let working = (places * u64::from(percent)).div_ceil(100);
    let first = u64::from(window) * working % places;
    (place + places - first) % places < working
}

/// The first work window, from 0, whose figures count: every place has worked in the ones before.
pub fn first_steady(percent: u32) -> u32 {
    100u32.div_ceil(percent.clamp(1, 100))
}

/// The slope above which a run is still climbing, as a share of the mean a window.
const STEADY_SLOPE: f64 = 0.02;
/// The steady windows below which there is no slope.
const STEADY_WINDOWS: usize = 3;

/// Whether what a guest costs stands still.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Steady {
    Steady,
    NotSteady,
    /// Too few windows to tell: no density may be quoted from the run.
    Unknown,
}

/// What a guest cost over the steady windows of a run.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Climb {
    /// The first steady window, from 1 as reports number them.
    pub first_steady_window: u32,
    pub windows: usize,
    pub mean_leaf_mib: Option<f64>,
    /// By least squares, in MiB a window.
    pub slope_mib_a_window: Option<f64>,
    pub steady: Steady,
}

/// Judges the memory of a guest at the end of each work window, in order, where `percent` of the
/// places work at a time.
pub fn climb(leaf_mib: &[f64], percent: u32) -> Climb {
    let first = first_steady(percent);
    let steady = leaf_mib.get(first as usize..).unwrap_or_default();
    let count = steady.len() as f64;
    let mean = (!steady.is_empty()).then(|| steady.iter().sum::<f64>() / count);
    let slope = mean.filter(|_| steady.len() >= STEADY_WINDOWS).map(|mean| {
        let middle = (count - 1.0) / 2.0;
        let (mut over, mut under) = (0.0, 0.0);
        for (at, mib) in steady.iter().enumerate() {
            let from_middle = at as f64 - middle;
            over += from_middle * (mib - mean);
            under += from_middle * from_middle;
        }
        over / under
    });
    Climb {
        first_steady_window: first + 1,
        windows: steady.len(),
        mean_leaf_mib: mean,
        slope_mib_a_window: slope,
        steady: match (mean, slope) {
            (Some(mean), Some(slope)) if slope > STEADY_SLOPE * mean => Steady::NotSteady,
            (Some(_), Some(_)) => Steady::Steady,
            _ => Steady::Unknown,
        },
    }
}

#[cfg(test)]
#[path = "windows.test.rs"]
mod tests;
