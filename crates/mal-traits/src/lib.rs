//! Component traits for the Make-a-Lisp rosetta comparison.
//!
//! [Make-a-Lisp][mal] (mal) splits a Lisp interpreter into a handful of
//! well-defined components (reader, printer, environment, evaluator, core
//! namespace, REPL) and a numbered ladder of steps that each add a feature.
//! That makes it a good yardstick for comparing Rust crates: every component
//! can be implemented several times with different crates, and the shared
//! interface in this crate is what lets the implementations be swapped and
//! measured against each other.
//!
//! This crate contains **no implementations and no dependencies**. It
//! defines:
//!
//! * the vocabulary of the comparison: [`Component`] and [`Step`];
//! * one trait per component: [`Reader`], [`Printer`], [`Env`],
//!   [`Evaluator`], [`CoreNamespace`], [`LineEditor`] and [`Interpreter`];
//! * the level below: a [`Part`] is a separable job inside a component, and
//!   [`parts`] has one small trait for each;
//! * [`erased`], which hides a component's implementation behind its trait so
//!   code can hold *any* row without being compiled for each;
//! * [`Implementation`] metadata so a binary or a report generator can list
//!   what has been implemented, with which crates, and how far up the step
//!   ladder it gets, and the [`Row`] trait that attaches it to the
//!   implementing type so generic code can label any combination of rows;
//! * [`run_repl`], the one piece of shared behaviour: the read-eval-print
//!   loop driver, generic over a line editor and an interpreter.
//!
//! Comparison implementations live in their own crates under
//! `comparisons/<component>/<crate>/` (or `comparisons/<part>/<crate>/`) in
//! the repository and are written against this crate.
//!
//! [mal]: https://github.com/kanaka/mal

mod component;
mod core;
mod env;
pub mod erased;
mod eval;
mod part;
pub mod parts;
mod printer;
mod reader;
mod registry;
mod repl;

pub use component::{Component, Step};
pub use core::CoreNamespace;
pub use env::Env;
pub use eval::Evaluator;
pub use part::{Part, PartImplementation, PartRow};
pub use printer::Printer;
pub use reader::{ReadOutcome, Reader, ReaderError};
pub use registry::{CrateRef, Implementation, Row};
pub use repl::{Interpreter, LineEditor, ReplOutcome, run_repl, run_repl_multiline};
