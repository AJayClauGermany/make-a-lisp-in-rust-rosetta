//! One trait per [`Part`](crate::Part): the seams inside the components.
//!
//! A part trait asks for the smallest thing a crate can do in place of
//! another: an integer formatter never sees a value, a hasher never sees a
//! scope. The components assembled from parts (in `mal-parts`, `eval-std` and
//! `core-std`) are generic over these traits and know nothing else about what
//! is plugged in.
//!
//! Traits whose calls are cheap next to the work behind them are object safe,
//! and implemented for `Rc<T>`, so the choice can be made at run time without
//! compiling every combination. The ones in the evaluator's and environment's
//! inner loops ([`StackGuard`], [`Observer`], [`Symbols`], [`ScopeMap`]) are
//! generic instead, so that the default costs nothing.

mod core;
mod env;
mod eval;
mod printer;
mod reader;

pub use core::{Clock, Console, Files, Segmenter};
pub use env::{HasherPart, ScopeKey, ScopeMap, ScopeMapPart, Symbols};
pub use eval::{DepthExceeded, Observer, StackGuard};
pub use printer::{Escape, IntFormat};
pub use reader::{Builder, Diagnostics, LexError, Lexer, Token, TokenKind};
