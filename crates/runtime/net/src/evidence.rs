//! A live update's kernel evidence: two elements of the node's claim table, keyed by the
//! generation mark, beside the set of open admissions they are committed with. An element's
//! comment is what it proves, so a commit whose answer was lost is read back and not guessed.

use agentrun_network_policy::PolicyDigest;

use crate::digest::digest_hex;
use crate::marks::{AdmissionMark, GenerationMark, MarkRange};
use crate::nft::model::{
    Command, DataType, DumpedElement, Item, SetDecl, TableRef, Transaction, Value,
};

/// The set of the open admissions' marks.
const OPEN: &str = "open";
/// The set whose elements name the run and the operation.
const FENCES: &str = "binding_fences";
/// The set whose elements name the binding and its phase.
const STATES: &str = "binding_states";

/// The retired generations whose elements one transaction removes.
pub const PURGE_BATCH: usize = 16;

/// The phase a live update's evidence records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidencePhase {
    /// `s`: staged; no permission changed.
    Staged,
    /// `a`: committed.
    Committed,
    /// `c`: closed.
    Closed,
}

impl EvidencePhase {
    const fn letter(self) -> char {
        match self {
            EvidencePhase::Staged => 's',
            EvidencePhase::Committed => 'a',
            EvidencePhase::Closed => 'c',
        }
    }

    fn of(letter: &str) -> Option<Self> {
        match letter {
            "s" => Some(EvidencePhase::Staged),
            "a" => Some(EvidencePhase::Committed),
            "c" => Some(EvidencePhase::Closed),
            _ => None,
        }
    }
}

/// A live update's kernel evidence: two elements keyed by the generation mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The run fence, 32 bytes.
    pub fence: [u8; 32],
    /// The operation, 16 bytes.
    pub operation: [u8; 16],
    /// The binding revision.
    pub revision: u64,
    /// The admission mark.
    pub mark: AdmissionMark,
    /// The phase.
    pub phase: EvidencePhase,
    /// The effective digest.
    pub digest: PolicyDigest,
}

impl Evidence {
    /// The fence element's comment: `2:<fence hex>:<operation hex>`.
    pub fn fence_comment(&self) -> String {
        format!(
            "2:{}:{}",
            hex::encode(self.fence),
            hex::encode(self.operation)
        )
    }

    /// The state element's comment: `2:<revision %016x>:<mark %08x>:<phase>:<digest hex>`.
    pub fn state_comment(&self) -> String {
        format!(
            "2:{:016x}:{:08x}:{}:{}",
            self.revision,
            self.mark.get(),
            self.phase.letter(),
            digest_hex(&self.digest)
        )
    }

    /// Reads the evidence back from the two comments; `None` where either does not parse.
    pub fn parse(fence: &str, state: &str, range: MarkRange) -> Option<Evidence> {
        let mut parts = fence.split(':');
        let (Some("2"), Some(fence_hex), Some(operation_hex), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        let mut fence = [0u8; 32];
        hex::decode_to_slice(fence_hex, &mut fence).ok()?;
        let mut operation = [0u8; 16];
        hex::decode_to_slice(operation_hex, &mut operation).ok()?;
        let fields: Vec<&str> = state.split(':').collect();
        let ["2", revision, mark, phase, digest] = fields[..] else {
            return None;
        };
        if revision.len() != 16 || mark.len() != 8 {
            return None;
        }
        let mark = AdmissionMark::new(range, u32::from_str_radix(mark, 16).ok()?).ok()?;
        Some(Evidence {
            fence,
            operation,
            revision: u64::from_str_radix(revision, 16).ok()?,
            mark,
            phase: EvidencePhase::of(phase)?,
            digest: PolicyDigest::parse(&format!("sha256:{digest}")).ok()?,
        })
    }
}

/// The two sets, added where the claim table has none.
pub(crate) fn evidence_sets(claim: &TableRef) -> [Command; 2] {
    [FENCES, STATES].map(|set| Command::AddSet {
        table: claim.clone(),
        set: SetDecl::set(set, &[DataType::Mark], "type mark;"),
    })
}

fn open_items(marks: &[AdmissionMark]) -> Vec<Item> {
    marks
        .iter()
        .map(|mark| Item::key(Value::mark(mark.get())))
        .collect()
}

fn destroy_open(claim: &TableRef, marks: &[AdmissionMark]) -> Command {
    Command::DestroyElements {
        table: claim.clone(),
        set: OPEN.into(),
        items: open_items(marks),
    }
}

/// Writes `evidence` for `generation`, each element destroyed and added, never by a flush of the
/// set.
pub fn write_evidence(
    claim: &TableRef,
    generation: GenerationMark,
    evidence: &Evidence,
) -> Transaction {
    let mut tx = Transaction::new();
    for (set, comment) in [
        (FENCES, evidence.fence_comment()),
        (STATES, evidence.state_comment()),
    ] {
        let key = Value::mark(generation.get());
        tx.push(Command::DestroyElements {
            table: claim.clone(),
            set: set.into(),
            items: vec![Item::key(key.clone())],
        });
        tx.push(Command::AddElements {
            table: claim.clone(),
            set: set.into(),
            items: vec![Item::Key {
                key,
                data: None,
                comment: Some(comment),
            }],
        });
    }
    tx
}

/// The commit of a live update on the host, one transaction: the old mark leaves the set of open
/// admissions, the mark of `evidence` enters it, and the evidence says so.
pub fn commit_update(
    claim: &TableRef,
    generation: GenerationMark,
    previous: AdmissionMark,
    evidence: &Evidence,
) -> Transaction {
    let mut tx = Transaction::new();
    tx.push(destroy_open(claim, &[previous]));
    tx.push(Command::AddElements {
        table: claim.clone(),
        set: OPEN.into(),
        items: open_items(&[evidence.mark]),
    });
    tx.append(write_evidence(claim, generation, evidence));
    tx
}

/// The end of a live update that closes `marks`, one transaction with its `evidence`: both marks
/// of one that closes, whichever was open, or the next one alone where it was never committed and
/// the evidence states the binding that stands.
pub fn close_update(
    claim: &TableRef,
    generation: GenerationMark,
    marks: &[AdmissionMark],
    evidence: &Evidence,
) -> Transaction {
    let mut tx = Transaction::new();
    tx.push(destroy_open(claim, marks));
    tx.append(write_evidence(claim, generation, evidence));
    tx
}

/// Forgets the evidence of `generations`, before their marks are given out again.
pub fn forget_evidence(claim: &TableRef, generations: &[GenerationMark]) -> Transaction {
    let mut tx = Transaction::new();
    for set in [FENCES, STATES] {
        let marks = generations.iter();
        tx.push(Command::DestroyElements {
            table: claim.clone(),
            set: set.into(),
            items: marks
                .map(|mark| Item::key(Value::mark(mark.get())))
                .collect(),
        });
    }
    tx
}

/// The evidence of `generation`, whose elements of the `binding_fences` and `binding_states`
/// sets `element` looks up by set and key; `None` where either is absent or does not parse.
pub fn read_evidence<E>(
    generation: GenerationMark,
    range: MarkRange,
    mut element: impl FnMut(&'static str, &[u8]) -> std::result::Result<Option<DumpedElement>, E>,
) -> std::result::Result<Option<Evidence>, E> {
    let key = Value::mark(generation.get()).bytes;
    let mut comment = |set| Ok(element(set, &key)?.and_then(|element| element.comment));
    let (Some(fence), Some(state)) = (comment(FENCES)?, comment(STATES)?) else {
        return Ok(None);
    };
    Ok(Evidence::parse(&fence, &state, range))
}

#[cfg(test)]
#[path = "evidence.test.rs"]
mod tests;
