//! Components assembled from parts, and the `std` implementation of each part.
//!
//! `mal-traits` splits each component into [parts](mal_traits::parts). This
//! crate has the other half of that split:
//!
//! * a reader, a printer and an environment that are *only* the glue between
//!   parts: [`PartsReader`], [`PartsPrinter`] and [`PartsEnv`]. They are rows
//!   like any other, all called `parts`, and with every part left at its
//!   default they do what the `std` rows do;
//! * an implementation of every part that needs no third-party crate. The
//!   `std` one is the default; a few parts have a second.
//!
//! The evaluator and the core namespace need no assembled twin: `eval-std`
//! and `core-std` take their parts directly.
//!
//! Parts that wrap a crate live with that crate under `comparisons/`: next to
//! the row if the crate already is one (`reader-logos` also exports a lexer),
//! or in `comparisons/<part>/<crate>/` if a part is all it does.
//!
//! No third-party dependencies, like `mal-traits` and `mal-types`.

mod core;
mod env;
mod eval;
mod printer;
mod reader;

pub use core::{CharSegmenter, Host, MemoryConsole, MemoryFiles, StdClock, StdConsole, StdFiles};
pub use env::{BTreeScope, OwnedSymbols, PartsEnv, SharedSymbols, SipHasher, StdScope};
pub use eval::{DebugEval, DepthLimit, NoGuard, NoObserver};
pub use printer::{CharEscape, PartsPrinter, StdIntFormat};
pub use reader::{
    CaretDiagnostics, MessageDiagnostics, PartsReader, ReadError, SharedBuilder, StdLexer,
};
