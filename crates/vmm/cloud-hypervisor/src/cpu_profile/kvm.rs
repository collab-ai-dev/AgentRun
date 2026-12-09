//! What `/dev/kvm` reports of the CPU and the MSRs it offers a guest: the three answers the VMM
//! builds a guest's CPU from.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::OpenOptionsExt as _;

use super::{CpuidEntry, HostCpu};

/// `_IOWR(KVMIO, 0x05, struct kvm_cpuid2)`.
const KVM_GET_SUPPORTED_CPUID: u32 = 0xC008_AE05;
/// `_IOWR(KVMIO, 0x02, struct kvm_msr_list)`.
const KVM_GET_MSR_INDEX_LIST: u32 = 0xC004_AE02;
/// `_IOWR(KVMIO, 0x0a, struct kvm_msr_list)`.
const KVM_GET_MSR_FEATURE_INDEX_LIST: u32 = 0xC004_AE0A;
/// `_IOWR(KVMIO, 0x88, struct kvm_msrs)`.
const KVM_GET_MSRS: u32 = 0xC008_AE88;

/// KVM's own bound on the entries of its supported CPUID.
const MAX_CPUID_ENTRIES: usize = 256;
/// The `u32`s of a `struct kvm_cpuid_entry2`, and of the header before them.
const ENTRY_WORDS: usize = 10;
const HEADER_WORDS: usize = 2;
/// Far more MSRs than any KVM lists: the call fails rather than cuts a list.
const MAX_MSRS: usize = 4096;

pub(super) fn read() -> io::Result<HostCpu> {
    let kvm = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC)
        .open("/dev/kvm")?;
    let msr_index = msr_list(&kvm, KVM_GET_MSR_INDEX_LIST)?;
    let features = msr_list(&kvm, KVM_GET_MSR_FEATURE_INDEX_LIST)?;
    Ok(HostCpu {
        cpuid: supported_cpuid(&kvm)?,
        msr_index,
        feature_msrs: feature_msrs(&kvm, &features)?,
    })
}

#[allow(unsafe_code)]
fn supported_cpuid(kvm: &File) -> io::Result<Vec<CpuidEntry>> {
    let mut words = vec![0_u32; HEADER_WORDS + MAX_CPUID_ENTRIES * ENTRY_WORDS];
    words[0] = MAX_CPUID_ENTRIES as u32;
    // SAFETY: `words` holds a `struct kvm_cpuid2` whose `nent` is the number of entries the
    // buffer has room for, which KVM does not write past; `kvm` is an open descriptor of
    // /dev/kvm that outlives the call.
    let answer = unsafe {
        libc::ioctl(
            kvm.as_raw_fd(),
            KVM_GET_SUPPORTED_CPUID as libc::Ioctl,
            words.as_mut_ptr(),
        )
    };
    if answer < 0 {
        return Err(io::Error::last_os_error());
    }
    let count = (words[0] as usize).min(MAX_CPUID_ENTRIES);
    Ok(words[HEADER_WORDS..]
        .chunks_exact(ENTRY_WORDS)
        .take(count)
        .map(|entry| CpuidEntry {
            function: entry[0],
            index: entry[1],
            eax: entry[3],
            ebx: entry[4],
            ecx: entry[5],
            edx: entry[6],
        })
        .collect())
}

#[allow(unsafe_code)]
fn msr_list(kvm: &File, request: u32) -> io::Result<Vec<u32>> {
    let mut words = vec![0_u32; 1 + MAX_MSRS];
    words[0] = MAX_MSRS as u32;
    // SAFETY: `words` holds a `struct kvm_msr_list` whose `nmsrs` is the number of indices the
    // buffer has room for, which KVM does not write past; `kvm` is an open descriptor of
    // /dev/kvm that outlives the call.
    let answer =
        unsafe { libc::ioctl(kvm.as_raw_fd(), request as libc::Ioctl, words.as_mut_ptr()) };
    if answer < 0 {
        return Err(io::Error::last_os_error());
    }
    let count = (words[0] as usize).min(MAX_MSRS);
    Ok(words[1..=count].to_vec())
}

#[allow(unsafe_code)]
fn feature_msrs(kvm: &File, addresses: &[u32]) -> io::Result<Vec<(u32, u64)>> {
    // A `struct kvm_msrs`: its header (`nmsrs`, padding), then an index (with padding) and a
    // value for each MSR.
    let mut words = vec![0_u64; 1 + addresses.len() * 2];
    words[0] = addresses.len() as u64;
    for (slot, address) in addresses.iter().enumerate() {
        words[1 + slot * 2] = u64::from(*address);
    }
    // SAFETY: `words` holds a `struct kvm_msrs` of `nmsrs` entries, all in the buffer; `kvm` is
    // an open descriptor of /dev/kvm that outlives the call.
    let answer = unsafe {
        libc::ioctl(
            kvm.as_raw_fd(),
            KVM_GET_MSRS as libc::Ioctl,
            words.as_mut_ptr(),
        )
    };
    if answer < 0 {
        return Err(io::Error::last_os_error());
    }
    // KVM reads the MSRs in order and stops at the first it cannot read.
    let read = usize::try_from(answer).unwrap_or(0).min(addresses.len());
    Ok(addresses[..read]
        .iter()
        .enumerate()
        .map(|(slot, address)| (*address, words[2 + slot * 2]))
        .collect())
}
