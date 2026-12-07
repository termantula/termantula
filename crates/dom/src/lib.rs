//! The document tree for Termantula.
//!
//! HTML is parsed with `html5ever` into our own arena-based tree: every node
//! lives in one `Vec` and nodes refer to each other by index (`NodeId`).
//! It depends on no other Termantula crate.
