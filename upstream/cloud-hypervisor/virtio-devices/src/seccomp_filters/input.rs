// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The seccomp rules of a virtio-input device's thread. The socket is bound
//! and made non-blocking before the thread starts; the thread only reads
//! datagrams from it (`recv` is `recvfrom`) besides what every virtio thread
//! does.

use seccompiler::SeccompRule;

pub(super) fn virtio_input_thread_rules() -> Vec<(i64, Vec<SeccompRule>)> {
    vec![(libc::SYS_recvfrom, vec![])]
}

#[cfg(test)]
mod tests {
    use seccompiler::SeccompAction;

    use super::super::{Thread, get_seccomp_filter, get_seccomp_rules};

    #[test]
    fn the_input_thread_reads_its_socket_and_opens_none() {
        let rules = get_seccomp_rules(Thread::VirtioInput);
        assert!(
            rules
                .iter()
                .any(|(number, _)| *number == libc::SYS_recvfrom)
        );
        for syscall in [
            libc::SYS_socket,
            libc::SYS_bind,
            libc::SYS_connect,
            libc::SYS_sendto,
            libc::SYS_sendmsg,
            libc::SYS_accept4,
            libc::SYS_ioctl,
        ] {
            assert!(
                !rules.iter().any(|(number, _)| *number == syscall),
                "{syscall}"
            );
        }
        assert!(
            !get_seccomp_filter(&SeccompAction::Trap, Thread::VirtioInput)
                .unwrap()
                .is_empty()
        );
    }
}
