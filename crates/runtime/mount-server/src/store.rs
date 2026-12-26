//! The store a session serves: a prefix of a bucket of an S3-compatible endpoint, signed with
//! the session's credential, which this module holds in memory alone.
//!
//! The credential is the node's credentials file as it is: `key=value` (or `key: value`) lines
//! naming `access_key_id` and `secret_access_key` (an `aws_` prefix is taken too).
//!
//! A directory the store keeps is a marker object, its key ending in `/`; any other directory
//! is implied by the keys under it.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};

use agentrun_origin::{
    Addressing, ClientSettings, CompleteOutcome, CredentialsConfig, ListedObject, Origin,
    OriginClient, ReadBounds, S3Config,
};
use bytes::Bytes;
use snafu::ResultExt;

use crate::error::{FileSnafu, InvalidSnafu, Result, StoreSnafu};
use crate::protocol::{Secret, StoreSpec};

/// The region a store that names none signs for.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The largest file sent in one put; a larger one is a multipart upload.
pub const MAX_SINGLE_PUT: u64 = 64 << 20;

/// The part size of a multipart upload.
pub const PART_BYTES: u64 = 16 << 20;

/// The largest file the store takes: an upload has at most 10,000 parts.
pub const MAX_FILE_BYTES: u64 = PART_BYTES * 10_000;

/// The most bytes one ranged read asks for.
pub const READ_CHUNK: u64 = 16 << 20;

/// One request's bound.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// The access key and secret of a credential.
#[derive(Clone, PartialEq, Eq)]
pub struct AccessKey {
    pub access_key_id: String,
    pub secret_access_key: String,
}

impl std::fmt::Debug for AccessKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccessKey(..)")
    }
}

/// Reads a credential's access key: `key=value` or `key: value` lines; `#` starts a comment.
pub fn parse_credential(credential: &Secret) -> Result<AccessKey> {
    let mut access_key_id = None;
    let mut secret_access_key = None;
    for line in credential.expose().lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(['=', ':']) else {
            // The value is never echoed.
            return InvalidSnafu {
                what: "the credential",
                reason: "a line that is not `key=value`",
            }
            .fail();
        };
        let key = key.trim().to_ascii_lowercase();
        let key = key.strip_prefix("aws_").unwrap_or(&key);
        let value = value.trim().to_owned();
        match key {
            "access_key_id" => access_key_id = Some(value),
            "secret_access_key" => secret_access_key = Some(value),
            _ => {}
        }
    }
    match (access_key_id, secret_access_key) {
        (Some(access_key_id), Some(secret_access_key))
            if !access_key_id.is_empty() && !secret_access_key.is_empty() =>
        {
            Ok(AccessKey {
                access_key_id,
                secret_access_key,
            })
        }
        _ => InvalidSnafu {
            what: "the credential",
            reason: "it names no access_key_id and secret_access_key",
        }
        .fail(),
    }
}

/// One stored object of the prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredObject {
    /// The key, relative to the prefix.
    pub key: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// A session's store.
#[derive(Clone, Debug)]
pub struct Store {
    origin: Origin,
}

impl Store {
    /// The store `spec` names, signed with `credential`. Builds no connection.
    pub fn open(spec: &StoreSpec, credential: Option<&Secret>) -> Result<Store> {
        let Some(credential) = credential else {
            return InvalidSnafu {
                what: "a live mount of an S3 store",
                reason: "it names no credential",
            }
            .fail();
        };
        let key = parse_credential(credential)?;
        if !(spec.prefix.is_empty() || spec.prefix.ends_with('/')) || spec.prefix.starts_with('/') {
            return InvalidSnafu {
                what: "a store's prefix",
                reason: "empty, or ending in / and not starting with one",
            }
            .fail();
        }
        let addressing = match spec.product.as_deref() {
            Some("aws") => Addressing::VirtualHost,
            _ => Addressing::Path,
        };
        let config = S3Config {
            id: "live-mount".to_owned(),
            endpoint: spec.endpoint.clone(),
            region: spec
                .region
                .clone()
                .unwrap_or_else(|| DEFAULT_REGION.to_owned()),
            bucket: spec.bucket.clone(),
            prefix: spec.prefix.clone(),
            addressing,
            credentials: CredentialsConfig::Static {
                access_key_id: key.access_key_id,
                secret_access_key: key.secret_access_key,
            },
            conditional_create: None,
            part_bytes: PART_BYTES,
            max_concurrent_parts: 0,
            request_timeout_secs: REQUEST_TIMEOUT.as_secs(),
        };
        let client = OriginClient::new(ClientSettings {
            max_redirects: 0,
            ..ClientSettings::default()
        })
        .context(StoreSnafu {
            what: "a client of the store",
        })?;
        let origin = Origin::open(
            &agentrun_origin::OriginConfig::S3(Box::new(config)),
            &client,
        )
        .context(StoreSnafu {
            what: "the store's settings",
        })?;
        Ok(Store { origin })
    }

    /// Every object of the prefix, in key order.
    pub async fn list(&self) -> Result<Vec<StoredObject>> {
        let mut objects = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let page = self
                .origin
                .list("", token.as_deref())
                .await
                .context(StoreSnafu { what: "a listing" })?;
            objects.extend(page.objects.into_iter().map(
                |ListedObject {
                     key,
                     size,
                     last_modified,
                     ..
                 }| StoredObject {
                    key,
                    size,
                    modified: last_modified,
                },
            ));
            match page.next {
                Some(next) => token = Some(next),
                None => return Ok(objects),
            }
        }
    }

    /// Reads `key`, of `size` bytes, into `file`.
    pub async fn get_into(&self, key: &str, size: u64, file: &Path) -> Result<()> {
        let mut out = std::fs::File::create(file).context(FileSnafu {
            what: "make",
            path: file,
        })?;
        if size == 0 {
            return Ok(());
        }
        let mut written = 0u64;
        while written < size {
            let length = READ_CHUNK.min(size - written);
            let mut stream = self
                .origin
                .read_range(
                    key,
                    written,
                    length,
                    ReadBounds {
                        timeout: REQUEST_TIMEOUT,
                        deadline: None,
                    },
                )
                .await
                .context(StoreSnafu {
                    what: format!("a read of {key}"),
                })?;
            let mut got = 0u64;
            while let Some(frame) = stream.next_frame().await.context(StoreSnafu {
                what: format!("a read of {key}"),
            })? {
                out.write_all(&frame).context(FileSnafu {
                    what: "write",
                    path: file,
                })?;
                got += frame.len() as u64;
            }
            if got == 0 {
                break;
            }
            written += got;
        }
        if written != size {
            return InvalidSnafu {
                what: "a read of the store",
                reason: format!("{key} answered {written} bytes of {size}"),
            }
            .fail();
        }
        Ok(())
    }

    /// Stores the bytes of `file` under `key`.
    pub async fn put_file(&self, key: &str, file: &Path) -> Result<u64> {
        let size = std::fs::metadata(file)
            .context(FileSnafu {
                what: "observe",
                path: file,
            })?
            .len();
        if size <= MAX_SINGLE_PUT {
            let bytes = std::fs::read(file).context(FileSnafu {
                what: "read",
                path: file,
            })?;
            self.put(key, Bytes::from(bytes)).await?;
            return Ok(size);
        }
        let what = || format!("an upload of {key}");
        let upload = self
            .origin
            .create_upload(key)
            .await
            .context(StoreSnafu { what: what() })?;
        let handle = std::fs::File::open(file).context(FileSnafu {
            what: "open",
            path: file,
        })?;
        let mut parts = Vec::new();
        let mut offset = 0u64;
        let mut number = 1u32;
        while offset < size {
            let length = PART_BYTES.min(size - offset);
            let mut buf = vec![0u8; usize::try_from(length).unwrap_or(0)];
            std::os::unix::fs::FileExt::read_exact_at(&handle, &mut buf, offset).context(
                FileSnafu {
                    what: "read",
                    path: file,
                },
            )?;
            let tag = match self
                .origin
                .upload_part(key, &upload, number, Bytes::from(buf))
                .await
            {
                Ok(tag) => tag,
                Err(error) => {
                    let _ = self.origin.abort_upload(key, &upload).await;
                    return Err(error).context(StoreSnafu { what: what() });
                }
            };
            parts.push((number, tag));
            offset += length;
            number += 1;
        }
        match self
            .origin
            .complete_upload(key, &upload, &parts)
            .await
            .context(StoreSnafu { what: what() })?
        {
            CompleteOutcome::Stored | CompleteOutcome::AlreadyPresent => Ok(size),
            CompleteOutcome::Vanished => InvalidSnafu {
                what: "an upload",
                reason: format!("the store forgot the upload of {key}"),
            }
            .fail(),
        }
    }

    /// Stores `body` under `key`.
    pub async fn put(&self, key: &str, body: Bytes) -> Result<()> {
        self.origin
            .put(key, body)
            .await
            .context(StoreSnafu {
                what: format!("a put of {key}"),
            })
            .map(drop)
    }

    /// Deletes `key`; an absent key is deleted already.
    pub async fn delete(&self, key: &str) -> Result<()> {
        self.origin
            .delete(key, None)
            .await
            .context(StoreSnafu {
                what: format!("a delete of {key}"),
            })
            .map(drop)
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
