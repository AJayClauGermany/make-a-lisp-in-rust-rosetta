# Changelog

All notable changes to this project are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- `cargo xtask measure --stacks SPEC` records allocations, instructions, size,
  dependencies, `unsafe`, process behaviour and build times of combinations,
  and the `matrix-parts` feature makes every combination of the parts inside
  a component available to benchmarks. A generated combinations page shows
  what was measured, which rows and parts affect each other, and whether the
  best stack is the best of each. What a combination is predicted to cost is now
  a sum of costs and no longer a product of ratios.
- Runs of all 1,176 combinations of rows and all 245 of parts inside one
  component: time, allocations and instructions; and of every pair of rows and
  every combination of parts: size, dependencies, `unsafe`, test-suite time,
  start-up, memory and nesting. `docs/src/stacks.md` sums up what they show.
- `cargo xtask bench --rounds N` goes through all benchmarks N times and keeps
  the lower quartile of each, for machines that are not quiet.
- `cargo xtask measure` records twenty metrics beside run time for every row
  and part, each swapped in alone: allocations and peak heap (dhat),
  instructions and simulated cache misses (callgrind), scaling with input
  size, test-suite time, start-up, resident memory, nesting limits, binary
  size, LLVM IR, build and rebuild time, dependencies, build scripts, `unsafe`
  (cargo-geiger), adapter code, minimum Rust version, licences and downloads.
  Size and process metrics come from a generated interpreter per
  implementation. See `docs/src/metrics.md`.
- Two generated pages: the scorecards, one heatmap of all metrics per component
  and part, and the explorer, where implementations are switched on and off
  and compared on a radar chart, in bars per metric, over input size and in a
  table.
- Parts: thirteen separable jobs below the components (lexer, diagnostics,
  int-format, escape, symbols, scope-map, hasher, stack-guard, observer,
  clock, files, segmenter, console), one small trait each in
  `mal_traits::parts`, chosen with `--<part> <name>`. `mal-parts` has the
  `parts` reader, printer and environment rows they plug into and every
  implementation that needs no crate; 17 existing rows also export the part
  their crate does, and 13 new crates under `comparisons/<part>/` add numtoa,
  aho-corasick, string-interner, litemap, xxhash-rust, stacker, jiff, quanta,
  fs-err, unicode-segmentation, ariadne, codespan-reporting and
  annotate-snippets. See `docs/src/parts.md`.
- Any combination of rows and parts runs in every build: `mal_traits::erased`
  hides a component behind its trait, and `mal::dynamic` is one interpreter
  over those. The `matrix` feature is only needed to benchmark combinations.
- Stack specs name parts too, and `parts` and `pairwise` are new sets;
  `tests/stacks.rs` runs both, comparing console output as well.
- `cargo xtask bench --parts` times every part inside its component, and what
  hiding a stack behind trait objects costs; the results page has a section
  for them. Stack specs can be joined with `+`.
- `mal --multiline`, `DEBUG-EVAL` (`--observer debug-eval`), and a catchable
  recursion limit (`--stack-guard limit`).

- Stacks: any combination of reader, printer, env, eval and core rows as
  one monomorphised interpreter. `mal_traits::Row` attaches each row's
  `Implementation` to its type; `crates/mal/src/stack.rs` is now the single
  list of rows (registry, `mal` flags and component benchmarks all derive
  from it); the `matrix` feature compiles every combination; a `stacks`
  bench target and `cargo xtask bench --stacks SPEC` time whole stacks; the
  results page reports each combination's interaction (measured over the
  product of its single-row ratios); `tests/stacks.rs` checks every stack
  prints what `std` prints; `MAL_CONFORMANCE_STACKS` runs the mal suite on
  stacks. See `docs/src/stacks.md`, which also lists cross-component
  candidate crates.
- Environment row `rapidhash`.
- Comparison rows, each verified against the mal test suite and
  benchmarked: readers (std, nom, winnow, chumsky, pest, peg, lalrpop,
  logos, regex), printers (std, itoa, memchr, ufmt), environments (std,
  hashbrown, indexmap, rustc-hash, ahash, foldhash, imbl, rpds), the `std`
  evaluator and core namespace (stepA), and line editors (rustyline,
  reedline).
- `mal-types`, the shared `Rc`-based value type rows agree on, and
  `mal-testkit`, the unit checks every reader, printer and env row runs.
- The `mal` binary is a stepA interpreter assembled from rows, with
  `--<component> <name>` to swap one row in and `--read-print` for step1.
- Conformance tests: the upstream mal test suite (vendored) run against
  every row, checking each reaches exactly its claimed step; a test that
  `CrateRef` versions match `Cargo.lock`; a test that every reader agrees
  with `std` on the benchmark corpus.
- `mal_bench::corpus::PROGRAMS`, evaluation workloads; environment rows are
  also timed running them on the `std` evaluator.
- [Trait notes](docs/src/trait-notes.md): where the traits forced rows away
  from their crates' idioms, and the refinements proposed.
- Charts on the results page, generated by `cargo xtask report` from the
  same numbers as the tables: per component, each implementation's
  geometric-mean time relative to `std`, and a heatmap of that ratio per
  workload. Inline SVG that follows the site theme, no JavaScript.

- Cargo workspace with `mal-traits` (component traits, step and component
  vocabulary, `Implementation` metadata, REPL driver) and `mal` (the REPL
  binary with a dependency-free step0 baseline and `--list`).
- Documentation site scaffold: mdBook under `docs/` and oranda configuration.
- CI: format, clippy, test, docs, `cargo deny`, and the oranda site build.
- Benchmarking: `mal-bench` (fixed workloads and one generic Criterion
  benchmark per component trait), bench lists in `crates/mal/benches/`
  that visit every row in `crates/mal/src/stack.rs`, and `cargo xtask bench
  | report | compare` to record runs as `runs/<id>/results.json` and
  generate `docs/src/results.md` from the newest component run and the
  newest stack run. CI checks the page is current
  and runs the benchmarks once as a smoke test. First run recorded for the
  `echo` baseline.
- `Component::title()` for headings; `mal` now also exposes its baselines
  and registry as a library for the benchmarks.

### Changed

- `run_repl` accepts unsized interpreters (`Box<dyn Interpreter>`).
- `mal` with no arguments now starts the stepA interpreter rather than the
  step0 echo; `--eval echo` runs the echo.
