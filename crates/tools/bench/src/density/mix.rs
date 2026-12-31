//! The commands that the sandboxes of a load run: ten kinds, each one body of bash, and the mixes
//! that say how many of a hundred commands are of each.
//!
//! - A command times itself in the guest: the wrapper around the body reads the shell's clock
//!   before and after it and prints the time and the exit status on a last line of their own. So
//!   the way through the node, the image's service and this bench is no part of the time.
//! - What is random inside a body is drawn here and given to it: a guest's own choice would not
//!   repeat.
//! - Two runs compare only if they ran the same bodies: a report names their digest.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// A kind of command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A handful of short processes.
    Look,
    /// Reads some 500 files that every sandbox of the image shares.
    Search,
    /// Tens of MiB of its own memory, freed at the exit.
    Python,
    /// 8 MiB of new file data; the last four results stay.
    Write,
    /// Seconds of every vCPU.
    Build,
    /// Thousands of files, which stay until the next one.
    Install,
    /// Hundreds of MiB of its own memory, freed at the exit.
    Data,
    /// Maps tens of MiB of the image.
    Tools,
    /// Reads a fourth of the image's packages.
    Scan,
    /// Has the guest's kernel cache every name and inode.
    Walk,
}

impl Kind {
    /// Every kind, in the order that a mix adds its shares up in.
    pub const ALL: [Kind; 10] = [
        Kind::Look,
        Kind::Search,
        Kind::Python,
        Kind::Write,
        Kind::Build,
        Kind::Install,
        Kind::Data,
        Kind::Tools,
        Kind::Scan,
        Kind::Walk,
    ];

    /// The kind's name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::Look => "look",
            Kind::Search => "search",
            Kind::Python => "python",
            Kind::Write => "write",
            Kind::Build => "build",
            Kind::Install => "install",
            Kind::Data => "data",
            Kind::Tools => "tools",
            Kind::Scan => "scan",
            Kind::Walk => "walk",
        }
    }

    /// The kind's body. It runs in a shell of its own under `/tmp/activity`; `$drawn` is a random
    /// number.
    pub const fn body(self) -> &'static str {
        match self {
            Kind::Look => {
                r#"ls -la / /etc /opt /usr/bin > /dev/null
cat /etc/os-release /proc/meminfo > /dev/null
ps aux | wc -l > /dev/null
df -h / > /dev/null"#
            }
            Kind::Search => {
                r#"find /usr/lib/python3* /usr/local/lib -name '*.py' 2> /dev/null | head -n 500 |
    xargs grep -l 'import os' | wc -l"#
            }
            Kind::Python => {
                r#"python3 -c '
import hashlib, json
rows = [{"i": i, "h": hashlib.sha256(str(i).encode()).hexdigest()} for i in range(60000)]
print(len(json.loads(json.dumps(rows))))
'"#
            }
            Kind::Write => {
                r#"file=/tmp/activity/$((drawn % 4))
head -c 8388608 /dev/urandom > "$file" && gzip -1 -f "$file" && sha256sum "$file.gz""#
            }
            Kind::Build => {
                r#"rm -rf /tmp/activity/build && mkdir -p /tmp/activity/build && cd /tmp/activity/build || exit 1
for n in 1 2 3 4 5 6; do
    cat > "part$n.cpp" << END
#include <iostream>
#include <map>
#include <regex>
#include <string>
int part$n(const std::string& text) {
    std::regex pattern("([a-z]+)-([0-9]+)");
    std::smatch found;
    std::map<std::string, int> seen;
    if (std::regex_search(text, found, pattern)) seen[found[1]] = std::stoi(found[2]) + $n;
    return seen.size();
}
END
done
echo 'int main() { return 0; }' > main.cpp
printf 'app: main.o part1.o part2.o part3.o part4.o part5.o part6.o\n\tg++ -o $@ $^\n%%.o: %%.cpp\n\tg++ -O2 -c -o $@ $<\n' > Makefile
make -s -j2 && ./app"#
            }
            Kind::Install => {
                r#"rm -rf /tmp/activity/site && mkdir -p /tmp/activity/site || exit 1
site=/opt/python3.12/lib/python3.12/site-packages python=python3.12 packages='pandas numpy'
if [ ! -d "$site/pandas" ]; then
    python=python3.11 packages='numpy matplotlib jedi'
    site=$(python3.11 -c 'import numpy, os; print(os.path.dirname(os.path.dirname(numpy.__file__)))') || exit 1
fi
tar -C "$site" --exclude=__pycache__ -cf - $packages | tar -C /tmp/activity/site -xf - || exit 1
"$python" -m compileall -q -j 2 /tmp/activity/site > /dev/null
[ -n "$(find /tmp/activity/site -name '*.pyc' -print -quit)" ]"#
            }
            Kind::Data => {
                r#"python=python3.12
[ -d /opt/python3.12/lib/python3.12/site-packages/pandas ] || python=python3.11
"$python" -c '
import numpy
draws = numpy.random.default_rng(1)
rows = 4000000
k = draws.integers(0, 50000, rows)
a, b, c = draws.random(rows), draws.random(rows), draws.random(rows)
try:
    import pandas
except ImportError:
    order = numpy.lexsort((a, k))
    k, a, b, c = k[order], a[order], b[order], c[order]
    starts = numpy.flatnonzero(numpy.concatenate(([True], k[1:] != k[:-1])))
    numpy.add.reduceat(a, starts), numpy.add.reduceat(b, starts)
    numpy.maximum.reduceat(c, starts)
    print(len(starts))
else:
    table = pandas.DataFrame({"k": k, "a": a, "b": b, "c": c})
    groups = table.groupby("k").agg({"a": "mean", "b": "sum", "c": "max"})
    table.sort_values(["k", "a"])
    print(len(groups))
'"#
            }
            Kind::Tools => {
                r#"if [ -d /opt/python3.12/lib/python3.12/site-packages/pandas ]; then
    python3.12 -c 'import numpy, pandas, ssl, sqlite3'
else
    python3.11 -c 'import numpy, matplotlib, jedi, ssl, sqlite3'
fi || exit 1
node -e 'require("http"); console.log(process.version)'"#
            }
            Kind::Scan => {
                r#"cd /opt/python3.12/lib/python3.12/site-packages || exit 1
packages=$(ls -d */ | awk -v seed="$drawn" 'BEGIN { srand(seed) } rand() < 0.25')
[ "$(printf '%s\n' "$packages" | wc -l)" -ge 8 ] || exit 3
printf '%s\n' "$packages" | xargs grep -rlF 'def main(' | wc -l"#
            }
            Kind::Walk => {
                r#"find / -xdev -type f 2> /dev/null | wc -l
find /opt /usr/lib -xdev -type f -newer /etc/hostname 2> /dev/null | wc -l"#
            }
        }
    }
}

impl FromStr for Kind {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Kind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == name)
            .ok_or_else(|| format!("no kind of command is named {name:?}"))
    }
}

/// The digest of every body: two runs whose digests differ ran other commands.
pub fn digest() -> String {
    let mut digest = Sha256::new();
    for kind in Kind::ALL {
        for part in [kind.as_str(), kind.body()] {
            digest.update((part.len() as u64).to_be_bytes());
            digest.update(part.as_bytes());
        }
    }
    hex::encode(digest.finalize())
}

/// How many of a hundred commands are of each kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mix {
    name: String,
    shares: [u32; 10],
}

/// What the tool calls of a coding agent cost a host.
const WALKS: (&str, [u32; 10]) = ("walks", [34, 17, 21, 14, 4, 2, 4, 0, 0, 4]);

/// The mixes with a name, their shares in the order of [`Kind::ALL`].
const NAMED: [(&str, [u32; 10]); 6] = [
    ("light", [40, 20, 25, 15, 0, 0, 0, 0, 0, 0]),
    ("heavy", [36, 18, 22, 14, 4, 2, 4, 0, 0, 0]),
    ("read", [30, 0, 0, 0, 0, 0, 0, 40, 30, 0]),
    ("all", [26, 12, 18, 10, 4, 2, 4, 16, 8, 0]),
    WALKS,
    ("even", [12, 12, 12, 12, 13, 13, 13, 0, 0, 13]),
];

impl Mix {
    /// The mix's name, or its shares as they were given.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The kind that `percent` draws, below 100: the first whose shares, added up, are above it.
    pub fn pick(&self, percent: u32) -> Kind {
        let mut sum = 0;
        for (kind, share) in Kind::ALL.into_iter().zip(self.shares) {
            sum += share;
            if percent < sum {
                return kind;
            }
        }
        Kind::Look
    }

    /// The kinds that the mix draws.
    pub fn kinds(&self) -> impl Iterator<Item = Kind> + '_ {
        (Kind::ALL.into_iter().zip(self.shares))
            .filter(|(_, share)| *share > 0)
            .map(|(kind, _)| kind)
    }
}

impl Default for Mix {
    fn default() -> Self {
        Mix {
            name: WALKS.0.to_owned(),
            shares: WALKS.1,
        }
    }
}

impl fmt::Display for Mix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

impl FromStr for Mix {
    type Err = String;

    /// A mix by its name, or its shares: `look=90,write=10`.
    fn from_str(text: &str) -> Result<Self, String> {
        if let Some((name, shares)) = NAMED.iter().find(|(name, _)| *name == text) {
            return Ok(Mix {
                name: (*name).to_owned(),
                shares: *shares,
            });
        }
        let mut shares = [0; 10];
        for part in text.split(',') {
            let (kind, share) = part.split_once('=').ok_or_else(|| {
                format!(
                    "{text:?} is no mix: light, heavy, read, all, walks, even, or KIND=SHARE,..."
                )
            })?;
            let kind: Kind = kind.parse()?;
            let share: u32 = share
                .parse()
                .map_err(|_| format!("the share of {part:?} is no number"))?;
            for (slot, of) in shares.iter_mut().zip(Kind::ALL) {
                if of == kind {
                    *slot = share;
                }
            }
        }
        let sum: u32 = shares.iter().sum();
        if sum != 100 {
            return Err(format!("the shares of {text:?} sum to {sum}, not to 100"));
        }
        Ok(Mix {
            name: text.to_owned(),
            shares,
        })
    }
}

/// The start of the line that a command prints last.
const MARK: &str = "@@activity";

/// `body` as the guest runs it: in a shell of its own, so that it changes nothing of the session's,
/// and timed.
pub fn timed(body: &str) -> String {
    format!(
        "mkdir -p /tmp/activity; began=${{EPOCHREALTIME/[.,]/}}; (\n{body}\n); rc=$?\n\
         printf '\\n{MARK} %d %d\\n' \"$((${{EPOCHREALTIME/[.,]/}} - began))\" \"$rc\""
    )
}

/// The command of `kind`, `drawn` its random number.
pub fn command(kind: Kind, drawn: u64) -> String {
    // A shell's numbers are signed, and awk's seeds are small.
    format!("drawn={}; {}", drawn % (1 << 31), timed(kind.body()))
}

/// The request that runs `command` in the image's shell service, in the sandbox's `session` once
/// it has one.
pub fn request(command: &str, session: Option<&str>) -> String {
    match session {
        Some(session) => json!({"command": command, "session_id": session}),
        None => json!({"command": command}),
    }
    .to_string()
}

/// What a command answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    /// The command's own time in the guest, in microseconds.
    pub guest_us: u64,
    /// The status its body exited with.
    pub exit: i64,
    /// The session it ran in.
    pub session: Option<String>,
}

/// How much longer than the call a command may say it took: the two clocks tick apart.
const CLOCK_SLACK: Duration = Duration::from_millis(5);

/// Reads the shell service's answer to a call that took `call`. One whose command still runs, or
/// was moved to the background, is a failure, as is one with no line of the command's own.
pub fn answered(body: &[u8], call: Duration) -> Result<Answered, String> {
    let document: Value = serde_json::from_slice(body)
        .map_err(|_| "the shell service answered no JSON".to_owned())?;
    if document["success"] != json!(true) {
        return Err("the shell service answered no success".to_owned());
    }
    let data = &document["data"];
    match data["status"].as_str() {
        Some("completed") => {}
        Some(status) => return Err(format!("the command is {status}, not completed")),
        None => return Err("the shell service named no status".to_owned()),
    }
    let output = data["stdout"]
        .as_str()
        .or_else(|| data["output"].as_str())
        .unwrap_or_default();
    let (guest_us, exit) = marked(output, call)?;
    Ok(Answered {
        guest_us,
        exit,
        session: data["session_id"].as_str().map(str::to_owned),
    })
}

/// The time and the exit status of the last line of a command that took `call`.
pub fn marked(output: &str, call: Duration) -> Result<(u64, i64), String> {
    let line = output
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix(MARK))
        .ok_or("the command printed no time")?;
    let mut words = line.split_whitespace();
    let (Some(took), Some(exit), None) = (
        words.next().and_then(|word| word.parse::<i64>().ok()),
        words.next().and_then(|word| word.parse::<i64>().ok()),
        words.next(),
    ) else {
        return Err("the command's time does not parse".to_owned());
    };
    match u64::try_from(took) {
        Ok(took) if Duration::from_micros(took) <= call + CLOCK_SLACK => Ok((took, exit)),
        _ => Err("the guest's clock moved".to_owned()),
    }
}

#[cfg(test)]
#[path = "mix.test.rs"]
mod tests;
