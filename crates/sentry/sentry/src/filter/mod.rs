//! The seccomp programs of the sentry's processes, as data: the sentry's own filter, the
//! waiter's, the broker's and a helper's; the BPF builder that checks every jump; and an
//! interpreter over `seccomp_data`.

pub mod blocks;
pub mod bpf;
pub mod plain;
pub mod sentry;
