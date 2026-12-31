//! A desktop guest's screen and pointer, which its node serves from the VM's own devices: they
//! work in a guest whose agent does not.

use std::fmt;

use agentrun_desktop_protocol::PointerRequest;
use bytes::Bytes;
use http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use snafu::{ResultExt, ensure};

use super::{Answer, Call, DataPlaneTarget};
use crate::client::Client;
use crate::error::{DesktopSnafu, Result, UnexpectedAnswerSnafu};
use crate::retry::Replay;

/// How every PNG begins.
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// A picture of a desktop's screen.
#[derive(Clone, PartialEq, Eq)]
pub struct Screen {
    /// The picture as PNG, one pixel a point of the pointer.
    pub png: Bytes,
    /// Names the picture, for [`Client::screen_if_changed`].
    pub etag: Option<String>,
}

impl fmt::Debug for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Screen")
            .field("bytes", &self.png.len())
            .field("etag", &self.etag)
            .finish()
    }
}

impl Client {
    /// Reads the screen of `target`'s desktop. The sandbox runs: a paused one is not woken.
    pub async fn screen(&self, target: &mut DataPlaneTarget) -> Result<Screen> {
        let status = StatusCode::NOT_MODIFIED.as_u16();
        self.read_screen(target, None).await?.ok_or_else(|| {
            UnexpectedAnswerSnafu {
                status,
                text: "no picture was named",
            }
            .build()
        })
    }

    /// Reads the screen again, for a caller that polls it: `None` while it shows `last` still, which
    /// costs the node no picture and the network no bytes.
    pub async fn screen_if_changed(
        &self,
        target: &mut DataPlaneTarget,
        last: &Screen,
    ) -> Result<Option<Screen>> {
        self.read_screen(target, last.etag.as_deref()).await
    }

    async fn read_screen(
        &self,
        target: &mut DataPlaneTarget,
        known: Option<&str>,
    ) -> Result<Option<Screen>> {
        let path = format!("/v1/sandboxes/{}/screen", target.sandbox_id);
        let mut headers = HeaderMap::new();
        if let Some(known) = known.and_then(|known| HeaderValue::from_str(known).ok()) {
            headers.insert(IF_NONE_MATCH, known);
        }
        let call = Call {
            method: Method::GET,
            path: &path,
            headers,
            body: Bytes::new(),
            replay: Replay::Safe,
        };
        let answer = self.exchange(target, &call).await?;
        let Answer::Whole {
            status,
            headers,
            body,
        } = answer
        else {
            return switched();
        };
        if status == StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        ensure!(
            body.starts_with(PNG_SIGNATURE),
            UnexpectedAnswerSnafu {
                status: status.as_u16(),
                text: "the screen is no PNG",
            }
        );
        let etag = headers.get(ETAG).and_then(|etag| etag.to_str().ok());
        Ok(Some(Screen {
            png: body,
            etag: etag.map(str::to_string),
        }))
    }

    /// Does `request`'s actions on `target`'s desktop, in order. It is sent again only after a refusal
    /// that says so, for then nothing was done: after any other end a part of it may be, and a click
    /// done twice is another click. Look at the screen first.
    pub async fn pointer(
        &self,
        target: &mut DataPlaneTarget,
        request: &PointerRequest,
    ) -> Result<()> {
        let path = format!("/v1/sandboxes/{}/pointer", target.sandbox_id);
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let call = Call {
            method: Method::POST,
            path: &path,
            headers,
            body: request.encode().context(DesktopSnafu)?.into(),
            replay: Replay::Unsent,
        };
        match self.exchange(target, &call).await? {
            Answer::Whole { .. } => Ok(()),
            Answer::Stream(_) => switched(),
        }
    }
}

/// The answer to a request that asked for no stream and got one.
fn switched<T>() -> Result<T> {
    UnexpectedAnswerSnafu {
        status: StatusCode::SWITCHING_PROTOCOLS.as_u16(),
        text: "a stream nobody asked for",
    }
    .fail()
}
