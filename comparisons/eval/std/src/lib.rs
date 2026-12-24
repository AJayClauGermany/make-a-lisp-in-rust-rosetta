//! The `std` evaluator row: a tree-walking `EVAL` over [`Rc`]-shared values.
//!
//! This is the guide's stepA evaluator: special forms, closures, a loop for
//! tail calls in `if`, `do`, `let*`, `try*`/`catch*` handlers and closure
//! application, quasiquote expansion and macros. Memory is managed by
//! reference counting alone, so closures that capture the environment they
//! are defined in (every recursive `def!`) form cycles that are never freed;
//! that is the cost this row stands for, and what the tracing-GC rows would
//! be compared against.
//!
//! The evaluator is generic over the environment row, so the same evaluator
//! runs on every environment implementation, and over two parts: a
//! [`StackGuard`] around every recursive evaluation and an [`Observer`] of
//! every step. Their defaults do nothing and compile to nothing.

use std::any::Any;
use std::marker::PhantomData;
use std::rc::Rc;

use mal_parts::{NoGuard, NoObserver};
use mal_traits::parts::{Observer, StackGuard};
use mal_traits::{Component, Env, Evaluator, Implementation, Step};
use mal_types::{Closure, MalError, Result, Value};

/// Table entry for [`StdEvaluator`].
pub const IMPLEMENTATION: Implementation = Implementation {
    name: "std",
    component: Component::Evaluator,
    crates: &[],
    highest_step: Step::Mal,
    notes: "Rc values, loop-based TCO, closures capture a type-erased env; Rc cycles leak",
};

impl<E, G, O> mal_traits::Row for StdEvaluator<E, G, O> {
    const IMPLEMENTATION: &'static Implementation = &IMPLEMENTATION;
}

/// The evaluator. It has no state of its own beyond its parts: everything
/// lives in the environment, and each closure carries a clone of the evaluator
/// that created it, which is what lets the core namespace call it.
pub struct StdEvaluator<E, G = NoGuard, O = NoObserver> {
    guard: G,
    observer: O,
    // `fn() -> _` keeps the marker `Send`/`Sync`-neutral and covariant.
    env: PhantomData<fn() -> E>,
}

impl<E> StdEvaluator<E> {
    /// An evaluator for environments of type `E`, with the default parts.
    pub const fn new() -> Self {
        Self::with_parts(NoGuard, NoObserver)
    }
}

impl<E, G, O> StdEvaluator<E, G, O> {
    /// An evaluator that recurses through `guard` and reports to `observer`.
    pub const fn with_parts(guard: G, observer: O) -> Self {
        Self {
            guard,
            observer,
            env: PhantomData,
        }
    }
}

impl<E, G: Default, O: Default> Default for StdEvaluator<E, G, O> {
    fn default() -> Self {
        Self::with_parts(G::default(), O::default())
    }
}

// Derived `Clone` would require `E: Clone`.
impl<E, G: Clone, O: Clone> Clone for StdEvaluator<E, G, O> {
    fn clone(&self) -> Self {
        Self::with_parts(self.guard.clone(), self.observer.clone())
    }
}

impl<E, G, O> std::fmt::Debug for StdEvaluator<E, G, O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StdEvaluator")
    }
}

impl<E, G, O> Evaluator for StdEvaluator<E, G, O>
where
    E: Env<Value = Value> + 'static,
    G: StackGuard + 'static,
    O: Observer<E> + 'static,
{
    type Value = Value;
    type Env = E;
    type Error = MalError;

    fn eval(&self, ast: Value, env: &E) -> Result<Value> {
        self.guard
            .enter(|| self.run(ast, env))
            .unwrap_or_else(|e| Err(MalError::msg(e.to_string())))
    }
}

/// What a closure captures: its environment, and the evaluator to run it with
/// when it is called from outside one.
struct Captured<E, G, O> {
    env: E,
    evaluator: StdEvaluator<E, G, O>,
}

impl<E, G, O> StdEvaluator<E, G, O>
where
    E: Env<Value = Value> + 'static,
    G: StackGuard + 'static,
    O: Observer<E> + 'static,
{
    /// The body of [`eval`](Evaluator::eval): one level of recursion, looping
    /// for tail calls.
    #[allow(clippy::too_many_lines)] // One match over the special forms reads best whole.
    fn run(&self, mut ast: Value, env: &E) -> Result<Value> {
        let mut env = env.clone();
        loop {
            self.observer.on_eval(&ast, &env);
            let items = match &ast {
                Value::List(items, _) if !items.is_empty() => Rc::clone(items),
                Value::Symbol(name) => {
                    return env
                        .get(name)
                        .ok_or_else(|| MalError::msg(format!("'{name}' not found")));
                }
                Value::Vector(items, _) => {
                    let items = items
                        .iter()
                        .map(|item| self.eval(item.clone(), &env))
                        .collect::<Result<_>>()?;
                    return Ok(Value::vector(items));
                }
                Value::Map(map, _) => {
                    let mut evaluated = map.as_ref().clone();
                    for value in evaluated.values_mut() {
                        *value = self.eval(value.clone(), &env)?;
                    }
                    return Ok(Value::map(evaluated));
                }
                _ => return Ok(ast),
            };

            let special = match &items[0] {
                Value::Symbol(name) => Some(name.as_ref()),
                _ => None,
            };
            match (special, &items[1..]) {
                (Some("def!"), [Value::Symbol(name), value]) => {
                    let value = self.eval(value.clone(), &env)?;
                    env.set_shared(name, value.clone());
                    return Ok(value);
                }
                (Some("defmacro!"), [Value::Symbol(name), value]) => {
                    let Value::Closure(closure) = self.eval(value.clone(), &env)? else {
                        return Err(MalError::msg("defmacro!: expected a function"));
                    };
                    let mac = Value::Closure(Rc::new(Closure {
                        is_macro: true,
                        ..Closure::clone(&closure)
                    }));
                    env.set_shared(name, mac.clone());
                    return Ok(mac);
                }
                (Some("let*"), [bindings, body]) => {
                    let bindings = bindings
                        .as_seq()
                        .ok_or_else(|| MalError::msg("let*: bindings must be a list or vector"))?;
                    let inner = env.child();
                    for pair in bindings.chunks(2) {
                        let [Value::Symbol(name), value] = pair else {
                            return Err(MalError::msg("let*: expected symbol/value pairs"));
                        };
                        let value = self.eval(value.clone(), &inner)?;
                        inner.set_shared(name, value);
                    }
                    env = inner;
                    ast = body.clone();
                }
                (Some("do"), forms) => {
                    let Some((last, init)) = forms.split_last() else {
                        return Ok(Value::Nil);
                    };
                    for form in init {
                        self.eval(form.clone(), &env)?;
                    }
                    ast = last.clone();
                }
                (Some("if"), [cond, then, otherwise @ ..]) if otherwise.len() <= 1 => {
                    ast = if self.eval(cond.clone(), &env)?.is_truthy() {
                        then.clone()
                    } else {
                        otherwise.first().cloned().unwrap_or_default()
                    };
                }
                (Some("fn*"), [params, body]) => return self.closure(params, body, &env),
                (Some("quote"), [form]) => return Ok(form.clone()),
                (Some("quasiquote"), [form]) => ast = quasiquote(form),
                (Some("try*"), [body]) => ast = body.clone(),
                (Some("try*"), [body, handler]) => {
                    let Some([Value::Symbol(catch), Value::Symbol(name), handler]) =
                        handler.as_seq().map(<[Value]>::as_ref)
                    else {
                        return Err(MalError::msg("try*: expected (catch* symbol form)"));
                    };
                    if catch.as_ref() != "catch*" {
                        return Err(MalError::msg("try*: expected (catch* symbol form)"));
                    }
                    match self.eval(body.clone(), &env) {
                        Ok(value) => return Ok(value),
                        Err(error) => {
                            let inner = env.child();
                            inner.set_shared(name, error.into_value());
                            env = inner;
                            ast = handler.clone();
                        }
                    }
                }
                (
                    Some(
                        name @ ("def!" | "defmacro!" | "let*" | "if" | "fn*" | "quote"
                        | "quasiquote" | "try*"),
                    ),
                    _,
                ) => return Err(MalError::msg(format!("{name}: malformed special form"))),
                _ => {
                    let f = self.eval(items[0].clone(), &env)?;
                    if let Value::Closure(c) = &f {
                        if c.is_macro {
                            ast = c.call(&items[1..])?;
                            continue;
                        }
                    }
                    let args = items[1..]
                        .iter()
                        .map(|arg| self.eval(arg.clone(), &env))
                        .collect::<Result<Vec<_>>>()?;
                    match f {
                        // Tail call: evaluate the body here instead of recursing.
                        Value::Closure(c) => {
                            env = bind::<E, G, O>(&c, &args)?.0;
                            ast = c.body.clone();
                        }
                        other => return other.apply(&args),
                    }
                }
            }
        }
    }

    /// `(fn* [a b & rest] body)`.
    fn closure(&self, params: &Value, body: &Value, env: &E) -> Result<Value> {
        let names = params
            .as_seq()
            .ok_or_else(|| MalError::msg("fn*: parameters must be a list or vector"))?
            .iter()
            .map(|p| match p {
                Value::Symbol(name) => Ok(Rc::clone(name)),
                other => Err(MalError::msg(format!(
                    "fn*: parameter must be a symbol, not {}",
                    other.type_name()
                ))),
            })
            .collect::<Result<Vec<_>>>()?;
        let (params, rest) = match names.iter().position(|n| n.as_ref() == "&") {
            Some(i) if i + 2 == names.len() => (names[..i].into(), Some(Rc::clone(&names[i + 1]))),
            Some(_) => return Err(MalError::msg("fn*: expected exactly one parameter after &")),
            None => (names.into(), None),
        };
        Ok(Value::Closure(Rc::new(Closure {
            params,
            rest,
            body: body.clone(),
            env: Rc::new(Captured {
                env: env.clone(),
                evaluator: self.clone(),
            }) as Rc<dyn Any>,
            apply: apply::<E, G, O>,
            is_macro: false,
            meta: None,
        })))
    }
}

/// The environment a call to `closure` with `args` runs its body in, and the
/// evaluator that created the closure.
fn bind<'a, E, G, O>(closure: &'a Closure, args: &[Value]) -> Result<(E, &'a StdEvaluator<E, G, O>)>
where
    E: Env<Value = Value> + 'static,
    G: 'static,
    O: 'static,
{
    let captured = closure
        .env
        .downcast_ref::<Captured<E, G, O>>()
        .ok_or_else(|| MalError::msg("closure was created by a different evaluator"))?;
    let arity_ok = match closure.rest {
        Some(_) => args.len() >= closure.params.len(),
        None => args.len() == closure.params.len(),
    };
    if !arity_ok {
        return Err(MalError::msg(format!(
            "wrong number of arguments: expected {}{}, got {}",
            closure.params.len(),
            if closure.rest.is_some() {
                " or more"
            } else {
                ""
            },
            args.len()
        )));
    }
    let env = captured.env.child();
    for (name, value) in closure.params.iter().zip(args) {
        env.set_shared(name, value.clone());
    }
    if let Some(rest) = &closure.rest {
        env.set_shared(rest, Value::list(args[closure.params.len()..].to_vec()));
    }
    Ok((env, &captured.evaluator))
}

/// How the core namespace calls a closure (`apply`, `map`, `swap!`) and
/// how macros are expanded.
fn apply<E, G, O>(closure: &Closure, args: &[Value]) -> Result<Value>
where
    E: Env<Value = Value> + 'static,
    G: StackGuard + 'static,
    O: Observer<E> + 'static,
{
    let (env, evaluator) = bind::<E, G, O>(closure, args)?;
    evaluator.eval(closure.body.clone(), &env)
}

/// Expand a quasiquoted form into the `cons`/`concat`/`vec`/`quote` calls
/// that build it.
fn quasiquote(ast: &Value) -> Value {
    match ast {
        Value::List(items, _) => match items.as_slice() {
            [Value::Symbol(s), form] if s.as_ref() == "unquote" => form.clone(),
            _ => quasiquote_seq(items),
        },
        Value::Vector(items, _) => Value::list(vec![Value::symbol("vec"), quasiquote_seq(items)]),
        Value::Symbol(_) | Value::Map(..) => Value::wrap("quote", ast.clone()),
        _ => ast.clone(),
    }
}

fn quasiquote_seq(items: &[Value]) -> Value {
    items
        .iter()
        .rev()
        .fold(Value::list(Vec::new()), |acc, item| {
            if let Value::List(inner, _) = item {
                if let [Value::Symbol(s), form] = inner.as_slice() {
                    if s.as_ref() == "splice-unquote" {
                        return Value::list(vec![Value::symbol("concat"), form.clone(), acc]);
                    }
                }
            }
            Value::list(vec![Value::symbol("cons"), quasiquote(item), acc])
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_parts::DepthLimit;
    use std::cell::RefCell;
    use std::collections::HashMap;

    type Scope = (RefCell<HashMap<String, Value>>, Option<TestEnv>);

    /// A minimal environment so the evaluator is tested on its own.
    #[derive(Clone, Default)]
    struct TestEnv(Rc<Scope>);

    impl Env for TestEnv {
        type Value = Value;
        fn child(&self) -> Self {
            Self(Rc::new((RefCell::default(), Some(self.clone()))))
        }
        fn set(&self, symbol: &str, value: Value) {
            self.0.0.borrow_mut().insert(symbol.to_owned(), value);
        }
        fn get(&self, symbol: &str) -> Option<Value> {
            match self.0.0.borrow().get(symbol) {
                Some(v) => Some(v.clone()),
                None => self.0.1.as_ref()?.get(symbol),
            }
        }
    }

    fn eval(ast: Value, env: &TestEnv) -> Result<Value> {
        StdEvaluator::new().eval(ast, env)
    }

    fn sym(s: &str) -> Value {
        Value::symbol(s)
    }

    fn list(items: impl Into<Vec<Value>>) -> Value {
        Value::list(items.into())
    }

    fn env() -> TestEnv {
        let env = TestEnv::default();
        env.set(
            "+",
            Value::builtin("+", |a| match a {
                [Value::Int(x), Value::Int(y)] => Ok(Value::Int(x + y)),
                _ => Err(MalError::msg("+")),
            }),
        );
        env.set(
            "-",
            Value::builtin("-", |a| match a {
                [Value::Int(x), Value::Int(y)] => Ok(Value::Int(x - y)),
                _ => Err(MalError::msg("-")),
            }),
        );
        env.set(
            "=",
            Value::builtin("=", |a| match a {
                [x, y] => Ok(Value::Bool(x == y)),
                _ => Err(MalError::msg("=")),
            }),
        );
        env
    }

    #[test]
    fn evaluates_through_the_trait() {
        let env = env();
        let ev = StdEvaluator::<TestEnv>::new();
        let ast = list([sym("+"), 1.into(), 2.into()]);
        assert_eq!(ev.eval(ast, &env).unwrap(), Value::Int(3));
        let err = ev.eval(sym("nope"), &env).unwrap_err();
        assert_eq!(err.to_string(), "'nope' not found");
    }

    #[test]
    fn tail_calls_do_not_grow_the_stack() {
        // (def! count-down (fn* (n) (if (= n 0) 0 (count-down (- n 1)))))
        let env = env();
        let body = list([
            sym("if"),
            list([sym("="), sym("n"), 0.into()]),
            0.into(),
            list([sym("count-down"), list([sym("-"), sym("n"), 1.into()])]),
        ]);
        let def = list([
            sym("def!"),
            sym("count-down"),
            list([sym("fn*"), list([sym("n")]), body]),
        ]);
        eval(def, &env).unwrap();
        let call = list([sym("count-down"), 100_000.into()]);
        assert_eq!(eval(call, &env).unwrap(), Value::Int(0));
    }

    #[test]
    fn closures_apply_from_outside_and_catch_errors() {
        let env = env();
        let f = eval(
            list([
                sym("fn*"),
                Value::vector(vec![sym("a"), sym("&"), sym("more")]),
                sym("more"),
            ]),
            &env,
        )
        .unwrap();
        assert_eq!(
            f.apply(&[1.into(), 2.into(), 3.into()]).unwrap(),
            list([2.into(), 3.into()])
        );
        let caught = list([
            sym("try*"),
            sym("undefined"),
            list([sym("catch*"), sym("e"), sym("e")]),
        ]);
        assert_eq!(
            eval(caught, &env).unwrap(),
            Value::string("'undefined' not found")
        );
    }

    #[test]
    fn quasiquote_expands_to_constructors() {
        // `(1 ~a ~@b) with a = 2, b = (3 4)
        let env = env();
        env.set("a", 2.into());
        env.set("b", list([3.into(), 4.into()]));
        env.set(
            "cons",
            Value::builtin("cons", |a| match a {
                [x, Value::List(xs, _)] => {
                    let mut v = vec![x.clone()];
                    v.extend_from_slice(xs);
                    Ok(Value::list(v))
                }
                _ => Err(MalError::msg("cons")),
            }),
        );
        env.set(
            "concat",
            Value::builtin("concat", |a| {
                Ok(Value::list(
                    a.iter()
                        .flat_map(|x| x.as_seq().unwrap_or_default().to_vec())
                        .collect(),
                ))
            }),
        );
        let form = list([
            1.into(),
            Value::wrap("unquote", sym("a")),
            Value::wrap("splice-unquote", sym("b")),
        ]);
        let result = eval(Value::wrap("quasiquote", form), &env).unwrap();
        assert_eq!(result, list([1.into(), 2.into(), 3.into(), 4.into()]));
    }
    /// `(def! nest (fn* (n) (if (= n 0) 0 (+ 1 (nest (- n 1))))))`
    fn define_nest<G, O>(ev: &StdEvaluator<TestEnv, G, O>, env: &TestEnv)
    where
        G: StackGuard + 'static,
        O: Observer<TestEnv> + 'static,
    {
        let call = list([sym("nest"), list([sym("-"), sym("n"), 1.into()])]);
        let body = list([
            sym("if"),
            list([sym("="), sym("n"), 0.into()]),
            0.into(),
            list([sym("+"), 1.into(), call]),
        ]);
        let f = list([sym("fn*"), list([sym("n")]), body]);
        ev.eval(list([sym("def!"), sym("nest"), f]), env).unwrap();
    }

    #[test]
    fn a_guard_wraps_recursion_from_inside_and_outside() {
        let env = env();
        let ev = StdEvaluator::with_parts(DepthLimit::new(100), NoObserver);
        define_nest(&ev, &env);
        let nest = |n: i64| list([sym("nest"), n.into()]);
        assert_eq!(ev.eval(nest(20), &env).unwrap(), Value::Int(20));
        let err = ev.eval(nest(1_000), &env).unwrap_err();
        assert!(err.to_string().contains("deeper than 100"), "{err}");
        // The core namespace calls closures through `Value::apply`, which has
        // to find the same guard.
        let f = env.get("nest").unwrap();
        assert!(f.apply(&[1_000.into()]).is_err());
        assert_eq!(f.apply(&[20.into()]).unwrap(), Value::Int(20));
    }

    #[test]
    fn an_observer_sees_every_step() {
        #[derive(Clone, Default)]
        struct Count(Rc<std::cell::Cell<usize>>);
        impl Observer<TestEnv> for Count {
            fn on_eval(&self, _ast: &Value, _env: &TestEnv) {
                self.0.set(self.0.get() + 1);
            }
        }
        let env = env();
        let count = Count::default();
        let ev = StdEvaluator::with_parts(NoGuard, count.clone());
        // The `if`, its condition, and the branch it loops to.
        let form = list([sym("if"), true.into(), 7.into()]);
        assert_eq!(ev.eval(form, &env).unwrap(), Value::Int(7));
        assert_eq!(count.0.get(), 3);
    }
}
