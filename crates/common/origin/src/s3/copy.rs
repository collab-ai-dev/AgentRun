//! Copies that the store makes from one of its objects: no byte of them comes through this host.

use http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LANGUAGE, CONTENT_TYPE, ETAG,
    EXPIRES, HeaderName, HeaderValue,
};
use http::{HeaderMap, Method};

use super::{
    Answer, S3Origin, condition_header, metadata_headers, metadata_of, refuses, tag_value,
};
use crate::client::request_id;
use crate::error::{RequestSnafu, Result, StatusSnafu, refused};
use crate::origin::{Metadata, WriteCondition, WriteOutcome};
use crate::{sigv4, xml};

/// The largest object that one request copies.
pub const MAX_COPY_BYTES: u64 = 5 << 30;

/// What a store keeps of an object beside its bytes and its metadata, and a copy that names new
/// metadata loses where it does not name it too.
const KEPT: [HeaderName; 8] = [
    CONTENT_TYPE,
    CONTENT_ENCODING,
    CONTENT_LANGUAGE,
    CONTENT_DISPOSITION,
    CACHE_CONTROL,
    EXPIRES,
    HeaderName::from_static("x-amz-storage-class"),
    HeaderName::from_static("x-amz-website-redirect-location"),
];

/// An object, or a range of it, that a copy reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopySource<'a> {
    /// Its key.
    pub key: &'a str,
    /// Its tag: where the key holds another object by now, nothing is copied.
    pub tag: Option<&'a str>,
}

/// How a copy went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyOutcome<T> {
    /// It is done.
    Copied(T),
    /// The source's key holds another object than the one named, or none.
    SourceChanged,
}

/// Whether two tags are the same: some answers leave the quotes out.
fn is_same(one: &str, other: &str) -> bool {
    one.trim_matches('"') == other.trim_matches('"')
}

fn header(name: &'static str, value: &str) -> Result<(HeaderName, HeaderValue)> {
    let value = HeaderValue::from_str(value).map_err(|_| {
        RequestSnafu {
            reason: "a copy's source that is no header",
        }
        .build()
    })?;
    Ok((HeaderName::from_static(name), value))
}

impl S3Origin {
    /// Has the store set `changes` in the metadata of `key` and leave the rest of them, by a copy
    /// of the object of `tag` onto itself, where `condition` holds. For an object of at most
    /// [`MAX_COPY_BYTES`].
    pub async fn change_metadata(
        &self,
        key: &str,
        tag: Option<&str>,
        changes: &Metadata,
        condition: WriteCondition<'_>,
    ) -> Result<WriteOutcome> {
        const WHAT: &str = "a change of metadata";
        let uri = self.object_uri(key, "")?;
        let look = || Ok(self.request(Method::HEAD, uri.clone(), WHAT));
        let object = self.execute(WHAT, look).await?;
        let held = object.header(ETAG);
        match object.status.as_u16() {
            200 if tag.is_none_or(|tag| held.is_some_and(|held| is_same(tag, held))) => {}
            200 | 404 => return Ok(WriteOutcome::Refused),
            _ => return object.fail(WHAT),
        }
        let mut metadata = metadata_of(&object.headers);
        metadata.extend(changes.clone());
        let mut headers = self.source_headers(CopySource { key, tag: held })?;
        headers.push(header("x-amz-metadata-directive", "REPLACE")?);
        headers.extend(metadata_headers(&metadata)?);
        let kept = KEPT.into_iter();
        headers.extend(kept.filter_map(|name| {
            let value = object.headers.get(&name)?.clone();
            Some((name, value))
        }));
        headers.extend(condition_header(condition)?);
        let answer = self.send_copy(key, "", headers, WHAT).await?;
        match answer.status.as_u16() {
            200 => Ok(WriteOutcome::Stored {
                etag: xml::text(answer.text(), "ETag").map(|tag| tag.into_owned()),
            }),
            // Both conditions are on the one object.
            404 | 412 => Ok(WriteOutcome::Refused),
            _ if refuses(condition, &answer) => Ok(WriteOutcome::Refused),
            _ => answer.fail(WHAT),
        }
    }

    /// Has the store take part `number` of an upload of `key` from `length` bytes at `offset` of
    /// `source`; answers the part's tag. A part but the last has at least 5 MiB, and any at most
    /// [`MAX_COPY_BYTES`].
    pub async fn copy_part(
        &self,
        source: CopySource<'_>,
        (offset, length): (u64, u64),
        key: &str,
        upload: &str,
        number: u32,
    ) -> Result<CopyOutcome<String>> {
        const WHAT: &str = "a part's copy";
        let mut headers = self.source_headers(source)?;
        let last = offset + length.saturating_sub(1);
        let range = format!("bytes={offset}-{last}");
        headers.push(header("x-amz-copy-source-range", &range)?);
        let upload = sigv4::uri_encode(upload, true);
        let query = format!("partNumber={number}&uploadId={upload}");
        let answer = self.send_copy(key, &query, headers, WHAT).await?;
        match answer.status.as_u16() {
            // A store that knows no copy would take the request for a part without bytes.
            200 => match xml::text(answer.text(), "ETag") {
                Some(tag) => Ok(CopyOutcome::Copied(tag.into_owned())),
                None => refused(WHAT, "no tag of a copy"),
            },
            412 => Ok(CopyOutcome::SourceChanged),
            404 if answer.error_code().as_deref() == Some("NoSuchKey") => {
                Ok(CopyOutcome::SourceChanged)
            }
            _ => answer.fail(WHAT),
        }
    }

    fn source_headers(&self, source: CopySource<'_>) -> Result<Vec<(HeaderName, HeaderValue)>> {
        let inner = &self.inner;
        let full = format!("/{}/{}{}", inner.bucket, inner.prefix, source.key);
        let from = sigv4::uri_encode(&full, false);
        let mut headers = vec![header("x-amz-copy-source", &from)?];
        if let Some(tag) = source.tag {
            let name = HeaderName::from_static("x-amz-copy-source-if-match");
            headers.push((name, tag_value(tag)?));
        }
        Ok(headers)
    }

    /// Sends a copy. A `200` that carries `<Error>` is a copy that failed after the store began
    /// its answer.
    async fn send_copy(
        &self,
        key: &str,
        query: &str,
        headers: Vec<(HeaderName, HeaderValue)>,
        what: &'static str,
    ) -> Result<Answer> {
        let uri = self.object_uri(key, query)?;
        let headers: HeaderMap = headers.into_iter().collect();
        let answer = self
            .execute(what, || {
                let mut request = self.request(Method::PUT, uri.clone(), what);
                request.headers = headers.clone();
                Ok(request)
            })
            .await?;
        if answer.status.as_u16() == 200 && xml::elements(answer.text(), "Error").next().is_some() {
            return StatusSnafu {
                what,
                status: 500u16,
                code: answer.error_code(),
                request: request_id(&answer.headers),
            }
            .fail();
        }
        Ok(answer)
    }
}
