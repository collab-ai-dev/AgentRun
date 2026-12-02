//! What the integration tests share: a fake S3 store and a small NFSv3 client.

#![allow(dead_code)]

pub mod nfs;
pub mod s3;

pub use agentrun_mount_server::rpc;
