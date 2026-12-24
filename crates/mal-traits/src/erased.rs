//! Components with their implementation hidden: one type per trait, whatever
//! is inside.
//!
//! Every row is its own type, so code generic over five rows is compiled once
//! per *combination* of rows. That is what a benchmark wants and nothing else
//! does. These types put the row behind a trait object instead: an
//! interpreter over [`DynReader`], [`DynPrinter`] and [`DynEnv`] is compiled
//! once and runs any combination, at the price of an indirect call per
//! operation (and, for environments, one more allocation per scope).
//!
//! They implement the same component traits as the rows they hide, so nothing
//! downstream can tell the difference.

use std::fmt;
use std::rc::Rc;

use crate::{Env, Evaluator, Printer, ReadOutcome, Reader, ReaderError};

/// Any [`Reader`] of `V`s.
pub type DynReader<V> = Rc<dyn Reader<Value = V, Error = ErasedReadError>>;

/// Any [`Printer`] of `V`s.
pub type DynPrinter<V> = Rc<dyn Printer<Value = V>>;

/// Any [`Evaluator`] over environment `E`.
pub type DynEvaluator<E, X> = Rc<dyn Evaluator<Value = <E as Env>::Value, Env = E, Error = X>>;

/// A reader error with its type erased but everything [`ReaderError`]
/// promises kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErasedReadError {
    message: String,
    incomplete: bool,
    offset: Option<usize>,
}

impl ErasedReadError {
    /// Keep what `error` says about itself.
    pub fn new(error: &impl ReaderError) -> Self {
        Self {
            message: error.to_string(),
            incomplete: error.is_incomplete(),
            offset: error.offset(),
        }
    }
}

impl fmt::Display for ErasedReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ErasedReadError {}

impl ReaderError for ErasedReadError {
    fn is_incomplete(&self) -> bool {
        self.incomplete
    }

    fn offset(&self) -> Option<usize> {
        self.offset
    }
}

/// Hide `reader`'s type.
pub fn erase_reader<R: Reader + 'static>(reader: R) -> DynReader<R::Value> {
    Rc::new(ErasedReader(reader))
}

/// A reader whose errors are [`ErasedReadError`]s: the error type is the one
/// thing that differs between two readers of the same value.
struct ErasedReader<R>(R);

impl<R: Reader> Reader for ErasedReader<R> {
    type Value = R::Value;
    type Error = ErasedReadError;

    fn read_str(&self, input: &str) -> Result<ReadOutcome<R::Value>, ErasedReadError> {
        self.0.read_str(input).map_err(|e| ErasedReadError::new(&e))
    }
}

/// Any [`Env`] binding `V`s.
///
/// A struct rather than an alias, because [`Env`] itself cannot be a trait
/// object: `child` and `clone` return the environment's own type.
pub struct DynEnv<V>(Rc<dyn ObjectEnv<V>>);

impl<V: 'static> DynEnv<V> {
    /// Hide `env`'s type.
    pub fn new<E: Env<Value = V> + 'static>(env: E) -> Self {
        Self(Rc::new(env))
    }
}

/// [`Env`] with `Self` erased from its return types.
trait ObjectEnv<V> {
    fn child(&self) -> DynEnv<V>;
    fn set(&self, symbol: &str, value: V);
    fn set_shared(&self, symbol: &Rc<str>, value: V);
    fn get(&self, symbol: &str) -> Option<V>;
    fn contains(&self, symbol: &str) -> bool;
}

impl<E: Env + 'static> ObjectEnv<E::Value> for E {
    fn child(&self) -> DynEnv<E::Value> {
        DynEnv(Rc::new(Env::child(self)))
    }
    fn set(&self, symbol: &str, value: E::Value) {
        Env::set(self, symbol, value);
    }
    fn set_shared(&self, symbol: &Rc<str>, value: E::Value) {
        Env::set_shared(self, symbol, value);
    }
    fn get(&self, symbol: &str) -> Option<E::Value> {
        Env::get(self, symbol)
    }
    fn contains(&self, symbol: &str) -> bool {
        Env::contains(self, symbol)
    }
}

// Derived `Clone` would require `V: Clone`.
impl<V> Clone for DynEnv<V> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<V> fmt::Debug for DynEnv<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DynEnv")
    }
}

impl<V: 'static> Env for DynEnv<V> {
    type Value = V;

    fn child(&self) -> Self {
        self.0.child()
    }
    fn set(&self, symbol: &str, value: V) {
        self.0.set(symbol, value);
    }
    fn set_shared(&self, symbol: &Rc<str>, value: V) {
        self.0.set_shared(symbol, value);
    }
    fn get(&self, symbol: &str) -> Option<V> {
        self.0.get(symbol)
    }
    fn contains(&self, symbol: &str) -> bool {
        self.0.contains(symbol)
    }
}
