//! The compiler of `linux.seccomp` to the sentry's tenant filter: a classic BPF program over
//! `seccomp_data` (the call number at 0, the architecture at 4, argument `i` at `16 + 8i`).
//!
//! The program checks the architecture and kills a number from `0x40000000` up, then finds the
//! number in a search tree (a node of more than 4 entries splits in half with `jge` and `ja`; a
//! leaf is `jeq` and a return or a jump each, then the default), then holds a block of rules for
//! each call whose rules have conditions.

use std::collections::BTreeMap;

use agentrun_sentry_control::SeccompFilter;
use serde::Deserialize;

use crate::error::{Error, refused};
use crate::syscalls;

/// `AUDIT_ARCH_X86_64`.
pub const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;
/// The first number of the x32 calls.
pub const X32_BIT: u32 = 0x4000_0000;
/// The most instructions a filter has.
pub const MAX_INSTRUCTIONS: usize = 4096;

/// `SECCOMP_RET_ALLOW`.
pub const RET_ALLOW: u32 = 0x7fff_0000;
/// `SECCOMP_RET_ERRNO`.
pub const RET_ERRNO: u32 = 0x0005_0000;
/// `SECCOMP_RET_KILL_THREAD`.
pub const RET_KILL_THREAD: u32 = 0;
/// `SECCOMP_RET_KILL_PROCESS`.
pub const RET_KILL_PROCESS: u32 = 0x8000_0000;
/// `SECCOMP_RET_TRAP`.
pub const RET_TRAP: u32 = 0x0003_0000;
/// `SECCOMP_RET_TRACE`.
pub const RET_TRACE: u32 = 0x7ff0_0000;
/// `SECCOMP_RET_LOG`.
pub const RET_LOG: u32 = 0x7ffc_0000;

/// `BPF_LD | BPF_W | BPF_ABS`.
pub const LD_ABS: u16 = 0x20;
/// `BPF_JMP | BPF_JA`.
pub const JA: u16 = 0x05;
/// `BPF_JMP | BPF_JEQ | BPF_K`.
pub const JEQ: u16 = 0x15;
/// `BPF_JMP | BPF_JGT | BPF_K`.
pub const JGT: u16 = 0x25;
/// `BPF_JMP | BPF_JGE | BPF_K`.
pub const JGE: u16 = 0x35;
/// `BPF_ALU | BPF_AND | BPF_K`.
pub const AND: u16 = 0x54;
/// `BPF_RET | BPF_K`.
pub const RET: u16 = 0x06;

/// The most entries of a leaf of the search tree.
const LEAF: usize = 4;

/// `linux.seccomp` as a spec gives it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seccomp {
    pub default_action: String,
    pub default_errno_ret: Option<u32>,
    pub architectures: Option<Vec<String>>,
    pub flags: Option<Vec<String>>,
    pub listener_path: Option<String>,
    pub listener_metadata: Option<String>,
    pub syscalls: Option<Vec<SyscallRule>>,
}

/// One rule of a profile: its calls, its action and its conditions.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyscallRule {
    pub names: Option<Vec<String>>,
    pub action: String,
    pub errno_ret: Option<u32>,
    pub args: Option<Vec<SyscallArg>>,
}

/// One condition over an argument.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyscallArg {
    pub index: u32,
    pub value: u64,
    #[serde(default)]
    pub value_two: u64,
    pub op: String,
}

/// One instruction: `u16` code, `u8` true and false offsets, `u32` constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instruction {
    pub code: u16,
    pub jt: u8,
    pub jf: u8,
    pub k: u32,
}

impl Instruction {
    /// The 8 bytes of the instruction.
    pub fn bytes(self) -> [u8; 8] {
        let mut out = [0u8; 8];
        out[..2].copy_from_slice(&self.code.to_le_bytes());
        out[2] = self.jt;
        out[3] = self.jf;
        out[4..].copy_from_slice(&self.k.to_le_bytes());
        out
    }

    /// Reads an instruction from its 8 bytes.
    pub fn from_bytes(bytes: [u8; 8]) -> Instruction {
        Instruction {
            code: u16::from_le_bytes([bytes[0], bytes[1]]),
            jt: bytes[2],
            jf: bytes[3],
            k: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
        }
    }
}

/// The action of a name and its errno value.
fn action(name: &str, errno: Option<u32>, what: &str) -> Result<u32, Error> {
    Ok(match name {
        "SCMP_ACT_ALLOW" => RET_ALLOW,
        "SCMP_ACT_ERRNO" => RET_ERRNO | (errno.unwrap_or(1) & 0xffff),
        "SCMP_ACT_KILL" | "SCMP_ACT_KILL_THREAD" => RET_KILL_THREAD,
        "SCMP_ACT_KILL_PROCESS" => RET_KILL_PROCESS,
        "SCMP_ACT_TRAP" => RET_TRAP,
        "SCMP_ACT_TRACE" => RET_TRACE | (errno.unwrap_or(0) & 0xffff),
        "SCMP_ACT_LOG" => RET_LOG,
        "SCMP_ACT_NOTIFY" => {
            return Err(refused(format!(
                "{what}: SCMP_ACT_NOTIFY is not supported by the sentry: no process answers for a filter"
            )));
        }
        other => {
            return Err(refused(format!("{what}: unknown action \"{other}\"")));
        }
    })
}

/// A comparison of a condition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    MaskedEq,
}

/// A checked condition.
#[derive(Clone, Copy, Debug)]
struct Condition {
    index: u32,
    op: Op,
    value: u64,
    value_two: u64,
}

/// A checked rule of one call.
#[derive(Clone, Debug)]
struct Rule {
    action: u32,
    conditions: Vec<Condition>,
}

/// Compiles a profile; refuses what the sentry cannot honor by name.
pub fn compile(profile: &Seccomp) -> Result<SeccompFilter, Error> {
    if profile
        .listener_path
        .as_deref()
        .is_some_and(|p| !p.is_empty())
    {
        return Err(refused(
            "linux.seccomp.listenerPath is not supported by the sentry: no process answers for a filter",
        ));
    }
    if profile
        .listener_metadata
        .as_deref()
        .is_some_and(|p| !p.is_empty())
    {
        return Err(refused(
            "linux.seccomp.listenerMetadata is not supported by the sentry",
        ));
    }
    if let Some(arches) = &profile.architectures
        && !arches.is_empty()
        && !arches.iter().any(|a| a == "SCMP_ARCH_X86_64")
    {
        return Err(refused(
            "linux.seccomp.architectures: the sentry runs x86_64 calls alone and the list lacks SCMP_ARCH_X86_64",
        ));
    }
    let mut log = false;
    for flag in profile.flags.iter().flatten() {
        match flag.as_str() {
            "SECCOMP_FILTER_FLAG_LOG" => log = true,
            "SECCOMP_FILTER_FLAG_TSYNC"
            | "SECCOMP_FILTER_FLAG_SPEC_ALLOW"
            | "SECCOMP_FILTER_FLAG_WAIT_KILLABLE_RECV" => {}
            other => {
                return Err(refused(format!(
                    "linux.seccomp.flags: {other} is not supported by the sentry"
                )));
            }
        }
    }
    let default = action(
        &profile.default_action,
        profile.default_errno_ret,
        "linux.seccomp.defaultAction",
    )?;

    // The rules of each call, in profile order, up to the first unconditional rule.
    let mut calls: BTreeMap<u32, Vec<Rule>> = BTreeMap::new();
    for (at, entry) in profile.syscalls.iter().flatten().enumerate() {
        let what = format!("linux.seccomp.syscalls[{at}]");
        let act = action(&entry.action, entry.errno_ret, &what)?;
        let mut conditions = Vec::new();
        for arg in entry.args.iter().flatten() {
            if arg.index > 5 {
                return Err(refused(format!(
                    "{what}: argument index {} is above 5",
                    arg.index
                )));
            }
            let op = match arg.op.as_str() {
                "SCMP_CMP_EQ" => Op::Eq,
                "SCMP_CMP_NE" => Op::Ne,
                "SCMP_CMP_LT" => Op::Lt,
                "SCMP_CMP_LE" => Op::Le,
                "SCMP_CMP_GT" => Op::Gt,
                "SCMP_CMP_GE" => Op::Ge,
                "SCMP_CMP_MASKED_EQ" => Op::MaskedEq,
                other => {
                    return Err(refused(format!("{what}: unknown operator \"{other}\"")));
                }
            };
            conditions.push(Condition {
                index: arg.index,
                op,
                value: arg.value,
                value_two: arg.value_two,
            });
        }
        for name in entry.names.iter().flatten() {
            let Some(nr) = syscalls::number(name) else {
                continue;
            };
            let rules = calls.entry(nr).or_default();
            if rules.last().is_some_and(|r| r.conditions.is_empty()) {
                continue;
            }
            rules.push(Rule {
                action: act,
                conditions: conditions.clone(),
            });
        }
    }

    let mut program = Program::default();
    program.stmt(LD_ABS, 4);
    program.raw(JEQ, 1, 0, AUDIT_ARCH_X86_64);
    program.stmt(RET, RET_KILL_PROCESS);
    program.stmt(LD_ABS, 0);
    program.raw(JGE, 0, 1, X32_BIT);
    program.stmt(RET, RET_KILL_PROCESS);

    let mut entries: Vec<(u32, Target)> = Vec::new();
    let mut blocks: Vec<(Label, Vec<Rule>)> = Vec::new();
    for (nr, rules) in calls {
        match rules.as_slice() {
            [only] if only.conditions.is_empty() && only.action == default => {}
            [only] if only.conditions.is_empty() => entries.push((nr, Target::Return(only.action))),
            _ => {
                let label = program.label();
                entries.push((nr, Target::Block(label)));
                blocks.push((label, rules));
            }
        }
    }
    program.tree(&entries, default);
    for (label, rules) in &blocks {
        program.place(*label);
        program.block(rules, default);
    }
    let instructions = program.resolve()?;
    if instructions.len() > MAX_INSTRUCTIONS {
        return Err(refused(format!(
            "linux.seccomp: the filter needs {} instructions, above {MAX_INSTRUCTIONS}",
            instructions.len()
        )));
    }
    let mut bytes = Vec::with_capacity(instructions.len() * 8);
    for i in instructions {
        bytes.extend_from_slice(&i.bytes());
    }
    Ok(SeccompFilter {
        program: bytes,
        log,
    })
}

/// Where a tree entry goes.
#[derive(Clone, Copy, Debug)]
enum Target {
    Return(u32),
    Block(Label),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Label(usize);

/// An instruction before its jumps are resolved.
#[derive(Clone, Copy, Debug)]
enum Pending {
    Done(Instruction),
    /// A conditional jump whose true and false targets are labels (`None`: the next instruction).
    Jump {
        code: u16,
        k: u32,
        jt: Option<Label>,
        jf: Option<Label>,
    },
    Always(Label),
}

#[derive(Debug, Default)]
struct Program {
    code: Vec<Pending>,
    labels: Vec<Option<usize>>,
}

impl Program {
    fn raw(&mut self, code: u16, jt: u8, jf: u8, k: u32) {
        self.code
            .push(Pending::Done(Instruction { code, jt, jf, k }));
    }

    fn stmt(&mut self, code: u16, k: u32) {
        self.raw(code, 0, 0, k);
    }

    fn label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() - 1)
    }

    fn place(&mut self, label: Label) {
        self.labels[label.0] = Some(self.code.len());
    }

    fn jump(&mut self, code: u16, k: u32, jt: Option<Label>, jf: Option<Label>) {
        self.code.push(Pending::Jump { code, k, jt, jf });
    }

    fn tree(&mut self, entries: &[(u32, Target)], default: u32) {
        if entries.len() <= LEAF {
            for (nr, target) in entries {
                self.raw(JEQ, 0, 1, *nr);
                match target {
                    Target::Return(action) => self.stmt(RET, *action),
                    Target::Block(label) => self.code.push(Pending::Always(*label)),
                }
            }
            self.stmt(RET, default);
            return;
        }
        let (left, right) = entries.split_at(entries.len() / 2);
        let right_label = self.label();
        self.raw(JGE, 0, 1, right[0].0);
        self.code.push(Pending::Always(right_label));
        self.tree(left, default);
        self.place(right_label);
        self.tree(right, default);
    }

    fn block(&mut self, rules: &[Rule], default: u32) {
        for rule in rules {
            if rule.conditions.is_empty() {
                self.stmt(RET, rule.action);
                return;
            }
            let fail = self.label();
            for c in &rule.conditions {
                self.condition(*c, fail);
            }
            self.stmt(RET, rule.action);
            self.place(fail);
        }
        self.stmt(RET, default);
    }

    /// One condition over all 64 bits of an argument; a failure jumps to `fail`, a pass goes on.
    fn condition(&mut self, c: Condition, fail: Label) {
        let low = 16 + 8 * c.index;
        let high = low + 4;
        let (v_hi, v_lo) = split(c.value);
        let pass = self.label();
        let f = Some(fail);
        let p = Some(pass);
        match c.op {
            Op::Eq => {
                self.stmt(LD_ABS, high);
                self.jump(JEQ, v_hi, None, f);
                self.stmt(LD_ABS, low);
                self.jump(JEQ, v_lo, None, f);
            }
            Op::Ne => {
                self.stmt(LD_ABS, high);
                self.jump(JEQ, v_hi, None, p);
                self.stmt(LD_ABS, low);
                self.jump(JEQ, v_lo, f, None);
            }
            Op::Gt | Op::Ge => {
                let low_op = if c.op == Op::Gt { JGT } else { JGE };
                self.stmt(LD_ABS, high);
                self.jump(JGT, v_hi, p, None);
                self.jump(JEQ, v_hi, None, f);
                self.stmt(LD_ABS, low);
                self.jump(low_op, v_lo, None, f);
            }
            Op::Lt | Op::Le => {
                // Lt fails where the low word is >= the value, Le where it is > the value.
                let low_op = if c.op == Op::Lt { JGE } else { JGT };
                self.stmt(LD_ABS, high);
                self.jump(JGT, v_hi, f, None);
                self.jump(JEQ, v_hi, None, p);
                self.stmt(LD_ABS, low);
                self.jump(low_op, v_lo, f, None);
            }
            Op::MaskedEq => {
                let (m_hi, m_lo) = (v_hi, v_lo);
                let (e_hi, e_lo) = split(c.value_two);
                self.stmt(LD_ABS, high);
                self.stmt(AND, m_hi);
                self.jump(JEQ, e_hi, None, f);
                self.stmt(LD_ABS, low);
                self.stmt(AND, m_lo);
                self.jump(JEQ, e_lo, None, f);
            }
        }
        self.place(pass);
    }

    fn resolve(self) -> Result<Vec<Instruction>, Error> {
        let at = |label: Label| -> Result<usize, Error> {
            self.labels[label.0].ok_or_else(|| refused("linux.seccomp: a jump has no target"))
        };
        let mut out = Vec::with_capacity(self.code.len());
        for (pc, pending) in self.code.iter().enumerate() {
            let next = pc + 1;
            out.push(match *pending {
                Pending::Done(i) => i,
                Pending::Always(label) => Instruction {
                    code: JA,
                    jt: 0,
                    jf: 0,
                    k: at(label)?
                        .checked_sub(next)
                        .and_then(|d| u32::try_from(d).ok())
                        .ok_or_else(too_far)?,
                },
                Pending::Jump { code, k, jt, jf } => {
                    let offset = |label: Option<Label>| -> Result<u8, Error> {
                        match label {
                            None => Ok(0),
                            Some(l) => at(l)?
                                .checked_sub(next)
                                .and_then(|d| u8::try_from(d).ok())
                                .ok_or_else(too_far),
                        }
                    };
                    Instruction {
                        code,
                        jt: offset(jt)?,
                        jf: offset(jf)?,
                        k,
                    }
                }
            });
        }
        Ok(out)
    }
}

fn too_far() -> Error {
    refused("linux.seccomp: a rule has too many conditions for a filter's jump")
}

/// The high and low words of a 64-bit value.
fn split(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}

#[cfg(test)]
#[path = "seccomp.test.rs"]
mod tests;
