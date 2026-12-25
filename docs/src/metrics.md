# Metrics

What is measured beside run time, how, and what each number leaves out. The
values are on the [scorecards](scorecards.md), and the
[explorer](explorer.md) compares chosen crates on all of them at once.

Every row and every part is measured **alone**: one implementation swapped
into the interpreter, `std` everywhere else. [Combinations](#combinations) are
measured as whole interpreters; [Stacks](stacks.md#what-combining-shows) sums up
what they add to this page.

## What the first run shows

From the runs of 2026-12-24 on one 4-CPU virtual machine. Speed alone would
have hidden most of this.

**Readers**

- **`logos` is the only parser crate faster than the hand-written `std`**
  (0.74×). It pays elsewhere: 12 dependencies, ten times the build time, and
  it crashes on input nested a third as deep.
- **`peg` is the cheapest to write and to trust**: 41% less adapter code than
  `std`, no `unsafe` in its dependencies, 1.3× the time.
- **`lalrpop` is slow per call, not per item.** Reading 10 items costs 1,382 ns
  each and reading 10,000 costs 139 ns, against 74 and 80 for `std`. On the
  short forms of the corpus that looks like 18×.
- **`winnow` allocates 48 times `std`'s bytes on 10,000 items**, and nothing
  unusual on short input. Its `escaped` parser reserves room for the whole
  remaining input at every string literal.
- **Nesting ranks them differently again.** `combine` overflows the stack at
  3,000 levels and `std` at 20,000, while `chumsky`, `lalrpop` and `stacker`
  reach 104,000. All three stop at the same depth, so what stops them is
  probably not the reader.
- **`regex` and `lalrpop` make the interpreter 4.0× and 2.8× as large** and add
  80% and 44% to its start-up.

**Environments**

- **The fast hashers are nearly free wins.** `rustc-hash`, `foldhash` and `fnv`
  take 24 to 32% off run time with one dependency each, no more allocations, and
  next to no change in size or build time.
- **`smallvec` depends on the size.** Its linear scan defines a variable at a
  third of `std`'s cost in scopes of up to 16, and looks one up at 49 times
  the cost in a scope of 1,024. `btree` crosses over at about 256 when
  defining.
- **`xxhash-rust` as a hasher shortens the deepest recursion by 39%**: its
  state is large, and it is on the stack of every call.

**The rest**

- **`memchr` escapes strings at a fifth of the cost** of `std` on long text,
  with less adapter code.
- **`stacker` removes the recursion limit** (none found up to 131,072 calls)
  for 17% more time; `limit` costs about the same and stops at 496 calls, with
  an error instead of a crash.
- **`quanta` adds 50% to start-up**, the one crate that does so without adding
  size.
- **Start-up, resident memory and the test suite barely tell the others apart.**
  They are dominated by the process itself.
- **Instructions mostly agree with time**, and are worth a look where they do
  not: the `limit` guard executes 2% more instructions and takes 22% longer.

## Ground rules

- **One metric, one question.** Metrics are reported side by side and never
  folded into one score, which would hide the trade-offs.
- **Store raw values.** Ratios to `std` are computed by `cargo xtask report`,
  so the analysis can change without measuring again.
- **Say how far a number travels.** Each metric has a *stability* class:
  - *exact*: depends only on the source and `Cargo.lock`;
  - *toolchain*: repeats on the same `rustc`, target and CPU features,
    give or take randomly seeded hashers;
  - *machine*: only comparable between runs on the same quiet host;
  - *snapshot*: changes by itself, so the run's date belongs to it.
- **A skipped measurement is recorded as skipped**, with the reason (tool
  missing, unsupported platform), never as zero or left silently absent.

## Catalogue

*Group* is the argument of `cargo xtask measure` that records it.

| id | metric | unit | tool | group | stability |
|----|--------|------|------|-------|-----------|
| M1 | Run time: mean, median, std dev | ns | Criterion | `cargo xtask bench` | machine |
| M2 | Throughput (derived from M1) | bytes or items/s | Criterion | `cargo xtask bench` | machine |
| M3 | Highest mal step passed | step | conformance tests | from the registry | exact |
| M4 | Third-party crates compiled | crates | `cargo metadata` | `meta` | exact |
| M5 | Build scripts and proc macros among them | count | `cargo metadata` | `meta` | exact |
| M6 | Declared minimum Rust version, licences | text | `cargo metadata` | `meta` | exact |
| M7 | Adapter code needed to fit the trait | non-blank, non-comment, non-test lines | source scan | `meta` | exact |
| M8 | Heap allocations and bytes requested | count, bytes | [dhat] | `alloc` | toolchain |
| M9 | Peak live heap | bytes | [dhat] | `alloc` | toolchain |
| M10 | Instructions executed, simulated L1 misses | count | Valgrind's callgrind | `instr` | toolchain |
| M11 | Clean build time, debug and release | s | `cargo build` | `build` | machine |
| M12 | Rebuild time after editing the adapter | s | `cargo build` | `build` | machine |
| M13 | Size of an interpreter with only this swapped in | bytes | release build | `size` | toolchain |
| M14 | Generated LLVM IR | lines | [cargo-llvm-lines] | `size` | toolchain |
| M15 | Run time on the mal test suite | ms | whole process | `behaviour` | machine |
| M16 | Start-up time | ms | whole process, empty input | `behaviour` | machine |
| M17 | Peak resident memory of the process | KiB | `VmHWM` in `/proc` | `behaviour` | machine |
| M18 | Scaling: time and bytes per element at growing sizes | per element | Criterion, dhat | `scale`, `alloc` | as M1, M8 |
| M19 | Deepest nesting before failure, and how it fails | levels | child processes | `behaviour` | toolchain |
| M20 | Recent downloads | count | crates.io API | `downloads` | snapshot |
| M21 | `unsafe` expressions in dependencies | count | [cargo-geiger] | `unsafe` | exact |

## Recording them

```bash
cargo xtask measure --tools        # what is installed, and how to get the rest
cargo xtask measure all            # every group; about 50 minutes on 4 CPUs
cargo xtask measure meta alloc     # just these groups
cargo xtask measure all --only reader/nom,env/fnv   # a new crate, with its std
cargo xtask measure all --only std --quick          # check that it all works
```

The first groups count and do not mind a busy machine. `behaviour`, `build`
and `scale` are timings: leave the machine alone while they run. The run file
is written after every group, so an interrupted run keeps what it has. A group
whose tool is missing is recorded as skipped, and the command fails at the end
to say so.

The list of rows and parts comes from the registry, so a new crate is picked
up without an edit here. The exception is a new line editor or a new *kind* of
part, which `xtask/src/measure/probe.rs` has to be told how to construct; a
test fails until it is.

A partial run hides nothing: the pages take each implementation from the
newest run that measured it together with `std`, and divide by the `std` of
that same run.

## Combinations

`--stacks` measures whole interpreters built from several rows or parts, with
the spec of the [stacks page](stacks.md#choosing-stacks-the-spec), and the rows
and parts they are made of. The results are on the
[combinations page](combinations.md).

```bash
cargo xtask measure alloc instr --stacks all            # every combination of rows
cargo xtask measure size --stacks 'symbols=* hasher=*'  # parts of a component
cargo xtask measure behaviour --stacks 'stack-guard=* env=*'
```

- `meta`, `alloc`, `instr`, `size`, `unsafe`, `behaviour` and `build` take
  stacks. `scale` and `downloads` do not: they belong to one implementation.
- `alloc` and `instr` run the [stack workloads](stacks.md#measuring), three
  programs and a REPL session, and not the ones the components are measured on.
  They need the stack compiled in, so they take the same combinations as
  `cargo xtask bench --stacks`.
- The other groups build one probe per stack, so any combination will do,
  parts of several components included.
- `behaviour` looks for all three nesting limits and starts 30 processes per
  stack instead of 100. `build` builds the packages of a stack together.
- All stacks of a count or a timing live in one binary, which holds over a
  thousand interpreters. Code that two of them share is less likely to be inlined
  than in a program that has one. For the lookup in a map that is up to 5% of the
  instructions.

## How each group works, and its limits

### `meta`: M4 to M7

Read from `cargo metadata` and the sources; nothing is executed.

- Dependencies count build-time crates too, because they have to compile. The
  packages of this workspace are not counted.
- The minimum Rust version is the highest any dependency *declares*; a crate
  that declares none may need more.
- Adapter lines include grammar files and are a proxy for effort, not a
  quality score. A row crate that also exports a part shares some code
  between them; the part counts only its own file.

### `alloc` and `instr`: M8 to M10

`crates/mal/benches/allocations.rs` and `instructions.rs` run the same
workloads as the timings (`crates/mal/benches/suite/`), once to warm up and
once counted, without the setup. `stack_instructions.rs` counts whole stacks in
a binary of its own: code that is also measured on its own would not be inlined
into them.

- Allocation counts repeat exactly, except those of the hash tries, `imbl` and
  `rpds`: the random seed decides whether two names need an extra node. Randomly
  seeded hashers move instruction counts slightly.
- Instructions are not time: they say nothing about vector width, branch
  prediction or real caches. They are the low-noise second opinion where run
  times are within their spread.
- Callgrind is called directly rather than through gungraun or
  iai-callgrind. The first needs Rust 1.88, above this workspace's 1.85, and
  the second lists benchmarks in static macros, which cannot follow the
  registry.
- Cache misses are simulated from the host's cache sizes. Differences of a
  few misses are noise.

### `size` and `behaviour`: M13 to M17, M19

The `mal` binary links every row, so nothing about the process belongs to one
of them. Instead, a *probe* is generated for each implementation under
`target/measure/probes/`: the REPL with that one swapped in, depending on
nothing else, built with the workspace's release profile. This was chosen over
a cargo feature per row, which would be more to maintain by hand.

- M14 counts the probe plus the adapter's crate before optimisation, not the
  library's own non-generic code.
- M15 and M16 are the median of 100 processes, taken in turns, so a slow spell
  of the machine hits every one of them. Both are a few milliseconds and
  mostly the process itself. Practically identical `std` interpreters
  measured 14.0 to 15.5 ms on the suite, so read nothing into 10%.
- M17 is dominated by the binary and the allocator's first pages.
- M19 doubles the depth until the process fails, then narrows it to 1%, up to
  131,072. What is nested depends on the slot: source text for readers and
  lexers, a value for printers, calls for environments, evaluators and their
  parts. The limit is that of an 8 MiB main-thread stack. *Crashes* means a
  stack overflow; *reports an error* means the interpreter survived.

### `build`: M11 and M12

`cargo build -p <package>` into an empty directory, three times in turns, with
the sources already downloaded. Dependencies build in parallel, so this is
wall-clock time on the host's number of CPUs, not work done. The parts that
need no crate all live in `mal-parts` and share its build time, so parts get
plain seconds and no ratio to `std`.

### `scale`: M18

Lists of 10 to 10,000 items, scopes of 4 to 1,024 bindings and texts of 16 to
65,536 bytes, reported per element, so a flat line is linear growth. The
scorecards compare only the largest size; the explorer draws all of them,
because where two lines cross is the interesting part.

### `unsafe` and `downloads`: M20 and M21

- cargo-geiger counts expressions inside `unsafe` in the dependencies that
  reach the binary. The count says how much there is to trust, not whether it
  is right; `std` has plenty that is not counted.
- Downloads are of the headline crate over 90 days. Most are other crates'
  dependencies and CI, so they measure how embedded a crate is.

## Reading a ratio

A ratio is the geometric mean over the workloads of the value divided by
`std`'s. Counts that can be zero have a small constant added to both sides
first (one allocation, sixteen bytes, one dependency), so that 0 against 1 is
a difference and not infinity. The constants are in `xtask/src/metrics.rs`.

The line editors' `std` is part of the `mal` crate, so there is nothing to
divide their build times by either; the scorecards show the plain values.

## Why no charting crate

The charts are SVG written by `xtask` and, in the explorer, about 600 lines of
JavaScript in `docs/src/explorer.js`. The Rust crates were checked on
2026-12-24:

| crate | why not |
|---|---|
| [charming] 0.7.0 | has radar charts, but needs Rust 1.98.1 and ECharts (about 1 MB) in the page |
| [plotly] 0.14.1 | has radar charts, but puts about 3 MB of plotly.js in the page |
| [plotters] 0.3.7 | static images only, so nothing to switch on and off, and no radar |

All of them would draw the charts in the browser with JavaScript anyway if
they are to be interactive.

## What is left

- [ ] **Combinations across levels.** Every combination of rows and every
  combination of the parts inside one component is measured. A part next to a
  row of another component (`reader=logos` with `symbols=rc-str` and
  `scope-map=smallvec`, say) is not: only size and process metrics can take
  those, since they are not monomorphised for the benchmarks. As rows of
  different components do not interact, their sum is a fair prediction.
- [ ] **Build times of combinations** (M11 and M12). `cargo xtask measure build
  --stacks` records them, but it compiles every stack from nothing several
  times.
- [ ] **M13 by crate**, with [cargo-bloat]: which dependency the bytes come
  from.
- [ ] Decide whether CI should fail when an exact or toolchain metric gets
  worse, or only report it.
- [ ] Decide whether the global allocator becomes a [stack axis](stacks.md).
  It would multiply M1 and M17 but not M8 or M9.

[dhat]: https://crates.io/crates/dhat
[cargo-bloat]: https://crates.io/crates/cargo-bloat
[cargo-llvm-lines]: https://crates.io/crates/cargo-llvm-lines
[cargo-geiger]: https://crates.io/crates/cargo-geiger
[charming]: https://crates.io/crates/charming
[plotly]: https://crates.io/crates/plotly
[plotters]: https://crates.io/crates/plotters
