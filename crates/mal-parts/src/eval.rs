//! Dependency-free evaluator parts.

use std::cell::Cell;
use std::rc::Rc;

use mal_traits::parts::{Console, DepthExceeded, Observer, StackGuard};
use mal_traits::{Env, Printer};
use mal_types::Value;

use mal_traits::part_row;

/// The `std` stack guard: none. Recursion that is too deep overflows the
/// native stack and aborts the process.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoGuard;

part_row! { NoGuard: StackGuard, "std", &[], "none: deep recursion aborts the process" }

impl StackGuard for NoGuard {
    #[inline]
    fn enter<R>(&self, f: impl FnOnce() -> R, _: impl FnOnce(DepthExceeded) -> R) -> R {
        f()
    }
}

/// Refuses to nest deeper than a fixed number of evaluations, which turns a
/// stack overflow into an error a program can catch.
#[derive(Debug, Clone)]
pub struct DepthLimit {
    limit: usize,
    depth: Rc<Cell<usize>>,
}

part_row! {
    DepthLimit: StackGuard, "limit", &[],
    "counts nested evaluations; too deep is an error try* can catch"
}

impl DepthLimit {
    /// The default limit. One level of evaluation takes about 7 KiB of stack
    /// in a debug build, so this uses less than half of the 8 MiB a main
    /// thread usually has. A release build, or a bigger stack, can afford
    /// more; a 2 MiB spawned thread in a debug build cannot afford this.
    pub const DEFAULT: usize = 500;

    /// Allow `limit` evaluations to be nested.
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            depth: Rc::default(),
        }
    }
}

impl Default for DepthLimit {
    fn default() -> Self {
        Self::new(Self::DEFAULT)
    }
}

impl StackGuard for DepthLimit {
    fn enter<R>(&self, f: impl FnOnce() -> R, refuse: impl FnOnce(DepthExceeded) -> R) -> R {
        /// Leaves the level again however `f` ends, so a panic that is caught
        /// further out does not use up depth for good.
        struct Leave<'a>(&'a Cell<usize>);
        impl Drop for Leave<'_> {
            fn drop(&mut self) {
                self.0.set(self.0.get() - 1);
            }
        }
        if self.depth.get() >= self.limit {
            return refuse(DepthExceeded { limit: self.limit });
        }
        self.depth.set(self.depth.get() + 1);
        let _leave = Leave(&self.depth);
        f()
    }
}

/// The `std` observer: nobody is watching.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoObserver;

part_row! { NoObserver: Observer, "std", &[], "none" }

impl<E: Env> Observer<E> for NoObserver {
    #[inline]
    fn on_eval(&self, _ast: &E::Value, _env: &E) {}
}

/// The guide's `DEBUG-EVAL`: while that symbol is bound to something true,
/// print `EVAL: ` and each form before evaluating it.
///
/// It costs an environment lookup per evaluation whether or not the symbol is
/// bound, which is why it is a part and not simply on.
#[derive(Debug, Clone, Default)]
pub struct DebugEval<P, C> {
    printer: P,
    console: C,
}

part_row! {
    DebugEval<(), ()>: Observer, "debug-eval", &[],
    "the guide's DEBUG-EVAL: prints each form while that symbol is true"
}

impl<P, C> DebugEval<P, C> {
    /// Print forms with `printer` to `console`.
    pub const fn new(printer: P, console: C) -> Self {
        Self { printer, console }
    }
}

impl<E, P, C> Observer<E> for DebugEval<P, C>
where
    E: Env<Value = Value>,
    P: Printer<Value = Value> + Clone,
    C: Console + Clone,
{
    fn on_eval(&self, ast: &Value, env: &E) {
        if env.get("DEBUG-EVAL").is_some_and(|v| v.is_truthy()) {
            let form = self.printer.pr_str(ast, true);
            // Tracing must not change what the program does, so a console
            // that cannot be written to is ignored.
            let _ = self.console.print_line(&format!("EVAL: {form}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_conform() {
        mal_testkit::check_stack_guard(&NoGuard);
        mal_testkit::check_stack_guard(&DepthLimit::default());
    }

    #[test]
    fn depth_limit_refuses_and_recovers() {
        fn nest(guard: &DepthLimit, levels: usize) -> Result<(), DepthExceeded> {
            if levels == 0 {
                return Ok(());
            }
            guard.enter(|| nest(guard, levels - 1), Err)
        }
        let guard = DepthLimit::new(3);
        assert_eq!(nest(&guard, 3), Ok(()));
        assert_eq!(nest(&guard, 4), Err(DepthExceeded { limit: 3 }));
        // The failed attempt left nothing behind, and clones count together.
        assert_eq!(nest(&guard, 3), Ok(()));
        let clone = guard.clone();
        assert_eq!(
            guard.enter(|| nest(&clone, 3), Err),
            Err(DepthExceeded { limit: 3 })
        );
    }
}
