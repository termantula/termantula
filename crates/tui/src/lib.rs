//! The terminal frontend for Termantula, built on `ratatui` and `crossterm`.
//!
//! This is the only crate that touches the terminal. Everything before it in
//! the pipeline also works headless (for example `termantula --dump`).
