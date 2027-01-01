//! The random choices of a load. Each place draws from a stream of its own in each window, so two
//! runs give their sandboxes the same pauses and the same commands, and differ only by what is
//! measured.

/// The window of the stream that lives are drawn from.
const LIVES: u32 = u32::MAX;
/// The window of the stream that says how far into its recording a first sandbox starts.
const STARTS: u32 = u32::MAX - 1;
/// The windows of the streams that what is random inside a command is drawn from are counted
/// down from here.
const BODIES: u32 = u32::MAX - 2;

/// A pause is cut at this many means.
const LONGEST_PAUSE: f64 = 5.0;

/// A stream of numbers (SplitMix64).
#[derive(Clone, Debug)]
pub struct Draws(u64);

impl Draws {
    /// The stream of the pauses and commands of `place` in work window `window`, both from 0.
    pub fn of(window: u32, place: u32) -> Self {
        Draws(u64::from(window) << 32 | u64::from(place))
    }

    /// The stream of the lives of `place`: another mix of commands moves no life.
    pub fn of_lives(place: u32) -> Self {
        Draws::of(LIVES, place)
    }

    /// The stream of where the first sandbox of `place` starts in its recording.
    pub fn of_starts(place: u32) -> Self {
        Draws::of(STARTS, place)
    }

    /// The stream of what is random inside the commands of `place` in `window`: another command
    /// moves neither a pause nor the kind of the next one.
    pub fn of_bodies(window: u32, place: u32) -> Self {
        Draws::of(BODIES.saturating_sub(window), place)
    }

    /// The stream that the places to pause are drawn from, once the work is over.
    pub fn of_pauses() -> Self {
        Draws::of(BODIES, u32::MAX)
    }

    /// A stream of its own, for draws that are no part of a load.
    pub const fn seeded(seed: u64) -> Self {
        Draws(seed)
    }

    /// The next number.
    pub fn number(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// A number from 0 to 1, 1 left out.
    pub fn unit(&mut self) -> f64 {
        const WHOLE: f64 = (1u64 << 53) as f64;
        (self.number() >> 11) as f64 / WHOLE
    }

    /// A pause in seconds, from an exponential distribution with `mean`, cut at five means.
    pub fn pause(&mut self, mean: f64) -> f64 {
        (-(1.0 - self.unit()).ln()).min(LONGEST_PAUSE) * mean
    }

    /// A number from 0 to 99.
    pub fn percent(&mut self) -> u32 {
        (self.number() % 100) as u32
    }

    /// A draw from the normal distribution.
    pub fn normal(&mut self) -> f64 {
        let (first, second) = (self.unit(), self.unit());
        (-2.0 * (1.0 - first).ln()).sqrt() * (std::f64::consts::TAU * second).cos()
    }
}

#[cfg(test)]
#[path = "draw.test.rs"]
mod tests;
