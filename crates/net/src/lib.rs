//! Networking for Termantula: fetching documents over HTTP(S), following
//! redirects, and reading local files for tests.
//!
//! This is the first stage of the pipeline: `net → dom → style → layout →
//! paint → tui`. It depends on no other Termantula crate.
