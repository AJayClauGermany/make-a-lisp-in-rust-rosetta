# Methodology

The method follows the rosetta-rs repositories such as
[parse-rosetta-rs](https://github.com/rosetta-rs/parse-rosetta-rs) and
[argparse-rosetta-rs](https://github.com/rosetta-rs/argparse-rosetta-rs).

## One task, many crates

Each component of the interpreter is a task with a fixed interface, defined
as a trait in `mal-traits`. A comparison row is a crate implementing that
trait, in its own package under `comparisons/<component>/<crate>/`, depending
on nothing but `mal-traits` and the crate(s) being compared.

Implementations are written the way a user of that crate would write them,
not tuned for the benchmark. The question each row answers is "what is it
like to do this job with this crate", not "how fast can this crate be made
to go".

## The baseline

Every component has a `std` row: the smallest implementation using only the
standard library. It is the `null` row of the rosetta tables and the zero
point for the overhead columns.

The `mal` binary links every row, so that the conformance tests and `mal
--reader nom` can select any of them at run time. Its size and start-up
therefore say nothing about one row. Those are measured on generated *probe*
binaries, which link the baselines and the one implementation being measured;
see [Metrics](metrics.md#size-and-behaviour-m13-to-m17-m19).

## Columns

### Qualitative

Filled in by hand when a row is added, from the crate's documentation and the
experience of writing the implementation. They differ per component; for
example the reader table records parser type, where the action code lives
and how the crate integrates (library, build script, proc macro).

### Measured

Produced by `cargo xtask bench` and committed under `runs/`, one directory
per run; the [Results](results.md) page is generated from the newest run
that measured components and, for its Stacks section, the newest that
measured stacks.
See [Benchmarking](benchmarking.md) for the mechanics. `cargo xtask measure`
records the other metrics, one implementation swapped in at a time, for the
[scorecards](scorecards.md) and the [explorer](explorer.md).

| column | how it is measured | where |
|--------|--------------------|-------|
| Run time (micro) | Criterion benchmarks of the row's trait methods on the fixed workloads in `mal_bench::corpus`: mean and standard deviation per iteration, throughput where the workload has a size. One Criterion group per row, `<component>/<name>`. | results |
| Binary size | A release build of the interpreter with only this row swapped in, compared with the all-`std` one. Built with the workspace `release` profile (fat LTO, one codegen unit, symbols stripped). | scorecards |
| Build | Wall-clock time of a from-scratch `cargo build` of the row's package, in the `dev` and `release` profiles. | scorecards |
| Run (release) | Wall-clock time of a process evaluating the mal test suite. | scorecards |
| Step reached | The highest `stepN` of the mal test suite the row passes. Steps are cumulative. | both, from the registry |
| Downloads | crates.io downloads of the headline crate over the 90 days before the run. | scorecards |
| Version | The exact version compiled against. | both, from the registry |

[Metrics](metrics.md) has the full list, with what each number leaves out.

The host (name, OS, architecture, CPU model and count), toolchain, commit
and exact benchmark command of every run are recorded alongside the numbers,
and the page says which run it was rendered from. Numbers from different
hosts are presented side by side only with the host named; the change
column between two runs is read as meaningful only when the hosts match.

## Correctness

A row is only compared at the steps it passes the mal test suite for. The
"step reached" column is therefore also a correctness statement, and an
implementation that stops at `step4_if_fn_do` is reported as such rather than
excluded.

The column is checked, not claimed: `cargo test` runs the upstream test
files (vendored under `crates/mal/tests/mal/`) against every registered row
with the same matching rules as mal's `runtest.py`, swapping that one row
into an otherwise all-`std` interpreter, and fails if the step a row reaches
differs from the step its `Implementation` states. Combinations of rows
are checked the same way on request (`MAL_CONFORMANCE_STACKS`), and
`tests/stacks.rs` checks that every stack prints what the `std` stack
prints; see [Stacks](stacks.md). Failures in the suite's
optional (`soft`) sections are reported but do not count, as upstream.

Rows also run shared unit checks for their component (`mal-testkit`), and
every reader must read every benchmark form to exactly the value the `std`
reader produces, so the reader table never times an error path.
