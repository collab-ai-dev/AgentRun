// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Vectored reads and writes (`IORING_OP_READV`, `IORING_OP_WRITEV`): a request of several
//! segments in one submission.

use std::fmt::Debug;

use super::{FixedFd, OpCode, Operation};

impl<T: Debug> Operation<T> {
    /// A vectored read into the `count` `iovec`s at `iovecs`, which stay valid until the
    /// operation completes.
    pub fn readv(fd: FixedFd, iovecs: usize, count: u32, offset: u64, user_data: T) -> Self {
        let mut op = Self::read(fd, iovecs, count, offset, user_data);
        op.opcode = OpCode::Readv;
        op
    }

    /// A vectored write from the `count` `iovec`s at `iovecs`, which stay valid until the
    /// operation completes.
    pub fn writev(fd: FixedFd, iovecs: usize, count: u32, offset: u64, user_data: T) -> Self {
        let mut op = Self::write(fd, iovecs, count, offset, user_data);
        op.opcode = OpCode::Writev;
        op
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vectored_opcodes() {
        let op = Operation::readv(0, 0x1000, 3, 512, 7u8);
        assert!(matches!(op.opcode, OpCode::Readv));
        assert_eq!(op.len, Some(3));
        assert_eq!(<&'static str>::from(OpCode::Writev), "writev");
    }
}
