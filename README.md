# Make-a-Lisp in Rust: a rosetta comparison

Compare Rust crates by making each of them do the same job inside a Lisp
interpreter.

[Make-a-Lisp][mal] (mal) describes a small Lisp as a ladder of eleven steps
and a handful of components: a **reader**, a **printer**, an **environment**,
an **evaluator**, a **core** namespace and a **REPL**. Each component is a
job that several Rust crates can do, so each one becomes a comparison in the
spirit of [rosetta-rs]: the same task, implemented once per crate, measured
the same way, with the results in a table.

This repository holds the shared traits, the runner, the comparison
implementations and the published results.

> **Status:** 12 readers, 6 printers, 13 environments, the `std` evaluator
> and core namespace, and 4 line editors, each checked against the upstream
> mal test suite. Every row is benchmarked except the line editors (not
> timed) and `lexpr` (cannot read the corpus).
> Components can also be taken apart into 13 [parts] (48 implementations, 13
> of them new crates), each timed on its own, and any combination of rows and
> parts runs in any build. Where the traits forced crates away from their
> idioms, and what has been refined since, is recorded in
> [Trait notes][trait-notes].

## Layout

| Path | What it is |
|------|------------|
| [`crates/mal-traits`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/crates/mal-traits) | The component traits every implementation is written against. No dependencies. |
| [`crates/mal-types`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/crates/mal-types) | The shared `Rc`-based `Value` and `MalError` that rows of different components agree on. No dependencies. |
| [`crates/mal-parts`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/crates/mal-parts) | Reader, printer and environment assembled from [parts], and the part implementations that need no crate. No third-party dependencies. |
| [`crates/mal-testkit`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/crates/mal-testkit) | Unit checks every reader, printer and environment row and every part runs (dev-dependency only). |
| [`crates/mal`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/crates/mal) | The `mal` binary: a stepA interpreter assembled from rows, `--<component> <name>` to swap one in, and `mal --list`. Its `src/stack.rs` is the single list of rows (what gets selected, listed and benchmarked, and how rows combine into stacks), and `tests/conformance.rs` runs the mal test suite against every row. |
| [`crates/mal-bench`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/crates/mal-bench) | The benchmark harness: fixed workloads and one generic benchmark per component trait, run by [Criterion], an allocation counter or an instruction counter. |
| [`xtask/`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/xtask) | `cargo xtask bench` and `cargo xtask measure` record a run under `runs/`; `cargo xtask report` renders the newest runs into the results, scorecards and explorer pages. |
| [`comparisons/`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/comparisons) | One crate per `<component>/<crate>` pair. Each exports an `Implementation` record and depends only on `mal-traits`, `mal-types` and the crate it compares. |
| [`docs/`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/docs) | The [mdBook] behind the documentation site: methodology, per-component pages, results. |
| [`oranda.json`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/blob/main/oranda.json) | [oranda] configuration for the site, built and published from `main` by `.github/workflows/web.yml`. |
| [`runs/`](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/tree/main/runs) | One `results.json` per recorded benchmark run (host, toolchain, commit, statistics), committed so results are reproducible. |

## Components

Each table lists the crates compared for one component. The `std` row is the
dependency-free baseline everything else is compared against; *step reached*
is checked by `cargo test` against the upstream mal test suite. Timings are
on the [results page][results]; the component pages on the documentation
site have the candidates not yet implemented.

### Reader (`comparisons/reader/`)

| crate | parser type | action code | integration | step reached | version |
|-------|-------------|-------------|-------------|--------------|---------|
| std     | hand-written recursive descent | in source | library | stepA_mal | - |
| nom     | combinators | in source | library | stepA_mal | 8.0.0 |
| winnow  | combinators | in source | library | stepA_mal | 1.0.5 |
| chumsky | combinators | in source | library | stepA_mal | 0.13.0 |
| pest    | PEG | external grammar | proc macro (file) | stepA_mal | 2.9.5 |
| peg     | PEG | in grammar | proc macro (block) | stepA_mal | 0.8.6 |
| lalrpop | LR(1) | in grammar | build script | stepA_mal | 0.22.2 |
| logos   | lexer + hand-written descent | in source | proc macro | stepA_mal | 0.16.1 |
| regex   | tokeniser (the guide's approach) | in source | library | stepA_mal | 1.13.1 |
| stacker | the `std` parser on a growable stack | in source | library | stepA_mal | 0.1.25 |
| combine | LL(1) combinators | in source | library | stepA_mal | 4.6.9 |
| lexpr   | ready-made S-expression parser + conversion | none (options) | library | step0_repl | 0.2.7 |

### Printer (`comparisons/printer/`)

| crate | approach | step reached | version |
|-------|----------|--------------|---------|
| std    | `fmt::Write` | stepA_mal | - |
| itoa   | integers through `itoa::Buffer` | stepA_mal | 1.0.18 |
| memchr | escaping by runs between `memchr3` hits | stepA_mal | 2.8.3 |
| ufmt   | integers through `ufmt` instead of `core::fmt` | stepA_mal | 0.2.0 |
| pretty | Wadler-style document, unbounded width | stepA_mal | 0.12.5 |
| lexical | integers through `lexical-write-integer` | stepA_mal | 1.0.6 |

### Env (`comparisons/env/`)

| crate | structure | sharing | step reached | version |
|-------|-----------|---------|--------------|---------|
| std        | `HashMap` (SipHash) | `Rc<RefCell<_>>` | stepA_mal | - |
| hashbrown  | SwissTable `HashMap` (foldhash) | `Rc<RefCell<_>>` | stepA_mal | 0.17.1 |
| indexmap   | insertion-ordered map | `Rc<RefCell<_>>` | stepA_mal | 2.14.2 |
| rustc-hash | `HashMap` with FxHasher | `Rc<RefCell<_>>` | stepA_mal | 2.1.3 |
| ahash      | `HashMap` with aHash | `Rc<RefCell<_>>` | stepA_mal | 0.8.12 |
| foldhash   | `HashMap` with foldhash | `Rc<RefCell<_>>` | stepA_mal | 0.2.0 |
| imbl       | persistent HAMT | `Rc<RefCell<_>>` | stepA_mal | 7.0.2 |
| rpds       | persistent `HashTrieMap` | `Rc<RefCell<_>>` | stepA_mal | 1.2.1 |
| fnv        | `HashMap` with FNV-1a | `Rc<RefCell<_>>` | stepA_mal | 1.0.7 |
| smallvec   | linear scan, 8 pairs inline | `Rc<RefCell<_>>` | stepA_mal | 1.16.5 |
| lasso      | interned symbols, `HashMap<Spur, V>` | `Rc<RefCell<_>>` | stepA_mal | 0.7.3 |
| slotmap    | all scopes in one arena | arena key + refcount | stepA_mal | 1.1.1 |
| rapidhash  | `HashMap` with rapidhash (`GlobalState`) | `Rc<RefCell<_>>` | stepA_mal | 4.5.1 |

### Evaluator (`comparisons/eval/`)

| crate | value representation | memory management | step reached | version |
|-------|----------------------|-------------------|--------------|---------|
| echo  | none                 | none              | step0_repl   | -       |
| std   | `Rc` value enum      | reference counting | stepA_mal   | -       |

### Core (`comparisons/core/`)

| crate | provides | step reached | version |
|-------|----------|--------------|---------|
| std   | checked `i64`, strings, vectors, all stepA built-ins | stepA_mal | - |

### Line editor (`comparisons/line-editor/`)

| crate | editing | history | step reached | version |
|-------|---------|---------|--------------|---------|
| std       | none    | none    | stepA_mal    | -       |
| rustyline | Emacs/vi keymaps | in-memory | stepA_mal | 17.0.2 |
| reedline  | Emacs keymap | built-in | stepA_mal (piped: `std::io` fallback) | 0.49.0 |
| dialoguer | basic | caller-owned | stepA_mal (piped: `std::io` fallback) | 0.12.0 |

### Parts

Below the components are thirteen [parts]: the jobs *inside* a component,
such as the lexer, the hasher or the clock, each with its own small trait and
swappable on its own. Crates that do only one of them live in
`comparisons/<part>/`.

| component | parts |
|-----------|-------|
| reader  | `lexer` (std, logos, regex), `diagnostics` (std, caret, ariadne, codespan-reporting, annotate-snippets) |
| printer | `int-format` (std, itoa, lexical, ufmt, numtoa), `escape` (std, memchr, aho-corasick) |
| env     | `symbols` (std, rc-str, lasso, string-interner), `scope-map` (std, btree, hashbrown, indexmap, imbl, rpds, smallvec, litemap), `hasher` (std, rustc-hash, ahash, foldhash, fnv, rapidhash, xxhash-rust) |
| eval    | `stack-guard` (std, limit, stacker), `observer` (std, debug-eval) |
| core    | `clock` (std, jiff, quanta), `files` (std, fs-err), `segmenter` (std, unicode-segmentation), `console` (std) |

## Results

Every implementation is timed with Criterion on the same fixed workloads.
`cargo xtask bench` records a run as `runs/<id>/results.json`, and the
[results page][results] on the documentation site is generated from the
newest runs (components, parts and [stacks]) together with the implementation registry, so it always shows
every registered row, measured or not. Above each table, charts drawn from
the same numbers show each implementation's time relative to `std`, overall
and per workload. CI fails if the page is stale. See the
[benchmarking page][benchmarking] for the mechanics.

Run time is one metric of about twenty. `cargo xtask measure` records the
others for every row and part, each swapped in alone: allocations, peak heap,
instructions, scaling with input size, start-up, memory, nesting limits,
binary size, build time, dependencies, `unsafe` and more
([what and how][metrics]). The [scorecards][scorecards] show them side by
side, and the [explorer][explorer] compares the crates you pick on all axes
at once. [Combinations][combinations] shows the same for whole interpreters: every
combination of reader, printer and environment, and where the parts of one
component affect each other.

## Running

```bash
cargo run -p mal                      # start the REPL (all std rows)
cargo run -p mal -- --reader nom      # the same with one row swapped in
cargo run -p mal -- --reader nom --env rapidhash    # any combination
cargo run -p mal -- --hasher ahash --diagnostics ariadne   # parts of a component too
cargo run -p mal -- --list            # list the implementations available to compare
cargo test --workspace                # includes the mal test suite for every row
cargo xtask bench                     # benchmark, record under runs/, regenerate docs/src/results.md
cargo xtask bench --parts             # benchmark the parts inside the components
cargo xtask bench --stacks 'reader=* env=*'   # benchmark whole interpreters built from combinations of rows
cargo xtask measure all               # every other metric; see the metrics page for the tools it needs
cargo xtask report --check            # verify the generated pages match the newest runs
```

To preview the documentation site locally, install [oranda] and run
`oranda dev` in the repository root.

## Contributing

See [CONTRIBUTING.md](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/blob/main/CONTRIBUTING.md) for how to add a crate to a
comparison.

## License

Licensed under the [Mozilla Public License 2.0](https://github.com/AJayClauGermany/make-a-lisp-in-rust-rosetta/blob/main/LICENSE).

[mal]: https://github.com/kanaka/mal
[rosetta-rs]: https://github.com/rosetta-rs
[mdBook]: https://rust-lang.github.io/mdBook/
[oranda]: https://github.com/axodotdev/oranda
[Criterion]: https://github.com/bheisler/criterion.rs
[site]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/
[results]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/book/results.html
[parts]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/book/parts.html
[stacks]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/book/stacks.html
[benchmarking]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/book/benchmarking.html
[metrics]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/book/metrics.html
[scorecards]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/book/scorecards.html
[explorer]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/book/explorer.html
[combinations]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/book/combinations.html
[trait-notes]: https://ajayclaugermany.github.io/make-a-lisp-in-rust-rosetta/book/trait-notes.html
