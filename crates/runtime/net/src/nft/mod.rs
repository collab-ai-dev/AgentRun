//! nf_tables: the in-process encoder of the node's rulesets. A transaction is held as the
//! statements `nft -f` would read and goes to the kernel as the netlink messages nft sends for
//! that text, in one batch the kernel applies or refuses whole.

pub mod build;
pub mod expr;
pub mod model;
pub mod netlink;
