# Metrics plan

What we intend to measure, how, and in what order. **Only run time is
measured today**; everything else on this page is a to-do. The aim is to see
where each crate does well on several axes, then analyse the results once
they are being collected.

## Ground rules

- **One metric, one question.** Metrics are reported side by side and never
  folded into one score, which would hide the trade-offs.
- **Store raw values.** Ratios to `std`, rankings and interactions are
  computed by `cargo xtask report`, so the analysis can change without
  measuring again.
- **Say how far a number travels.** Each metric has a *stability* class:
  - *exact*: depends only on the source and `Cargo.lock`;
  - *toolchain*: repeats on the same `rustc`, target and CPU features,
    give or take randomly seeded hashers;
  - *machine*: only comparable between runs on the same quiet host.
- **A skipped measurement is recorded as skipped**, with the reason (tool
  missing, unsupported platform), never as zero or left silently absent.

## Catalogue

*Level* is what a value is attached to: a **row** (one crate doing a
component), a **part** (one crate doing a piece of a component) or a
**stack** (a combination). See [Stacks](stacks.md) and [Parts](parts.md).

| id | metric | unit | tool | level | stability | status |
|----|--------|------|------|-------|-----------|--------|
| M1 | Run time: mean, median, std dev | ns | Criterion | row, part, stack | machine | **recorded** |
| M2 | Throughput (derived from M1) | bytes or items/s | Criterion | row, part, stack | machine | **recorded** |
| M3 | Highest mal step passed | step | conformance tests | row | exact | **from the registry**, checked by tests |
| M4 | Dependencies pulled in, beyond `std`'s | crates | `cargo tree` | row, part | exact | to do |
| M5 | Build scripts and proc macros pulled in | count | `cargo metadata` | row, part | exact | to do |
| M6 | Declared minimum Rust version, licences | text | `cargo metadata` | row, part | exact | to do |
| M7 | Adapter code needed to fit the trait | non-blank, non-comment, non-test lines | source scan | row, part | exact | to do |
| M8 | Heap allocations and bytes requested | count, bytes | [dhat] | row, part, stack | toolchain | to do |
| M9 | Peak live heap | bytes | [dhat] | row, part, stack | toolchain | to do |
| M10 | Instructions executed, simulated cache misses | count | Valgrind via [gungraun] or [iai-callgrind] | row, part, stack | toolchain | to do |
| M11 | Clean build time, debug and release | s | `cargo build` | row, part | machine | to do (debug is in the [methodology](methodology.md#measured)) |
| M12 | Rebuild time after editing the adapter | s | `cargo build` | row, part | machine | to do |
| M13 | Release binary size over `std` | bytes | release build, [cargo-bloat] for the split by crate | row, part | toolchain | to do (in the methodology) |
| M14 | Generated LLVM IR | lines | [cargo-llvm-lines] | row, part | toolchain | to do |
| M15 | Run time on the mal test suite | s | release `mal` | row | machine | to do (in the methodology) |
| M16 | Start-up time | s | release `mal` on empty input | row, stack | machine | to do |
| M17 | Peak resident memory of the process | bytes | `VmHWM` in `/proc`, or GNU `time -v` | row, stack | machine | to do |
| M18 | Scaling: M1 and M8 at growing input sizes | per size | Criterion, dhat | row, part | as M1, M8 | to do |
| M19 | Deepest nesting and recursion before failure | depth, and how it fails | a test driving a child process | row, part | toolchain | to do |
| M20 | Recent downloads | count | crates.io API | row, part | dated snapshot | to do (in the methodology) |
| M21 | `unsafe` in dependencies | count | [cargo-geiger] | row, part | exact | optional |

Line editors are not part of a stack and are not timed. M4–M7, M11–M14 and
M20 are what they can be compared on.

## How to collect each group

### From metadata (M3–M7, M20)

Nothing is executed, so these are cheap and a good first step.

- M4: `cargo tree -p <package> -e normal,build --prefix none`, count unique
  crates, subtract the `std` row's. M5 and M6 come from
  `cargo metadata`.
- M7: scan `comparisons/<kind>/<crate>/`, grammar files included (`.pest`,
  `.lalrpop`), leaving out tests. It is a proxy for effort, not a quality
  score. A crate that exports both a row and a part shares one count.
- M20 needs the network and changes daily, so record the date with it.

### Allocations (M8, M9)

- A separate bench target with `dhat::Alloc` as the global allocator, so
  counting never slows the timing benches. The crate provides the allocator,
  so our code stays within `unsafe_code = "deny"`.
- Reuse the workloads in `mal_bench::corpus`. Warm up once, measure one
  iteration, and report setup separately from the steady state.
- [stats_alloc] is a lighter alternative but does not track the peak.
- Stacks must be monomorphised, as for timing: `mal::dynamic` adds its own
  allocations.

### Instruction counts (M10)

- Needs Valgrind (Linux) and a runner binary whose version matches the
  library. The same workloads again, one bench target.
- [gungraun] is the maintained successor of [iai-callgrind], but 0.20.2
  needs Rust 1.88 and this workspace supports 1.85. CI's MSRV job checks
  every workspace target, so either put these benches in a package that job
  excludes, or use `iai-callgrind` 0.16.2 (Rust 1.74).
- Counts are not time. They are a low-noise second opinion, most useful where
  M1 differences are within the spread.
- Randomly seeded hashers make counts vary slightly. Record the variation
  rather than forcing a seed the crate would not use.

### Builds (M11–M14)

- M11: run `cargo fetch` first, then build with an empty
  `--target-dir` each time, repeat at least three times, keep the median.
  Report the raw value and the difference from `std`. `cargo build -p
  <package>` already works for this; `--timings` shows where the time goes.
- M13 and M14 need a binary that *uses* the row. `mal` links every row, so
  generate one small probe binary per row or part, with the `std` choice for
  everything else. Generic code is only compiled where it is instantiated, so
  measuring the row's library alone would miss most of it. The alternative,
  a cargo feature per row in `mal`, is more to maintain.
- [cargo-bloat] needs symbols: set `CARGO_PROFILE_RELEASE_STRIP=false`.

### Behaviour and scale (M15–M19)

- M15–M17 run the release `mal` with `--<component> <name>`.
- M18: several sizes per workload, for example environments of 4, 8, 64 and
  1024 bindings, so that the point where rankings cross is visible
  (`smallvec`'s linear scan against hashing).
- M19: a crash is a result, so each probe runs in its own process.

## Which combinations

There are about 1,200 combinations of rows and 25 million with parts, so not
every metric can cover everything.

| set | size | metrics |
|-----|------|---------|
| each row and part alone | one per implementation | all that apply |
| `sweep` and `parts` stacks | each swapped into `std` | M1, M8–M10, M16, M17 |
| chosen interactions, e.g. `reader=* env=*` | hundreds | M8–M10 (M1 on a quiet host) |
| `pairwise` | about 340 | correctness only: stacks with parts run through trait objects |
| `all` rows | about 1,200 | on request |

Add a larger set only once a smaller one has shown an interaction worth
following.

## Automating it

**One run, one file.** Keep `runs/<id>/results.json`. Add a `measurements`
list beside `benchmarks`, defaulting to empty so that existing runs still
load under the same schema:

```json
{
  "metric": "alloc.bytes",
  "unit": "B",
  "level": "row",
  "implementation": "reader/nom",
  "workload": "read_str/nested",
  "value": 0,
  "samples": 1,
  "skipped": null
}
```

The run also records the versions of the external tools used. A
`Cargo.lock` hash would tell whether two runs built the same dependencies.

**One command per group, one for everything.**

```text
cargo xtask measure meta|alloc|instr|build|size|behaviour
cargo xtask measure all        # every group whose tools are present
cargo xtask bench              # unchanged: the timing runs
```

Each takes a filter and a stack spec, as `bench` does, and reads its list of
rows and parts from the registry, so a new crate is picked up with no edit
here.

**Report.** As today with components, parts and stacks, take each metric from
the newest run that contains it, so a partial run never hides older numbers.
Give each metric its own table and chart.

**CI.** Run `meta` and a smoke test of each harness on every pull request.
Collect the *toolchain* metrics in a scheduled or manual job that uploads the
run file. Leave *machine* metrics to a named quiet host, as now.

## To do

Ordered so that each step is useful by itself.

**1. Plumbing**
- [ ] Add `measurements` to the run file, with tool versions.
- [ ] Add `cargo xtask measure`, with skip-with-reason.
- [ ] Render a table per metric, taking the newest run that has it.

**2. Cheap, exact metrics**
- [ ] M4 dependencies, M5 build scripts and proc macros, M6 MSRV and licences.
- [ ] M7 adapter lines.
- [ ] Show M3 alongside them.

**3. Memory**
- [ ] Allocation bench target: M8 and M9 for rows and parts.
- [ ] Extend to the `sweep` stacks.

**4. Build cost**
- [ ] M11 clean build time, debug and release.
- [ ] Probe binary generator.
- [ ] M13 binary size, M14 LLVM lines, M12 rebuild time.

**5. Instruction counts**
- [ ] Decide between gungraun and iai-callgrind (the MSRV question above).
- [ ] M10 for rows and parts, then the `sweep` stacks.

**6. Behaviour and scale**
- [ ] M15 suite time, M16 start-up, M17 resident memory.
- [ ] M18 size sweeps, M19 depth limits.

**7. Context**
- [ ] M20 downloads; decide whether M21 is worth a slow extra tool.

**Then:** analysis, which this plan deliberately leaves out.

## Open decisions

- Probe binaries or per-row cargo features for M13 and M14.
- gungraun or iai-callgrind for M10.
- Whether CI should fail when an exact or toolchain metric regresses, or only
  report it.
- Whether the global allocator becomes a [stack axis](stacks.md), which would
  multiply M1 and M17 but not M8 or M9.

Tool versions and their minimum Rust versions were checked on crates.io on
2026-12-24.

[dhat]: https://crates.io/crates/dhat
[stats_alloc]: https://crates.io/crates/stats_alloc
[gungraun]: https://crates.io/crates/gungraun
[iai-callgrind]: https://crates.io/crates/iai-callgrind
[cargo-bloat]: https://crates.io/crates/cargo-bloat
[cargo-llvm-lines]: https://crates.io/crates/cargo-llvm-lines
[cargo-geiger]: https://crates.io/crates/cargo-geiger
