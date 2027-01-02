// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The HTTP endpoints of the carried changes.
//!
//! Every endpoint is `PUT`. The HTTP thread checks the request first: a
//! malformed body, an unknown field or a wrong number of descriptors answers
//! 400 and never reaches the VMM thread. What passes either answers on the
//! HTTP thread or runs on the VMM thread with the VMM itself, where an error
//! answers 500. Success answers 204, or 200 with a body.

use std::fs::File;
use std::sync::mpsc::{Sender, channel};

use log::{error, info};
use micro_http::{Body, Method, Request, Response, StatusCode, Version};
use serde::de::DeserializeOwned;
use vmm_sys_util::eventfd::EventFd;

use super::{EndpointHandler, HTTP_ROOT, HttpRoutes};
use crate::Vmm;
use crate::api::ApiRequest;
use crate::cpu::cgroup;
use crate::device_manager::rate_limit;
use crate::memory_manager::read_advice;
use crate::seccomp_filters::ahead as threads_ahead;
#[cfg(feature = "local-cow")]
use crate::vm::{local_cow, settled_pause};
use crate::vm::{ahead, memory_round, written_pages};

/// Work for the VMM thread: it answers a body, or none.
pub(crate) type Job = Box<dyn FnOnce(&mut Vmm) -> anyhow::Result<Option<Vec<u8>>> + Send>;

/// What the HTTP thread made of a request.
pub(crate) enum Accepted {
    /// The HTTP thread answered: with a body, or none.
    Answered(Option<Vec<u8>>),
    /// The VMM thread answers.
    OnVmm(Job),
}

/// A request the HTTP thread refuses (400), with why.
#[derive(Debug)]
pub(crate) struct Refused(pub String);

impl Refused {
    pub(crate) fn new(why: impl Into<String>) -> Self {
        Refused(why.into())
    }
}

/// Checks a request's body and descriptors on the HTTP thread.
pub(crate) type Accept = fn(Option<&[u8]>, Vec<File>) -> Result<Accepted, Refused>;

/// The carried endpoints: each path under the API root, and what checks its
/// requests.
const ENDPOINTS: &[(&str, Accept)] = &[
    // A hypervisor VM made ahead of its guest.
    ("vmm.create-vm-ahead", ahead::accept),
    // Threads made ahead of the guest, each under its kind's filter.
    ("vmm.threads-ahead", threads_ahead::accept),
    // vCPU threads move themselves into a cgroup the manager lends.
    ("vm.vcpu-cgroup", cgroup::accept),
    // How the kernel reads guest memory and pmem files in from their files.
    ("vm.memory-read-advice", read_advice::accept),
    // Later captures take the pages a paused guest writes from the dirty log.
    ("vm.written-pages", written_pages::accept),
    // Rounds of a running guest's written pages.
    ("vm.memory-round", memory_round::accept),
    // A running device's limit set anew.
    ("vm.rate-limit", rate_limit::accept),
    // A seal or a switch of a drive the local COW engine serves.
    #[cfg(feature = "local-cow")]
    ("vm.local-cow-update", local_cow::accept),
    // A pause whose drives end their requests before the vCPUs stop.
    #[cfg(feature = "local-cow")]
    ("vm.pause-settled", settled_pause::accept),
];

/// Parses a body that must be present; unknown fields are the type's to
/// refuse.
pub(crate) fn json_body<T: DeserializeOwned>(body: Option<&[u8]>) -> Result<T, Refused> {
    let body = body.ok_or_else(|| Refused::new("the request has no body"))?;
    serde_json::from_slice(body).map_err(|e| Refused::new(format!("malformed body: {e}")))
}

/// Refuses a body.
pub(crate) fn no_body(body: Option<&[u8]>) -> Result<(), Refused> {
    match body {
        Some(body) if !body.is_empty() => Err(Refused::new("the request takes no body")),
        _ => Ok(()),
    }
}

/// Refuses a request that lends other than `count` descriptors.
pub(crate) fn descriptors(files: Vec<File>, count: usize) -> Result<Vec<File>, Refused> {
    if files.len() == count {
        Ok(files)
    } else {
        Err(Refused::new(format!(
            "expected {count} descriptors, received {}",
            files.len()
        )))
    }
}

/// Adds the carried endpoints to the API's routes.
pub(crate) fn add_routes(routes: &mut HttpRoutes) {
    for (path, accept) in ENDPOINTS {
        routes.routes.insert(
            format!("{HTTP_ROOT}/{path}"),
            Box::new(Carried {
                path,
                accept: *accept,
            }),
        );
    }
}

struct Carried {
    path: &'static str,
    accept: Accept,
}

fn answer(status: StatusCode, body: Option<Vec<u8>>) -> Response {
    let mut response = Response::new(Version::Http11, status);
    if let Some(body) = body {
        response.set_body(Body::new(body));
    }
    response
}

fn messages(messages: &[String]) -> Option<Vec<u8>> {
    serde_json::to_vec(messages).ok()
}

impl Carried {
    fn run(&self, job: Job, notifier: &EventFd, sender: &Sender<ApiRequest>) -> Response {
        let (answer_tx, answer_rx) = channel();
        let request: ApiRequest = Box::new(move |handler| {
            let result = match handler.carried_vmm() {
                Some(vmm) => job(vmm),
                None => Err(anyhow::anyhow!(
                    "this request handler serves no carried request"
                )),
            };
            // The HTTP thread waits for the answer; it is gone only if it died.
            answer_tx.send(result).ok();
            Ok(false)
        });
        if sender.send(request).is_err() || notifier.write(1).is_err() {
            return answer(
                StatusCode::InternalServerError,
                messages(&["the VMM thread does not take requests".to_string()]),
            );
        }
        match answer_rx.recv() {
            Ok(Ok(Some(body))) => answer(StatusCode::OK, Some(body)),
            Ok(Ok(None)) => answer(StatusCode::NoContent, None),
            Ok(Err(e)) => {
                error!("{}: {e:#}", self.path);
                answer(
                    StatusCode::InternalServerError,
                    messages(&e.chain().map(|e| e.to_string()).collect::<Vec<_>>()),
                )
            }
            Err(_) => answer(
                StatusCode::InternalServerError,
                messages(&["the VMM thread gave no answer".to_string()]),
            ),
        }
    }
}

impl EndpointHandler for Carried {
    fn handle_request(
        &self,
        req: &Request,
        api_notifier: EventFd,
        api_sender: Sender<ApiRequest>,
    ) -> Response {
        if req.method() != Method::Put {
            return answer(StatusCode::BadRequest, None);
        }
        // The request's own copies close with the request.
        let files = match req.files.iter().map(File::try_clone).collect() {
            Ok(files) => files,
            Err(e) => {
                return answer(
                    StatusCode::InternalServerError,
                    messages(&[format!("cannot keep a lent descriptor: {e}")]),
                );
            }
        };
        let body = req.body.as_ref().map(Body::raw);
        match (self.accept)(body, files) {
            Ok(Accepted::Answered(Some(body))) => answer(StatusCode::OK, Some(body)),
            Ok(Accepted::Answered(None)) => answer(StatusCode::NoContent, None),
            Ok(Accepted::OnVmm(job)) => self.run(job, &api_notifier, &api_sender),
            Err(Refused(why)) => {
                info!("{}: refused: {why}", self.path);
                answer(StatusCode::BadRequest, messages(&[why]))
            }
        }
    }
}
