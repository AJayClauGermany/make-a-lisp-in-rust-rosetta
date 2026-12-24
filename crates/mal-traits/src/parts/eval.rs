//! Parts of the evaluator: what its recursion runs under, and who watches.

use std::fmt;

use crate::Env;

/// Evaluation nested deeper than a [`StackGuard`] allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepthExceeded {
    /// The deepest nesting allowed.
    pub limit: usize,
}

impl fmt::Display for DepthExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "evaluation nested deeper than {} levels", self.limit)
    }
}

impl std::error::Error for DepthExceeded {}

/// What happens when the evaluator calls itself.
///
/// Tail calls loop, but an argument, a condition or a `let*` binding is
/// evaluated by a recursive call, and a program that nests those deeply
/// enough overflows the native stack and aborts the process. A guard wraps
/// every such call, and can count it, refuse it or give it more stack.
///
/// Clones share their state, because an evaluator is cloned into each closure
/// it creates.
pub trait StackGuard: Clone {
    /// Run `f`, which is one evaluation nested in the current one, or return
    /// what `refuse` makes of the error if that is too deep.
    ///
    /// The result is `f`'s own and not a `Result` around it: wrapping one
    /// made every evaluation about half as slow again, whatever the guard.
    fn enter<R>(&self, f: impl FnOnce() -> R, refuse: impl FnOnce(DepthExceeded) -> R) -> R;
}

/// Is told about every form just before it is evaluated.
///
/// The guide has the evaluator print each form when `DEBUG-EVAL` is bound,
/// which takes a printer that `EVAL` otherwise has no use for. An observer
/// brings its own, and can as well trace, count or profile.
pub trait Observer<E: Env>: Clone {
    /// `ast` is about to be evaluated in `env`. Called for tail calls and
    /// macro expansions too, which do not recurse.
    fn on_eval(&self, ast: &E::Value, env: &E);
}
