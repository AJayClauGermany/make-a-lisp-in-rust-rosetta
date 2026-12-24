//! The evaluator.

use std::rc::Rc;

use crate::Env;

/// Evaluates a form in an environment.
///
/// This is the `EVAL` function of the mal guide and the heart of each
/// `stepN_*.qx` file. Special forms, function application, tail-call
/// optimisation, macro expansion and `try*`/`catch*` all live here.
///
/// The evaluator fixes the value representation, which is why it is the
/// component that compares memory-management strategies (`Rc`, `Arc`, arenas,
/// tracing garbage collectors) rather than any one crate category.
pub trait Evaluator {
    /// The value representation this evaluator operates on.
    type Value;
    /// The environment type this evaluator binds symbols in.
    type Env: Env<Value = Self::Value>;
    /// Raised for unbound symbols, bad arity, and `throw`.
    type Error: std::error::Error;

    /// Evaluate `ast` in `env`.
    ///
    /// Takes `&self` because evaluation re-enters the evaluator: `eval`,
    /// `apply`, `map`, `swap!` and macros all call back into it from inside a
    /// call to it.
    fn eval(&self, ast: Self::Value, env: &Self::Env) -> Result<Self::Value, Self::Error>;
}

impl<T: Evaluator + ?Sized> Evaluator for Rc<T> {
    type Value = T::Value;
    type Env = T::Env;
    type Error = T::Error;

    fn eval(&self, ast: T::Value, env: &T::Env) -> Result<T::Value, T::Error> {
        (**self).eval(ast, env)
    }
}
