//! A desktop guest's screen, its pointer, and the elements and keys of its applications, which its
//! node serves. A macOS guest's screen and pointer are the VM's own devices: they work in a guest
//! whose agent does not.

use std::fmt;
use std::time::Duration;

use agentrun_desktop_protocol::{
    AccessibilityAnswer, AccessibilityRequest, HelperAnswer, HelperRequest, PointerRequest,
};
use bytes::Bytes;
use http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use snafu::{ResultExt, ensure};

use super::{Answer, Call, DataPlaneTarget};
use crate::client::Client;
use crate::error::{DesktopSnafu, Result, UnexpectedAnswerSnafu};
use crate::retry::Replay;

/// The most that a node takes for one accessibility request: a tree read gives up after 30 seconds,
/// and may wait for the request before it.
pub const ACCESSIBILITY_TIMEOUT: Duration = Duration::from_secs(60);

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
            takes: Duration::ZERO,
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
            takes: request.asked_time(),
        };
        match self.exchange(target, &call).await? {
            Answer::Whole { .. } => Ok(()),
            Answer::Stream(_) => switched(),
        }
    }

    /// Asks the accessibility helper of `target`'s macOS desktop one thing: an application's
    /// elements, the element at a point, a press, a value, the focus, or keys. It wakes a paused
    /// sandbox. A read is sent again after any failure that may pass; an action only after a
    /// refusal that says so, for an application that did not answer may have obeyed.
    pub async fn accessibility(
        &self,
        target: &mut DataPlaneTarget,
        request: &AccessibilityRequest,
    ) -> Result<AccessibilityAnswer> {
        let path = format!("/v1/sandboxes/{}/accessibility", target.sandbox_id);
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let asked = HelperRequest::MacOs(request.clone());
        let call = Call {
            method: Method::POST,
            path: &path,
            headers,
            body: asked.encode().context(DesktopSnafu)?.into(),
            replay: if request.is_read() {
                Replay::Safe
            } else {
                Replay::Unsent
            },
            takes: ACCESSIBILITY_TIMEOUT,
        };
        let Answer::Whole { status, body, .. } = self.exchange(target, &call).await? else {
            return switched();
        };
        match asked.decode_answer(&body).context(DesktopSnafu)? {
            HelperAnswer::Accessibility(answer) => Ok(answer),
            HelperAnswer::Descriptor(_) => UnexpectedAnswerSnafu {
                status: status.as_u16(),
                text: "it is another helper's answer",
            }
            .fail(),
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
