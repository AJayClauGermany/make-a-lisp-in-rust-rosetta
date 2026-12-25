//! What every measuring bench target runs.
//!
//! The workloads are written once, generic over the
//! [`Harness`](mal_bench::Harness) that measures them, so `components.rs` and
//! `parts.rs` (time), `scaling.rs` (time at growing sizes), `allocations.rs`
//! and `instructions.rs` (counts) cannot disagree about what a workload is.

// Every bench target compiles this module and uses a part of it.
#![allow(dead_code)]

pub mod components;
pub mod parts;
pub mod scaling;
pub mod stacks;
