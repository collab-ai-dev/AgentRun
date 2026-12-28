//! The answers of a session's last calls that change a name or an attribute. A client whose
//! connection broke sends what was unanswered again on the next one: the second `REMOVE` of a
//! file would answer that there is none, and the program that removed it would fail.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::OnceCell;

use crate::nfs::NFS_PROGRAM;
use crate::rpc::parse_call;

/// The calls whose answers are kept.
const KEPT: usize = 512;

/// `SETATTR`, `CREATE`, `MKDIR`, `REMOVE`, `RMDIR` and `RENAME`.
const ONCE_ONLY: [u32; 6] = [2, 8, 9, 12, 13, 14];

type Reply = Option<Vec<u8>>;

#[derive(Debug, Default)]
struct Kept {
    replies: HashMap<(u32, u64), Arc<OnceCell<Reply>>>,
    order: VecDeque<(u32, u64)>,
}

/// The answers of one session's server.
#[derive(Debug, Default)]
pub struct Replays {
    hash: ahash::RandomState,
    kept: Mutex<Kept>,
}

impl Replays {
    /// The answer of the call `record`: what `work` answers, or answered when the same call came
    /// before. A call that comes again while the first still works waits for its answer.
    pub async fn answer(&self, record: &[u8], work: impl Future<Output = Reply>) -> Reply {
        let once = parse_call(record)
            .ok()
            .filter(|call| call.program == NFS_PROGRAM && ONCE_ONLY.contains(&call.procedure));
        let Some(call) = once else {
            return work.await;
        };
        let key = (call.xid, self.hash.hash_one(record));
        let cell = {
            let mut kept = self.kept.lock();
            if !kept.replies.contains_key(&key) {
                kept.order.push_back(key);
                if kept.order.len() > KEPT
                    && let Some(oldest) = kept.order.pop_front()
                {
                    kept.replies.remove(&oldest);
                }
            }
            Arc::clone(kept.replies.entry(key).or_default())
        };
        cell.get_or_init(|| work).await.clone()
    }
}

#[cfg(test)]
#[path = "replay.test.rs"]
mod tests;
