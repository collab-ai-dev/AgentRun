// Copyright 2020 Amazon.com, Inc. or its affiliates. All Rights Reserved.
// SPDX-License-Identifier: Apache-2.0

/// Module with the implementation of a Bus that can hold devices.
pub mod bus;
/// VM interrupts implementation.
pub mod interrupts;
/// Rounds of the pages a running guest wrote.
pub mod dirty_rounds;
/// Module with Kvm implementation.
pub mod kvm;
/// The order of a restore's KVM registrations: every memory slot before any ioeventfd.
pub mod ioevents;
/// Module with GuestMemory implementation.
pub mod memory;
/// Resolved ranges of guest memory.
pub mod memory_slice;
/// Resource manager for devices.
pub mod resources;
/// A diff snapshot written into a memory layer at an offset.
pub mod snapshot_layer;
/// Threads a process makes ahead of its build.
pub mod threads_ahead;
/// Module with Vcpu implementation.
pub mod vcpu;
/// vCPU threads in a cgroup the process's parent prepared.
pub mod vcpu_cgroup;
/// Module with Vm implementation.
pub mod vm;
/// The KVM VM a process creates ahead of its build.
pub mod vm_ahead;
/// Where a VM finds the pages its guest wrote.
pub mod written_pages;
/// A diff snapshot into a new memory file that leaves a hole for each page that reads as zero.
pub mod zero_pages;
