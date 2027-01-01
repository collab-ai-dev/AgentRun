//! Pauses and resumes beside a full host: some of the sandboxes, a few at a time, once the work is
//! over.

use std::sync::Arc;

use agentrun_sdk::PauseOutcome;
use agentrun_sdk::data_plane::DataPlaneTarget;
use agentrun_sdk::models::{PauseRequest, ResumeRequest};
use serde::Serialize;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::density::calls::micros;
use crate::density::draw::Draws;
use crate::density::guest::class_of;
use crate::density::place::{Held, Load, serves};
use crate::density::report::Spread;

/// How many are paused at a time.
const AT_ONCE: usize = 4;

/// How the pauses and the resumes of a run went. Each step is timed by the answer of its call.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Pauses {
    pub asked: usize,
    pub pause_us: Option<Spread>,
    pub resume_us: Option<Spread>,
    /// The first command after the resume, its connection among it.
    pub first_command_us: Option<Spread>,
    pub failures: Vec<String>,
}

/// `most` of `count` places, each at most once, the same ones in every run.
pub fn drawn(count: usize, most: usize) -> Vec<usize> {
    let mut places: Vec<usize> = (0..count).collect();
    let mut draws = Draws::of_pauses();
    let kept = most.min(count);
    for at in 0..kept {
        let left = (count - at) as u64;
        places.swap(at, at + (draws.number() % left) as usize);
    }
    places.truncate(kept);
    places
}

/// Pauses `most` of `held`, resumes each at once and runs one command in it.
pub async fn sample(load: &Arc<Load>, held: &[Held], most: usize) -> Pauses {
    let turns = Arc::new(Semaphore::new(AT_ONCE));
    let mut asked = JoinSet::new();
    for at in drawn(held.len(), most) {
        let (load, turns, mut held) = (Arc::clone(load), Arc::clone(&turns), held[at].clone());
        asked.spawn(async move {
            let _turn = turns.acquire().await;
            once(&load, &mut held).await
        });
    }
    let mut pauses = Pauses {
        asked: asked.len(),
        ..Pauses::default()
    };
    let mut times: [Vec<u64>; 3] = Default::default();
    for one in asked.join_all().await {
        match one {
            Ok(took) => {
                for (all, one) in times.iter_mut().zip(took) {
                    all.push(one);
                }
            }
            Err(why) => pauses.failures.push(why),
        }
    }
    let [pause, resume, first] = times;
    pauses.pause_us = Spread::of(pause);
    pauses.resume_us = Spread::of(resume);
    pauses.first_command_us = Spread::of(first);
    pauses
}

/// The times of the pause, of the resume and of the first command after it.
async fn once(load: &Load, held: &mut Held) -> Result<[u64; 3], String> {
    let began = Instant::now();
    let paused = load
        .client
        .pause_sandbox(&held.id, &PauseRequest::default())
        .await
        .map_err(|error| format!("pause: {}", class_of(&error)))?;
    if let PauseOutcome::Archiving(_) = paused {
        return Err("pause: it was archived, and is not to be timed".to_owned());
    }
    let pause = micros(began.elapsed());
    let began = Instant::now();
    let resumed = load
        .client
        .resume_sandbox(&held.id, &ResumeRequest::default())
        .await
        .map_err(|error| format!("resume: {}", class_of(&error)))?;
    let resume = micros(began.elapsed());
    if let Ok(Some(target)) = DataPlaneTarget::from_record(&resumed) {
        held.retarget(target);
    }
    let began = Instant::now();
    serves(load, held)
        .await
        .map_err(|why| format!("first command: {why}"))?;
    Ok([pause, resume, micros(began.elapsed())])
}

#[cfg(test)]
#[path = "pauses.test.rs"]
mod tests;
