// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! `vm.snapshot` reads the options of this build beside its destination,
//! and the descriptors they lend.

use std::fs::File;
use std::sync::mpsc::Sender;

use log::error;
use micro_http::Body;
use vmm_sys_util::eventfd::EventFd;

use super::{GetHandler, PutHandler};
use crate::api::http::HttpError;
use crate::api::{ApiAction, ApiRequest, VmSnapshot};
use crate::snapshot_options;

impl PutHandler for VmSnapshot {
    fn handle_request(
        &'static self,
        api_notifier: EventFd,
        api_sender: Sender<ApiRequest>,
        body: &Option<Body>,
        files: Vec<File>,
    ) -> Result<Option<Body>, HttpError> {
        let Some(body) = body else {
            return Err(HttpError::BadRequest);
        };
        let config = serde_json::from_slice(body.raw())?;
        snapshot_options::accept(body.raw(), files).map_err(|why| {
            error!("VmSnapshot request refused: {why}");
            HttpError::BadRequest
        })?;
        self.send(api_notifier, api_sender, config)
            .map_err(HttpError::ApiError)
    }
}

impl GetHandler for VmSnapshot {}
