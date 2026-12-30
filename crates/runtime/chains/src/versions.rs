//! The store of one sandbox's disk versions: its directory and files ([`dir`]), the identity of
//! the base all its chains stand on ([`base`]), the counts that an open rebuilds from the
//! records and the headers ([`counts`]), and the pure rules over versions: which run of a chain
//! to fold ([`choice`], written and placed by [`fold`]), which versions stay ([`rules`]) and what
//! the store takes ([`space`]). [`unwritten`] gives back what a sealed file never wrote,
//! [`stand`] lets a running VM stand on what its store folded, and [`imports`] keeps the
//! versions that came from elsewhere, which are of no store.
//!
//! The records themselves belong to the node: this crate keeps them as bytes, writes them under
//! a staging name and renames them, and never reads what is in them. Nothing here decides when a
//! fold or a compaction runs.

pub mod base;
pub mod choice;
pub mod counts;
pub mod dir;
pub mod fold;
pub mod imports;
pub mod rules;
pub mod space;
pub mod stand;
pub mod unwritten;

pub use base::{
    BaseIdentity, DiskBase, base_identity, drop_kept_bases, file_fingerprint, keep_base,
};
pub use choice::{
    ChainFile, FoldLimits, FoldPick, FoldWhy, IMPORTED_LEVEL, MOST_FILES, choose_fold,
};
pub use counts::{Counted, CountedFile, count_store, file_of, release_head};
pub use dir::{
    GIVEN_FILE, PRESENT_FILE, RECORD_SUFFIX, UPLOAD_DIR, UPLOADED_FILE, VERSIONS_DIR, VersionsDir,
    record_name, sequence_of,
};
pub use fold::{Placed, StoreFold, place_fold, take_out, write_fold};
pub use imports::{IMPORTS_DIR, begin_import, leave_imports, remove_left_imports};
pub use rules::{SourceRules, Stay, VersionFacts, VersionSource, which_stay};
pub use space::{ChainSpace, Space, for_room, read_maps};
pub use stand::{REPLACED_DIR, Stood, release_replaced, replaced_bytes, stand_on_store};
pub use unwritten::{GivenBack, give_back_unwritten};
