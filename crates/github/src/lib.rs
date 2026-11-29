#![no_std]

extern crate alloc;

pub mod configuration;

pub const ADAPTER: &str = "github";

pub mod access;

pub mod board;

pub mod canvas;

pub mod log;

pub mod mapping;

pub mod milestone;
pub mod migration;

mod number;

pub use number::{ISSUER, IssueNumber};
