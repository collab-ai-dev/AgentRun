//! What a guest mounts from its node over NFS, as the text its kernel takes: the live mounts, and
//! the trees of its toolkits and exports. The agent mounts with these, and whoever tests a server
//! against a kernel's client mounts as a guest does.

use std::net::IpAddr;

use crate::operations::{NfsCacheLookups, NfsMount};

/// The cache options of the tree of toolkit mounts.
pub const TOOLKIT_TREE_CACHE: &str =
    "acregmin=3600,acregmax=3600,acdirmin=3600,acdirmax=3600,lookupcache=all";
/// The cache options of the tree of exports.
pub const EXPORT_TREE_CACHE: &str = "acregmin=3600,acregmax=3600,lookupcache=positive";
/// A cached live mount that names no bound: attributes up to 60 s, every lookup cached, no
/// close-to-open check.
pub const LIVE_CACHED: &str =
    "acregmin=3,acregmax=60,acdirmin=30,acdirmax=60,lookupcache=all,nocto";
/// An uncached live mount.
pub const LIVE_UNCACHED: &str = "noac,lookupcache=none";
/// The NFSv3 data of a mount from `server:port`, the NFS and MOUNT protocols both on that port so
/// the guest asks no port mapper, with `options` after.
pub fn nfs_data(server: IpAddr, port: u16, options: &str) -> String {
    let proto = if server.is_ipv6() { "tcp6" } else { "tcp" };
    format!(
        "vers=3,addr={server},proto={proto},port={port},mountaddr={server},mountvers=3,mountproto={proto},mountport={port},{options}"
    )
}

/// The source of an NFS mount of `path` on `server`.
pub fn nfs_source(server: IpAddr, path: &str) -> String {
    match server {
        IpAddr::V4(v4) => format!("{v4}:{path}"),
        IpAddr::V6(v6) => format!("[{v6}]:{path}"),
    }
}

/// The options of a live mount: hard, no locks or ACLs, a superblock of its own, cached or not.
/// A cached mount keeps an attribute for up to its bound, of a file and of a directory alike,
/// starting at the defaults' lower bound (3 s of a file, 30 s of a directory) or the bound, the
/// less, keeps the lookups it names, and opens a file with no close-to-open check. One that names
/// neither keeps the defaults: [`LIVE_CACHED`].
pub fn live_options(mount: &NfsMount) -> String {
    let cache = match (mount.cache, mount.cache_secs, mount.cache_lookups) {
        (false, ..) => LIVE_UNCACHED.to_owned(),
        (true, None, None) => LIVE_CACHED.to_owned(),
        (true, secs, lookups) => {
            let max = secs.unwrap_or(60);
            let lookups = match lookups.unwrap_or(NfsCacheLookups::All) {
                NfsCacheLookups::All => "all",
                NfsCacheLookups::Positive => "positive",
            };
            format!(
                "acregmin={},acregmax={max},acdirmin={},acdirmax={max},lookupcache={lookups},nocto",
                max.min(3),
                max.min(30)
            )
        }
    };
    format!("hard,nolock,noacl,nosharecache,{cache}")
}

/// The options of a tree of the export server.
pub fn tree_options(cache: &str) -> String {
    format!("{cache},nocto,noacl,hard,nolock,rsize=1048576")
}

#[cfg(test)]
#[path = "nfs.test.rs"]
mod tests;
