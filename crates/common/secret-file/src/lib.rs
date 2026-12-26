//! The files of a process's secrets.
//!
//! **Read**: [`read_secret_file`] takes a regular file of at most 16 KiB that its group and others
//! can neither read nor write, and follows no symbolic link. Every process reads its secrets under
//! this one rule; [`read_secret_list`] lets a file that holds a token for each node of a cell be
//! larger. [`read_public_file`] is for a certificate or a CA.
//!
//! **Hold**: a [`Token`], or the [`NodeTokens`] of a cell, is replaced while calls use it.
//!
//! **Watch**: [`FileMarks`] tells whether files changed since they were last read, so that a process
//! takes a renewed one without a signal.
//!
//! **Install**: a pod gets a Secret as links into a directory that its group may read, which the
//! rule refuses, and no option of the volume changes that. [`install_secrets`] copies such a
//! directory into memory of the pod as files that the rule takes.

#![forbid(unsafe_code)]

mod error;
mod install;
mod marks;
mod read;
#[cfg(feature = "test-support")]
pub mod test_support;
mod tokens;

pub use error::Error;
pub use install::{MAX_INSTALLED_BYTES, install_secrets};
pub use marks::FileMarks;
pub use read::{
    MAX_PUBLIC_BYTES, MAX_SECRET_BYTES, MAX_SECRET_LIST_BYTES, read_public_file, read_secret_file,
    read_secret_list,
};
pub use tokens::{NodeTokens, TOKEN_MAX_BYTES, TOKEN_MIN_BYTES, Token};
