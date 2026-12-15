//! Syntax-aware source partitioning, offline BM25 search, and durable file
//! watchers. Chunks reproduce the source exactly. Dense (embedding) and
//! hybrid search are optional.
//!
//! - [`bench_v1`] handles chunking and polling. On Linux, `watch2` watches
//!   files with inotify.
//! - [`search`] and [`index2`] provide the indexes.
//! - [`dense`] handles embeddings and [`vector`] stores the vectors.
//! - [`hybrid`] supports lexical, dense, and hybrid search.
//!
//! See `docs/arko_index-reference.md` for the rules and trade-offs.
pub mod bench_v1;
pub mod dense;
mod files;
mod front_matter;
mod fsio;
mod headers;
pub mod hybrid;
mod languages;
pub mod search;
mod syntax;
pub mod vector;
mod watch;

pub mod index2;
mod normalize;
mod par;
mod rules;
pub use par::threads;
#[cfg(unix)]
mod scan;
mod tokenize;
#[cfg(target_os = "linux")]
pub mod watch2;
pub use files::{FileRules, Report, SkipReason, Skipped};
pub use fsio::StateInUse;
#[cfg(unix)]
pub use scan::{bench_scan, bench_scan_with};
