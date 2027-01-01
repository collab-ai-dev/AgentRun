//! The multipart uploads that a `Store` began and did not end, by the key of their copy.
//!
//! A store that stopped on its way is sent again under the same key, and goes on with the parts
//! that arrived: the caller keeps no upload ID, since this process knows it from the moment the
//! upload is open. A store goes on when its caller has left, so a second one of the same key
//! waits for the first and then finds the object there. The caller that will not send a key
//! again says so; what nobody spoke of for a day is ended without a word. A process that stops
//! forgets all of it, and leaves the parts to the origin's own rule for uploads that were never
//! completed.

use std::sync::Arc;
use std::time::Duration;

use agentrun_origin::{
    OpenUpload, Origin, PartPermits, PhysicalCopy, Upload, UploadBody, UploadReport, part_size,
};
use ahash::AHashMap;
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::error::{OriginSnafu, RemoteError, Result};

/// How long an upload that no store asked for again stays open.
pub const KEPT: Duration = Duration::from_secs(24 * 3_600);

#[derive(Debug)]
struct Open {
    /// The upload at the origin, once there is one. The store that sends holds this.
    upload: tokio::sync::Mutex<Option<OpenUpload>>,
    /// Ends the store that sends.
    given_up: CancellationToken,
    used_at: Mutex<Instant>,
}

/// The open uploads of this process.
#[derive(Debug, Default)]
pub struct OpenUploads {
    open: Mutex<AHashMap<String, Arc<Open>>>,
}

impl OpenUploads {
    /// Stores `body`, of `size` bytes, as `copy`: from where the last store of its key stopped.
    pub async fn send<B: UploadBody, P: PartPermits>(
        &self,
        origin: &Origin,
        copy: PhysicalCopy,
        size: u64,
        body: Arc<B>,
        permits: Arc<P>,
    ) -> Result<UploadReport> {
        let upload = |resume| Upload {
            origin,
            copy,
            size,
            resume,
            minted: false,
        };
        let part_bytes = part_size(origin.upload_settings().part_bytes, size);
        if size <= part_bytes {
            // One put: there is nothing to go on with.
            return upload(None).send(body, permits).await.context(OriginSnafu);
        }
        let key = copy.key();
        let open = self.entry(&key);
        let given_up = || {
            let reason = format!("the upload of {key} was given up");
            Err(RemoteError::refused(reason, true))
        };
        let mut id = tokio::select! {
            biased;
            () = open.given_up.cancelled() => return given_up(),
            id = open.upload.lock() => id,
        };
        if id.is_none() {
            // Known before the first part goes out: whatever ends this store, the next one finds
            // the parts. Nothing cuts this call short, or an upload would be open that nobody
            // knows of.
            let upload = origin.create_upload(&key).await.context(OriginSnafu)?;
            *id = Some(OpenUpload::new(part_bytes, upload));
        }
        let resumed = upload(id.clone());
        let sent = tokio::select! {
            biased;
            () = open.given_up.cancelled() => return given_up(),
            sent = resumed.send(body, permits) => sent,
        };
        // Another one than was asked for, where that had vanished meanwhile.
        if let Err(error) = &sent
            && let Some(open) = error.resumable_upload()
        {
            *id = Some(open.clone());
        }
        *open.used_at.lock() = Instant::now();
        drop(id);
        if sent.is_ok() {
            self.forget(&key, &open);
        }
        sent.context(OriginSnafu)
    }

    /// Gives up the uploads of `keys`: a store of one that runs ends, and its parts go. Answers
    /// the keys whose upload could not be ended.
    pub async fn give_up(&self, origin: &Origin, keys: &[String]) -> Vec<String> {
        let mut left = Vec::new();
        for key in keys {
            let Some(open) = self.open.lock().remove(key) else {
                continue;
            };
            open.given_up.cancel();
            let upload = open.upload.lock().await.take();
            if let Some(upload) = upload
                && let Err(error) = origin.abort_upload(key, &upload.id).await
            {
                tracing::warn!(key, %upload, %error, "an upload that was given up stays open");
                left.push(key.clone());
            }
        }
        left
    }

    /// Ends the uploads that no store asked for within [`KEPT`].
    pub async fn sweep(&self, origin: &Origin) {
        let now = Instant::now();
        let old: Vec<String> = self
            .open
            .lock()
            .iter()
            .filter(|(_, open)| now.duration_since(*open.used_at.lock()) >= KEPT)
            // One that a store is sending is in use, however long it takes.
            .filter(|(_, open)| open.upload.try_lock().is_ok())
            .map(|(key, _)| key.clone())
            .collect();
        self.give_up(origin, &old).await;
    }

    /// How many are open.
    pub fn len(&self) -> usize {
        self.open.lock().len()
    }

    /// Whether none is open.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn entry(&self, key: &str) -> Arc<Open> {
        let mut open = self.open.lock();
        let entry = open.entry(key.to_owned()).or_insert_with(|| {
            Arc::new(Open {
                upload: tokio::sync::Mutex::new(None),
                given_up: CancellationToken::new(),
                used_at: Mutex::new(Instant::now()),
            })
        });
        *entry.used_at.lock() = Instant::now();
        Arc::clone(entry)
    }

    fn forget(&self, key: &str, ended: &Arc<Open>) {
        let mut open = self.open.lock();
        if open.get(key).is_some_and(|entry| Arc::ptr_eq(entry, ended)) {
            open.remove(key);
        }
    }
}

#[cfg(test)]
#[path = "open_uploads.test.rs"]
mod tests;
