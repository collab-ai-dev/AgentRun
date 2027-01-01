//! One place of a load: the sandbox that holds it, the commands that the sandbox runs in a
//! window, and the sandbox that takes the place when that one ends.

use std::path::Path;
use std::time::Duration;

use agentrun_sdk::data_plane::{DataPlaneTarget, ExecRequest};
use agentrun_sdk::models::{CreateSandboxRequest, Sandbox};
use agentrun_sdk::{Client, SandboxId};
use serde::Serialize;
use serde_json::json;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::density::args::{Shell, Start};
use crate::density::calls::{Runs, micros};
use crate::density::draw::Draws;
use crate::density::guest::{self, AppTemplate, class_of};
use crate::density::lives::{Lives, Replacement};
use crate::density::mix::{self, Mix};
use crate::density::replay::{Player, Recordings};
use crate::density::windows::works;

/// What every place of a run shares.
#[derive(Debug)]
pub struct Load {
    pub client: Client,
    pub templates: Vec<AppTemplate>,
    pub start: Start,
    pub vcpus: u32,
    pub mem_mib: u32,
    pub shell: Shell,
    pub gateway_port: u16,
    pub business_port: u16,
    pub create_timeout: Duration,
    pub usable_timeout: Duration,
    pub poll: Duration,
    pub call_timeout: Duration,
    pub idle_reclaim_secs: u32,
    pub mix: Mix,
    pub places: u32,
    pub working_percent: u32,
    pub lives: Option<Lives>,
    pub recordings: Option<Recordings>,
    pub replace_after: u32,
    /// Which refused creates are sent again until they are served or their time is over: a count of
    /// its own in what follows them. None are where the load measures what a node takes.
    pub sent_again: Option<fn(&agentrun_sdk::Error) -> bool>,
    /// Before the burst: what the times of the run count from.
    pub began: Instant,
    /// No new command starts.
    pub stop: CancellationToken,
    /// The commands that run are given up.
    pub drop_calls: CancellationToken,
}

impl Load {
    /// The creates of `templates` through `client` and nothing after them, with the limits that a
    /// run has where none are named.
    pub fn new(client: Client, templates: Vec<AppTemplate>) -> Self {
        Load {
            client,
            templates,
            start: Start::Restore,
            vcpus: 2,
            mem_mib: 4_096,
            shell: Shell::Service,
            gateway_port: 8_080,
            business_port: 9_900,
            create_timeout: Duration::from_secs(300),
            usable_timeout: Duration::from_secs(300),
            poll: Duration::from_millis(100),
            call_timeout: Duration::from_secs(120),
            idle_reclaim_secs: 0,
            mix: Mix::default(),
            places: 0,
            working_percent: 100,
            lives: None,
            recordings: None,
            replace_after: 0,
            sent_again: None,
            began: Instant::now(),
            stop: CancellationToken::new(),
            drop_calls: CancellationToken::new(),
        }
    }

    /// Sleeps until `at`, or until the run is stopped.
    pub async fn rest_until(&self, at: Instant) {
        tokio::select! {
            () = tokio::time::sleep_until(at) => {}
            () = self.stop.cancelled() => {}
        }
    }

    /// The create of a sandbox of `template` that takes no stock.
    fn request(&self, template: &AppTemplate) -> Result<CreateSandboxRequest, String> {
        let source = match self.start {
            Start::Restore => json!({
                "kind": "restore", "from": {"kind": "startup"}, "template": template.name
            }),
            Start::Boot => json!({
                "kind": "boot", "template": template.name,
                "vcpus": self.vcpus, "mem_mib": self.mem_mib
            }),
        };
        let mut request = json!({"source": source, "delivery": {"warm": "never"}});
        if self.idle_reclaim_secs > 0 {
            request["idle_reclaim"] = json!({"after_secs": self.idle_reclaim_secs});
        }
        serde_json::from_value(request).map_err(|error| error.to_string())
    }

    /// Where a create of this run is served from.
    const fn served_from(&self) -> &'static str {
        match self.start {
            Start::Restore => "snapshot",
            Start::Boot => "template",
        }
    }

    /// Deletes `id`; one that is gone is no failure. Answers how long it took.
    pub async fn delete(&self, id: &SandboxId) -> Result<u64, String> {
        let began = Instant::now();
        let deleted = tokio::time::timeout(self.create_timeout, self.client.delete_sandbox(id));
        match deleted.await {
            Ok(Ok(_)) => Ok(micros(began.elapsed())),
            Ok(Err(error)) if matches!(error.status(), Some(404 | 410)) => {
                Ok(micros(began.elapsed()))
            }
            Ok(Err(error)) => Err(class_of(&error)),
            Err(_) => Err("no answer in time".to_owned()),
        }
    }
}

/// A sandbox, and how it is asked.
#[derive(Clone, Debug)]
pub struct Held {
    pub id: SandboxId,
    target: DataPlaneTarget,
    /// The session of the image's shell service that its commands run in, once it has one.
    session: Option<String>,
}

impl Held {
    /// Goes on with the target that a resume's record names.
    pub fn retarget(&mut self, target: DataPlaneTarget) {
        self.target = target;
        self.session = None;
    }
}

/// How a create went, its times from the moment that it was begun.
#[derive(Debug, Default)]
pub struct Followed {
    /// The sandbox, also of a create that failed later: it is to be deleted.
    pub held: Option<Held>,
    /// The VMM that runs it.
    pub backend: Option<String>,
    pub create_us: Option<u64>,
    pub ready_us: Option<u64>,
    pub shell_us: Option<u64>,
    pub usable_us: Option<u64>,
    /// The step that failed, and how.
    pub failure: Option<(&'static str, String)>,
    /// It runs another template: its business service answers the other's id, or its record names
    /// it.
    pub wrong_template: bool,
    /// How often the create was refused and sent again.
    pub resent: u32,
    pub runs: Runs,
}

/// Asks `$call` every `$load.poll` until it answers or `$deadline` passes, each call kept in
/// `$runs` under `$step`.
macro_rules! until {
    ($load:expr, $runs:expr, $step:literal, $began:expr, $deadline:expr, $call:expr) => {
        loop {
            let from = $began.elapsed();
            let error = match $call {
                Ok(answer) => {
                    $runs.record($step, "ok", from, $began.elapsed());
                    break Ok(answer);
                }
                Err(error) => error,
            };
            $runs.record($step, &error, from, $began.elapsed());
            if Instant::now() + $load.poll >= $deadline {
                break Err::<_, String>(error);
            }
            tokio::time::sleep($load.poll).await;
        }
    };
}

/// Whether a refused create is sent again by a caller that waits for every one: a retryable
/// refusal is, for a reason that the burst can outlast (a full lane), but not one for capacity,
/// since nothing in a burst frees any.
pub fn is_sent_again(error: &agentrun_sdk::Error) -> bool {
    let retryable = error.body().is_some_and(|body| body.retryable);
    outlasts(error.status(), retryable, &guest::code_of(error))
}

fn outlasts(status: Option<u16>, retryable: bool, code: &str) -> bool {
    (status == Some(503) || retryable) && code != "capacity_unavailable"
}

/// How long a refused create waits before it is sent again.
const RESEND: Duration = Duration::from_millis(500);

/// Creates a sandbox of `template` and follows it until it is usable. Its times and its limits
/// count from `began`.
pub async fn follow(load: &Load, template: &AppTemplate, began: Instant) -> Followed {
    let mut followed = Followed::default();
    if let Err(failure) = steps(load, template, began, &mut followed).await {
        followed.failure = Some(failure);
    }
    followed
}

type Failure = (&'static str, String);

async fn steps(
    load: &Load,
    template: &AppTemplate,
    began: Instant,
    followed: &mut Followed,
) -> Result<(), Failure> {
    let in_create = |why: String| ("create", why);
    let request = load.request(template).map_err(in_create)?;
    let served_by = began + load.create_timeout;
    let sandbox: Sandbox = loop {
        let from = began.elapsed();
        let answer = tokio::time::timeout_at(served_by, load.client.create_sandbox(&request)).await;
        let (error, again) = match answer {
            Ok(Ok(sandbox)) => {
                (followed.runs).record("create", "ok", from, began.elapsed());
                break sandbox;
            }
            Ok(Err(error)) => (
                class_of(&error),
                load.sent_again.is_some_and(|sent_again| sent_again(&error)),
            ),
            Err(_) => ("no answer in time".to_owned(), false),
        };
        (followed.runs).record("create", &error, from, began.elapsed());
        if !again || Instant::now() + RESEND >= served_by {
            return Err(in_create(error));
        }
        followed.resent += 1;
        tokio::time::sleep(RESEND).await;
    };
    followed.create_us = Some(micros(began.elapsed()));
    let id = SandboxId::parse(&sandbox.sandbox_id).map_err(|error| in_create(error.to_string()))?;
    let deadline = began + load.usable_timeout;
    let asked_by = deadline.into_std();
    let mut target = match DataPlaneTarget::from_record(&sandbox) {
        Ok(Some(target)) => target,
        Ok(None) | Err(_) => until!(
            load,
            followed.runs,
            "data plane",
            began,
            deadline,
            (load.client.data_plane(&id).await).map_err(|error| class_of(&error))
        )
        .map_err(|why| ("data plane", why))?,
    };
    let holds = |target: &DataPlaneTarget| {
        Some(Held {
            id,
            target: target.clone(),
            session: None,
        })
    };
    // From here on the sandbox is there to be deleted, whatever fails.
    followed.held = holds(&target);
    followed.backend = Some(sandbox.backend.to_string());
    let served = sandbox
        .served_from
        .map(|from| from.to_string())
        .unwrap_or_default();
    if served != load.served_from() {
        return Err(in_create(format!(
            "served from {served:?}, not {:?}",
            load.served_from()
        )));
    }
    let runs = &mut followed.runs;
    match load.shell {
        Shell::Service => {
            until!(
                load,
                runs,
                "ready",
                began,
                deadline,
                guest::ping(&load.client, &mut target, load.gateway_port, asked_by).await
            )
            .map_err(|why| ("ready", why))?;
            followed.ready_us = Some(micros(began.elapsed()));
            until!(
                load,
                runs,
                "shell",
                began,
                deadline,
                guest::shell(&load.client, &mut target, load.gateway_port, asked_by).await
            )
            .map_err(|why| ("shell", why))?;
            followed.shell_us = Some(micros(began.elapsed()));
            let answers = until!(
                load,
                runs,
                "usable",
                began,
                deadline,
                guest::business_id(&load.client, &mut target, load.business_port, asked_by).await
            )
            .map_err(|why| ("usable", why))?;
            if answers != template.id {
                followed.wrong_template = true;
                return Err(("usable", "the id of another template".to_owned()));
            }
        }
        Shell::Agent => {
            followed.ready_us = followed.create_us;
            until!(
                load,
                runs,
                "shell",
                began,
                deadline,
                agent(load, &id, "true", guest::CALL).await
            )
            .map_err(|why| ("shell", why))?;
            followed.shell_us = Some(micros(began.elapsed()));
            if !sandbox.template.contains(&template.name) {
                followed.wrong_template = true;
                return Err(("usable", "the record of another template".to_owned()));
            }
        }
    }
    followed.usable_us = Some(micros(began.elapsed()));
    // The calls renewed the ticket of the target where it ran out.
    followed.held = holds(&target);
    Ok(())
}

/// Runs `command` with the guest's agent: what it printed.
pub(super) async fn agent(
    load: &Load,
    id: &SandboxId,
    command: &str,
    bound: Duration,
) -> Result<String, String> {
    let run = async {
        let agent = load
            .client
            .agent(id)
            .await
            .map_err(|error| class_of(&error))?;
        let output = agent
            .run(&ExecRequest::new(["bash", "-c", command]))
            .await
            .map_err(|error| class_of(&error))?;
        if output.exit_code != 0 {
            return Err(format!("the shell exited {}", output.exit_code));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    tokio::time::timeout(bound, run)
        .await
        .unwrap_or_else(|_| Err("the command had no answer within its bound".to_owned()))
}

/// One command that ran: a line of the played table.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Played {
    /// The work window, from 1.
    pub window: u32,
    pub place: u32,
    /// The template's id, or `-` where the commands are the same in every template.
    pub template: String,
    pub recording: String,
    pub step: usize,
    pub kind: String,
    /// When it was sent, from before the burst.
    pub at_secs: f64,
    /// From the request to the answer.
    pub took_us: u64,
    /// The command's own time in the guest.
    pub guest_us: Option<u64>,
    pub exit: Option<i64>,
    pub failure: Option<String>,
}

/// The columns of the played table.
pub const PLAYED_COLUMNS: &str =
    "window\tplace\ttemplate\trecording\tstep\tkind\tat_secs\ttook_us\tguest_us\texit\tfailure";

impl Played {
    /// The line of the table, `-` for what there is none of.
    pub fn line(&self) -> String {
        let shown = |value: Option<String>| value.unwrap_or_else(|| "-".to_owned());
        let plain = |text: &str| text.replace(['\t', '\n', '\r'], " ");
        [
            self.window.to_string(),
            self.place.to_string(),
            plain(&self.template),
            plain(&self.recording),
            self.step.to_string(),
            plain(&self.kind),
            format!("{:.3}", self.at_secs),
            self.took_us.to_string(),
            shown(self.guest_us.map(|us| us.to_string())),
            shown(self.exit.map(|exit| exit.to_string())),
            shown(self.failure.as_deref().map(plain)),
        ]
        .join("\t")
    }
}

/// Appends `lines` to the table at `path`.
pub fn append(path: &Path, lines: &[Played]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut text = String::new();
    for played in lines {
        text.push_str(&played.line());
        text.push('\n');
    }
    std::fs::OpenOptions::new()
        .append(true)
        .open(path)?
        .write_all(text.as_bytes())
}

/// What a place did in a window.
#[derive(Debug, Default)]
pub struct Work {
    pub played: Vec<Played>,
    /// The commands that were given up because the run was.
    pub stopped: u64,
    pub replacements: Vec<Replacement>,
    /// The sandboxes that could not be deleted.
    pub undeleted: Vec<SandboxId>,
}

/// A window with work.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    /// Its number, from 0 through the whole run: it seeds the draws and picks who works.
    pub number: u32,
    /// The mean pause of the mix; `None` in a replay.
    pub gap_secs: Option<f64>,
    pub opens: Instant,
    pub deadline: Instant,
}

/// Where a command comes from, for its line of the table.
struct Origin {
    window: u32,
    template: String,
    recording: String,
    step: usize,
    kind: String,
    /// A status other than 0 is a failure: the bench's own commands succeed.
    exits_zero: bool,
}

/// One place of a load.
#[derive(Debug)]
pub struct Place {
    index: u32,
    template: usize,
    pub held: Option<Held>,
    /// When the sandbox's life is over, once it has begun.
    ends_at: Option<Instant>,
    lives: Draws,
    /// The commands of the sandbox that holds the place.
    commands: u32,
    /// The recordings that the place began.
    turn: u32,
    player: Option<Player>,
    /// No work window was opened yet.
    unopened: bool,
}

impl Place {
    /// The place of the create `index` of a run over `templates` templates, which are used in
    /// turn, held by `held`.
    pub fn new(index: u32, templates: usize, held: Option<Held>) -> Self {
        Place {
            index,
            template: index as usize % templates.max(1),
            held,
            ends_at: None,
            lives: Draws::of_lives(index),
            commands: 0,
            turn: u32::try_from(index as usize / templates.max(1)).unwrap_or(u32::MAX),
            player: None,
            unopened: true,
        }
    }

    /// The place's number.
    pub const fn index(&self) -> u32 {
        self.index
    }

    /// Runs one command of the kind `kind` in the sandbox, for a check of the mix.
    pub async fn probe(&mut self, load: &Load, kind: mix::Kind) -> Result<u64, String> {
        let origin = Origin {
            window: 0,
            template: "-".to_owned(),
            recording: kind.as_str().to_owned(),
            step: 0,
            kind: kind.as_str().to_owned(),
            exits_zero: true,
        };
        let mut work = Work::default();
        self.run(load, &mix::command(kind, 0), origin, &mut work)
            .await;
        match work.played.pop() {
            Some(Played {
                guest_us: Some(us),
                failure: None,
                ..
            }) => Ok(us),
            Some(played) => Err(played.failure.unwrap_or_default()),
            None => Err("the run was stopped".to_owned()),
        }
    }

    /// The place through one window.
    pub async fn work(&mut self, load: &Load, window: Window) -> Work {
        let mut work = Work::default();
        if std::mem::take(&mut self.unopened) {
            self.begin(load, window.opens);
        }
        if let Some(gap) = window.gap_secs {
            self.toil(load, window, gap, &mut work).await;
        } else {
            self.replay(load, window, &mut work).await;
        }
        work
    }

    /// The first lives begin all at once, when the first window of work opens; the population is
    /// old by then.
    fn begin(&mut self, load: &Load, opens: Instant) {
        if self.held.is_none() {
            return;
        }
        if load.recordings.is_some() {
            let part = Draws::of_starts(self.index).unit();
            self.next_recording(load, part, opens);
        } else if let Some(lives) = &load.lives {
            self.ends_at = Some(opens + Duration::from_secs_f64(lives.rest(&mut self.lives)));
        }
    }

    /// The sandbox begins the place's next recording, at a whole life's pace.
    fn next_recording(&mut self, load: &Load, part: f64, now: Instant) {
        let id = &load.templates[self.template].id;
        let recording = (load.recordings.as_ref()).and_then(|all| all.of_turn(id, self.turn));
        self.turn = self.turn.wrapping_add(1);
        let life = (load.lives.as_ref()).map(|lives| lives.whole(&mut self.lives));
        let now = now.saturating_duration_since(load.began);
        self.player = recording.map(|recording| Player::begin(recording, life, part, now));
    }

    /// The mix: a closed loop of pauses and commands, until the window or the sandbox's life ends.
    /// A place that does not work rests, and its sandbox's life ends all the same.
    async fn toil(&mut self, load: &Load, window: Window, gap: f64, work: &mut Work) {
        let mut draws = Draws::of(window.number, self.index);
        let mut bodies = Draws::of_bodies(window.number, self.index);
        let working = works(window.number, self.index, load.places, load.working_percent);
        loop {
            let until = (self.ends_at).map_or(window.deadline, |ends| ends.min(window.deadline));
            if working && self.held.is_some() {
                self.commands_until(load, window, gap, until, (&mut draws, &mut bodies), work)
                    .await;
            } else {
                load.rest_until(until).await;
            }
            if load.stop.is_cancelled() || Instant::now() >= window.deadline {
                return;
            }
            self.replace(load, work).await;
        }
    }

    async fn commands_until(
        &mut self,
        load: &Load,
        window: Window,
        gap: f64,
        until: Instant,
        (draws, bodies): (&mut Draws, &mut Draws),
        work: &mut Work,
    ) {
        while !load.stop.is_cancelled() {
            let next = Instant::now() + Duration::from_secs_f64(draws.pause(gap));
            // A command that would start after the end is not started, and its kind not drawn.
            if next >= until {
                load.rest_until(until).await;
                return;
            }
            load.rest_until(next).await;
            if load.stop.is_cancelled() {
                return;
            }
            let kind = load.mix.pick(draws.percent());
            let origin = Origin {
                window: window.number,
                template: "-".to_owned(),
                recording: kind.as_str().to_owned(),
                step: 0,
                kind: kind.as_str().to_owned(),
                exits_zero: true,
            };
            let command = mix::command(kind, bodies.number());
            self.run(load, &command, origin, work).await;
            self.commands += 1;
            if load.replace_after > 0 && self.commands >= load.replace_after {
                self.ends_at = Some(Instant::now());
                return;
            }
        }
    }

    /// Recorded work: each call when it is due, and the next sandbox once a recording is played.
    async fn replay(&mut self, load: &Load, window: Window, work: &mut Work) {
        let at = |instant: Instant| instant.saturating_duration_since(load.began);
        if let Some(player) = &mut self.player {
            player.resume(at(window.opens));
        }
        loop {
            let upcoming = (self.player.as_ref())
                .filter(|_| self.held.is_some())
                .map(|player| {
                    let next = player.upcoming();
                    next.map(|(step, call, due)| {
                        (player.name().to_owned(), step, call.clone(), due)
                    })
                });
            let Some(upcoming) = upcoming else {
                // The place is empty for the rest of the run.
                load.rest_until(window.deadline).await;
                break;
            };
            let Some((recording, step, call, due)) = upcoming else {
                if load.stop.is_cancelled() || Instant::now() >= window.deadline {
                    break;
                }
                self.replace(load, work).await;
                self.next_recording(load, 0.0, Instant::now());
                continue;
            };
            let due = load.began + due;
            load.rest_until(due.min(window.deadline)).await;
            if load.stop.is_cancelled() || due >= window.deadline {
                break;
            }
            let origin = Origin {
                window: window.number,
                template: load.templates[self.template].id.clone(),
                recording,
                step,
                kind: call.kind,
                exits_zero: false,
            };
            let began = Instant::now();
            self.run(load, &mix::timed(&call.command), origin, work)
                .await;
            if let Some(player) = &mut self.player {
                player.made(at(began), at(Instant::now()));
            }
        }
        if let Some(player) = &mut self.player {
            player.stand(at(Instant::now().max(window.deadline)));
        }
    }

    /// Ends the sandbox and has one of the same template take its place. One that fails leaves
    /// the place empty for the rest of the run.
    async fn replace(&mut self, load: &Load, work: &mut Work) {
        self.ends_at = None;
        self.commands = 0;
        let Some(held) = self.held.take() else {
            return;
        };
        let mut replacement = Replacement::default();
        match load.delete(&held.id).await {
            Ok(us) => replacement.delete_us = Some(us),
            Err(why) => {
                replacement.failures.push(format!("delete: {why}"));
                work.undeleted.push(held.id);
            }
        }
        let followed = follow(load, &load.templates[self.template], Instant::now()).await;
        replacement.create_us = followed.create_us;
        replacement.ready_us = followed.ready_us;
        replacement.usable_us = followed.usable_us;
        match (followed.failure, followed.held) {
            (None, held) => {
                self.held = held;
                if load.recordings.is_none()
                    && let Some(lives) = &load.lives
                {
                    let life = Duration::from_secs_f64(lives.whole(&mut self.lives));
                    self.ends_at = Some(Instant::now() + life);
                }
            }
            (Some((phase, why)), held) => {
                replacement.failures.push(format!("{phase}: {why}"));
                if let Some(held) = held
                    && load.delete(&held.id).await.is_err()
                {
                    work.undeleted.push(held.id);
                }
            }
        }
        work.replacements.push(replacement);
    }

    /// Runs `command` in the sandbox and keeps its line. After a failure the session is forgotten:
    /// a command that is stuck in it fails one call, and not all that follow.
    async fn run(&mut self, load: &Load, command: &str, origin: Origin, work: &mut Work) {
        let Some(held) = &mut self.held else {
            return;
        };
        let began = Instant::now();
        let asked = tokio::select! {
            asked = ask(load, held, command) => asked,
            () = load.drop_calls.cancelled() => {
                held.session = None;
                work.stopped += 1;
                return;
            }
        };
        let took = began.elapsed();
        let (guest_us, exit, failure) = match asked {
            Ok(answered) if origin.exits_zero && answered.exit != 0 => (
                Some(answered.guest_us),
                Some(answered.exit),
                Some(format!("exited {}", answered.exit)),
            ),
            Ok(answered) => {
                held.session = answered.session;
                (Some(answered.guest_us), Some(answered.exit), None)
            }
            Err(why) => (None, None, Some(why)),
        };
        if failure.is_some() {
            held.session = None;
        }
        work.played.push(Played {
            window: origin.window + 1,
            place: self.index,
            template: origin.template,
            recording: origin.recording,
            step: origin.step,
            kind: origin.kind,
            at_secs: began.saturating_duration_since(load.began).as_secs_f64(),
            took_us: micros(took),
            guest_us,
            exit,
            failure,
        });
    }
}

/// The path that the image's shell service runs a command at.
const EXEC: &str = "/v1/bash/exec";

/// Asks the sandbox to run `command`, and reads what the command said of itself.
async fn ask(load: &Load, held: &mut Held, command: &str) -> Result<mix::Answered, String> {
    let began = Instant::now();
    match load.shell {
        Shell::Service => {
            let body = mix::request(command, held.session.as_deref());
            let (status, answer) = guest::exchange(
                &load.client,
                &mut held.target,
                load.gateway_port,
                "POST",
                EXEC,
                Some(body),
                load.call_timeout,
            )
            .await?;
            if status != 200 {
                return Err(format!("the shell service answered {status}"));
            }
            mix::answered(&answer, began.elapsed())
        }
        Shell::Agent => {
            let output = agent(load, &held.id, command, load.call_timeout).await?;
            let (guest_us, exit) = mix::marked(&output, began.elapsed())?;
            Ok(mix::Answered {
                guest_us,
                exit,
                session: None,
            })
        }
    }
}

/// Whether the sandbox still runs a command.
pub async fn serves(load: &Load, held: &mut Held) -> Result<(), String> {
    held.session = None;
    ask(load, held, &mix::timed("echo serving")).await.map(drop)
}

#[cfg(test)]
#[path = "place.test.rs"]
mod tests;
