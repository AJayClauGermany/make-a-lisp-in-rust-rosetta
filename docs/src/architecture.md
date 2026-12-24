# Architecture

The workspace has a handful of permanent crates and a growing set of
comparison crates.

```text
crates/mal-traits      traits, Component/Step vocabulary, Implementation metadata, run_repl
crates/mal-types       the shared Rc-based Value and MalError rows agree on
crates/mal-parts       components assembled from parts, and every part that needs no crate
crates/mal-testkit     unit checks every reader, printer and env row and every part runs (dev-only)
crates/mal             the stepA binary assembled from rows; stack.rs, the single list
                       of rows and how any combination of them is built; run-time row
                       selection; the registry; benches/ (components, parts, stacks,
                       scaling, allocations, instructions);
                       tests/conformance.rs, the mal test suite; tests/stacks.rs
crates/mal-bench       the benchmark harness: fixed workloads, one bench per trait
comparisons/<c>/<x>    one crate per component/crate pair: mal-traits, mal-types and the crate
comparisons/<p>/<x>    the same for a crate that only does one part of a component
xtask                  cargo xtask bench | measure | report | compare: runs/ in, the results,
                       scorecards and explorer pages out
runs/<id>/             one results.json per recorded run
```

## `mal-traits`

Has no dependencies and contains no implementations. It defines one trait per
component, each generic over the value type through an associated type so
that value representation is itself something a row can vary:

| trait | mal module | job |
|-------|------------|-----|
| `Reader` | `reader` | `read_str`: text to a value, or `Empty` for blank input; errors say whether input ran out and where (`ReaderError`) |
| `Printer` | `printer` | `pr_str`: value to text, readably or not |
| `Env` | `env` | scoped bindings: `child`, `set`, `get` |
| `Evaluator` | `stepN` `EVAL` | evaluate a form in an environment |
| `CoreNamespace` | `core` | install the built-ins into an environment |
| `LineEditor` | REPL input | read one line, optional history |
| `Interpreter` | `rep` | read, eval, print one line |

Two more levels hang off these traits:

- `parts` splits each component into the jobs inside it (13 so far), one small
  trait each: see [Parts](parts.md).
- `erased` hides a component's implementation behind its trait (`DynReader`,
  `DynPrinter`, `DynEnv`, `DynEvaluator`). Those types implement the same
  traits, so code generic over components runs any of them without being
  compiled for each.

Alongside the traits:

- `Component` and `Step` enumerate the comparison axes. `Component::slug()`
  is the directory name under `comparisons/`; `Step::name()` is the mal test
  file name.
- `Implementation` and `CrateRef` describe a table row: the crates used with
  exact versions, the highest step reached and one line of notes. Every
  comparison crate exports one `Implementation` constant so the tables are
  generated from the code rather than maintained by hand, and implements
  `Row` to attach it to its type, so generic code knows which rows it was
  instantiated with.
- `Part`, `PartImplementation` and `part_row!` do the same for parts.
- `run_repl` is the one shared piece of behaviour: the loop that reads a
  line, calls `Interpreter::rep`, prints the result or `Error: ...`, and
  stops at end of input. All interpreters share it so the measurements stay
  about the components. `run_repl_multiline` is the same loop, reading on
  while `Interpreter::is_incomplete`.

## `mal-types`

The traits leave the value type to each implementation, but a reader row
can only feed a printer row, and the rows of one component can only be
benchmarked on the same fixtures, if they agree on one. `mal-types` is that
agreement: an `Rc`-based `Value` enum, `MalError`, mal equality, metadata and
`Value::apply`, which lets the core namespace call closures without knowing
the evaluator's environment type (closures store their environment
type-erased). It has no dependencies. Evaluator rows that compare a
different representation cannot use it; see [Trait notes](trait-notes.md).

## `mal-parts`

The other half of the split into parts: a reader, printer and environment that
are only the glue between them (the rows called `parts`), and each part's
implementations that need nothing but the standard library. No third-party
dependencies.

## `mal`

The binary, plus the library the binary, the benchmarks and the tests
share. It parses its flags by hand so argument parsing adds nothing to the
size and build-time columns, ships the binary-level baselines (`StdinLineEditor`,
`EchoInterpreter`), and keeps the registry that `mal --list` and the report
generator read.

- `interpreter::Mal` is the guide's `rep`: a reader, the evaluator and a
  printer around a top-level environment with the core namespace, the
  `eval` built-in, `*ARGV*`, `*host-language*` and the mal prelude (`not`,
  `load-file`, `cond`). `ReadPrint` is step1: read and print only.
- `stack` is the single list of reader, printer, env, eval and core rows,
  and turns a choice of row names into the row types through a visitor
  (`StackVisitor`), so a whole interpreter of any combination of rows is
  one monomorphised type. By default only the stacks with at most one
  non-`std` row are compiled, so the number of interpreter copies grows
  with the number of rows; the `matrix` feature compiles every
  combination, and `matrix-parts` every combination of the parts inside a
  component. See [Stacks](stacks.md).
- `parts` is the same list for part implementations, and `dynamic` puts any
  choice of rows and parts together behind trait objects: one interpreter
  type for every stack.
- `pairwise` picks a few hundred stacks in which every two implementations
  meet, which is what the tests run.
- `select` builds an interpreter from names, through `stack` if it has a
  compiled copy and `dynamic` if not: `mal --reader nom --hasher ahash` runs
  the `nom` reader and an `ahash` environment with `std` everywhere else.
  `--line-editor` is chosen separately, and `--read-print` composes with
  any reader or printer.
- `tests/conformance.rs` runs the vendored mal test suite (`tests/mal/`)
  against every registered row through the binary and fails if a row does
  not reach exactly the step it claims. `step0_repl` runs only for the echo
  evaluator and `step1_read_print` in `--read-print` mode, because those
  files test the shape of their own step.

Comparison crates are timed from here too: `benches/components.rs` runs
the matching harness function for every row in the `stack` lists, and
`benches/stacks.rs` times whole stacks. `benches/suite/` is the list of
workloads that the timings share with `allocations.rs` and
`instructions.rs`, which count instead. Criterion, dhat,
`mal-bench` and the test dependencies are dev-dependencies only, so they
never reach the binary.

## `mal-bench` and `xtask`

`mal-bench` holds the fixed workloads (`corpus`) and one generic Criterion
benchmark per component trait, each recording under the group
`<component>/<implementation>` so results can be joined back to the registry.
The benchmarks are generic over `mal_bench::Harness`, so the same workloads
can be timed by Criterion or counted. `xtask` is the runner: `cargo xtask
bench` records timings as `runs/<id>/results.json`, `cargo xtask measure`
records [every other metric](metrics.md) in the same format, `cargo xtask
report` renders the newest runs and the registry into the results, scorecards
and explorer pages, and `cargo xtask compare` diffs two runs. Their third-party dependencies (Criterion, serde) never reach the
`mal` binary. See [Benchmarking](benchmarking.md).

## Comparison crates

Each depends on `mal-traits`, `mal-types` and the crate under test,
implements one trait, and exports its `Implementation`. See
[Contributing](contributing.md).
