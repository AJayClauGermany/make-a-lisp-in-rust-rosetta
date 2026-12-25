# Stacks: combining rows

The component tables measure one row at a time against `std`. A real
interpreter is one reader, one printer, one environment, one evaluator and
one core namespace *together*, and the compiler optimises them together:
every row is generic, so each combination is its own monomorphised copy
of the interpreter, built with fat LTO. A reader can be inlined into the
`read-string` built-in; an environment's lookup can be folded into the
evaluator's loop; two rows that allocate the same way can share warm
allocator caches. So a combination can be faster, or slower, than its rows
suggest on their own. A *stack* is such a combination. This page explains
how to build, check and measure stacks. Rows can be taken apart further, into
[parts](parts.md); those combine the same way and appear in the same specs.

## The pieces

| piece | where | job |
|-------|-------|-----|
| `Row` trait | `mal-traits` | every row type carries its own `Implementation`, so generic code can name the rows it was built from |
| row lists | `crates/mal/src/stack.rs` | the single list of reader, printer, env, eval and core rows; the registry, the binary, the benchmarks and the tests all read it |
| `StackVisitor` | `crates/mal/src/stack.rs` | turns row *names* (a `Selection`) into a call with the row *types*: the way to "loop over" combinations of types |
| `StackSet` | `crates/mal/src/stack.rs` | a set of combinations, parsed from a spec (below) |
| `dynamic` | `crates/mal/src/dynamic.rs` | runs any combination of rows and parts, hidden behind their traits, in every build |
| `matrix` feature | `crates/mal/Cargo.toml` | compiles every combination of rows as one piece instead of only the one-swap stacks |
| `matrix-parts` feature | `crates/mal/Cargo.toml` | the same for every combination of the parts inside one component |
| `benches/stacks.rs` | `crates/mal` | times whole stacks: the evaluation programs and the REPL session; `stack_instructions.rs` counts on the same, and so does `allocations.rs` when `MAL_STACKS` is set |
| `tests/stacks.rs` | `crates/mal` | checks every stack prints exactly what the `std` stack prints |
| `MAL_CONFORMANCE_STACKS` | `tests/conformance.rs` | runs the mal test suite against stacks |
| combinations page | [Combinations](combinations.md) | every metric of every measured stack: ratios to the `std` stack, and where rows interact |

### Generic rows

Readers, printers and environments are plain types. Evaluators and core
namespaces are generic over the rows they call (`StdEvaluator<E>`,
`StdCore<E, R, P>`), so their rows are *families*: a marker type with a
generic associated type that picks the member for the rest of the
stack (`EvalRow::For<E>`, `CoreRow::For<E, R, P>`). The bounds are the
component traits, not the rows, so the hidden components fit too. A new evaluator or core
row adds a two-line marker next to `StdEvalRow` / `StdCoreRow`.

## Choosing stacks: the spec

One spec syntax is used by the benchmarks (`MAL_STACKS`), the consistency
test (`MAL_STACKS`), the conformance test (`MAL_CONFORMANCE_STACKS`) and
`cargo xtask bench --stacks`. Components and parts are separated by spaces or
`;` and names by `,`. One left out stays `std`. `*` means everything that can
fill it and reaches `stepA_mal`.

```text
sweep                        std, then every row swapped into it alone
reader=nom,winnow env=*      2 readers × 14 environments
printer=* ; env=rustc-hash   every printer on the rustc-hash environment
reader=* printer=* env=*     every combination of those three
all                          every combination of rows
lexer=* hasher=ahash,fnv     every lexer × 2 hashers, on the `parts` rows
parts                        std, then every part swapped in alone
pairwise                     about 340 stacks in which every pair meets
sweep + reader=* env=*       several sets together
```

To vary one component and hold the rest fixed at something other than
`std`, name the fixed rows once and use `*` for the one that varies:
`reader=logos env=rustc-hash printer=*`.

The benchmarks also add the `std` stack and the stack for each non-`std`
row on its own, because the [interaction](#reading-the-results) of a
combination is measured against them.

## Default build versus `matrix`

Every build *runs* every combination: `mal --reader nom --env fnv --escape
memchr` works out of the box. What differs is how. A default build has a
monomorphised copy of the stacks with at most one non-`std` row, one per row,
a little over thirty. Anything else goes through `mal::dynamic`: one
interpreter over trait objects, which behaves the same and costs an indirect
call per operation and an extra allocation per scope.

That cost would drown what a benchmark is after, so benchmarks only accept
monomorphised stacks. With `--features matrix` every combination of rows is
one (1,176 today). That adds seconds to a debug build, but about ten
minutes (on 4 CPUs) to the stack benchmarks: release builds use fat LTO and
one codegen unit, which is what lets the optimiser see across rows. So it is
off unless asked for. `--features matrix-parts` does the same one level down,
for every combination of the [parts](parts.md) inside *one* component, with
`std` around it: 224 environments, 15 printers, 3 lexers and 3 stack guards.
Parts of two components at once, or a part next to another row, are never
monomorphised, so `cargo xtask bench --stacks` refuses them; `cargo xtask bench
--parts` measures each part inside its component.

```bash
cargo run -p mal -- --reader winnow --printer itoa --env rapidhash
cargo test -p mal --test stacks                            # the sweeps and every pair vs std
MAL_STACKS='lexer=* escape=*' cargo test -p mal --test stacks
MAL_CONFORMANCE_STACKS=parts cargo test -p mal --test conformance
cargo test -p mal --features matrix,matrix-parts --test stacks   # every monomorphised combination vs std
```

## Measuring

```bash
cargo xtask bench --stacks sweep                    # no matrix needed
cargo xtask bench --stacks 'reader=* env=*'         # adds --features matrix itself
cargo xtask bench --stacks 'symbols=* hasher=*'     # adds --features matrix-parts
cargo xtask bench --stacks all --rounds 15 -- --warm-up-time 0.01 \
    --measurement-time 0.03 --sample-size 10 --nresamples 1000
```

Each stack is timed on four workloads (the three `PROGRAMS` through `rep`,
and the REPL session), recorded as `stack/<label>/<workload>`. The label
lists the non-`std` rows, e.g. `stack/reader=nom,env=fnv`, or is `std`. At
Criterion's defaults that is about 30 seconds a stack. The sweep is about
30 stacks; `reader=* env=*` is about 170; `all` is about 1,200, so it is
only practical with shorter Criterion times as above: five minutes a round, and
[many rounds](benchmarking.md#recording-a-run) make up for it. A stack run is
recorded like any other. The results page takes its component tables from
the newest run that measured components and its stacks section from the
newest run that measured stacks, so the two kinds of run do not hide each
other.

`cargo xtask measure <group> --stacks SPEC` records the other
[metrics](metrics.md#combinations). Those that count can run while the machine
does something else, and the stacks are divided among its CPUs.

## Reading the results

For each stack the [results page](results.md#stacks) shows:

- **ratio**: the geometric mean, over the workloads, of the stack's time
  divided by the `std` stack's time;
- **predicted**: for a stack with several non-`std` rows, `std`'s time plus
  what each of those rows adds or saves when it is swapped in alone. This is
  what the combination would cost if the rows did not affect each other;
- **interaction**: ratio divided by predicted. Below 1× the rows do better
  together than their separate results predict, above 1× worse. Values
  within 5% are marked as noise.

An interaction is the thing to look for. "The best reader plus the best
environment" is only the best stack if the interaction is near 1×. When it
is not, the combination is the finding. A typical case would be a reader
whose symbols share allocations with an environment's keys, or two rows
that each inline well alone but together push the evaluator loop past an
inlining threshold.

## What combining shows

From the runs of 2026-12-24 and 25: all 1,176 combinations of rows and all 245
of the parts inside one component for time, instructions and allocations; every
pair of rows and every combination of parts for the rest. The numbers are on
the [combinations page](combinations.md).

**Rows of different components do not affect each other.** In time, the 287
pairs are 0.4% off the sum of their rows in the median and 2.4% at most;
allocations are the same to 0.1%. No three rows are more than 5% off what their
pairs predict. So measuring one row at a time is enough to choose a stack, and the fastest of
the 1,176 is simply the best of each: `reader=logos,printer=memchr,env=rustc-hash`
at 0.82×. The printer hardly matters, as the programs print little. The
exceptions are not about speed:

- **Shared crates are paid for once.** `nom` already needs `memchr`, so the two
  together have three quarters of the dependencies and half of the `unsafe` code
  their sum predicts. Nothing gets worse this way.
- **Peak heap is a maximum.** The reader and the environment peak at different
  times, so `reader=lalrpop,env=imbl` peaks 22% below the sum.
- **A limit is only lifted for what hits it.** `stack-guard=stacker` lets calls
  nest to any depth tried, whatever the environment, but a `combine` reader still
  overflows the stack at 3,000 nested lists. Deep input needs `stacker`,
  `chumsky` or `lalrpop` as the reader as well.

**Parts of one environment do affect each other**, by up to 21% in time and 18%
in bytes allocated. Two full timing runs agree on that to 1% (standard deviation).
In pairs:

| parts | time, over predicted | why |
|---|---:|---|
| `smallvec`, `btree` or `litemap` with a fast hasher | 1.08 to 1.18× | these maps never hash, so there is nothing left to save |
| `litemap` with interned symbols | 0.80 to 0.81× | integers are compared instead of strings. Alone, `litemap` runs as many instructions as `btree` and takes 26% longer; what it waits for is not measured |
| `xxhash-rust` with interned symbols | 0.94× | a slow start hurts less on a 4-byte key. Probable, not checked |

Bytes allocated follow from the size of a scope. A new scope makes room for
several names at once: 32 in `imbl`, 11 in `btree`, 8 in `smallvec`, 4 in the
`std` map. An interned name takes 4 bytes instead of 24, so the roomier the map,
the more interning saves: `imbl` with `lasso` allocates 18% less than predicted.
In the `fib` program, its 465 scopes account for the difference to the byte.

The best environment made of parts, `rc-str` with `smallvec` (0.96×; the hasher
goes unused), is again the best of each. It loses to the `rustc-hash` *row*
(0.85×) although it runs fewer instructions, because everything in the `parts`
row takes 15% longer than in the `std` row for the same number of instructions.
Why is open.

Also open: `imbl` with a fast hasher executes 6 to 7% fewer instructions than
predicted, though it hashes exactly as often as the `std` map.

## Rows that would make combinations more interesting

The component pages list candidates for each component. The crates below
cut *across* components, which makes them the most likely to produce
interactions. Most need a change somewhere other than one row: a build
axis, or a refinement in the [trait notes](trait-notes.md). Versions were
checked on crates.io on 2026-11-25.

| crate(s) | what it changes | why combinations matter | needs |
|----------|-----------------|-------------------------|-------|
| [mimalloc] 0.1.52, [tikv-jemallocator] 0.7.0, [snmalloc-rs] 0.7.6 | the global allocator | every row allocates (`Rc` values, scopes, strings); an allocator can favour one row's pattern over another's | a build axis (cargo feature per allocator; one binary per allocator), not a trait |
| [dhat] 0.3.3, [stats_alloc] 0.1.10 | counts allocations | separates "allocates less" from "computes faster" in a combination | `cargo xtask measure alloc` counts with dhat for single rows and parts; so does `--stacks` for combinations |
| [ustr] 1.1.0, [string-interner] 0.20.0, [symbol_table] 0.5.0 + [nohash-hasher] 0.2.0 | interned symbols with precomputed hashes | the reader interns once; the env hashes nothing. Only pays off if both rows use it, which is an interaction by construction | an interned symbol in `Value`; the env half is the `symbols` [part](parts.md) (string-interner is one now) |
| [compact_str] 0.10.0, [smol_str] 0.3.7, [ecow] 0.3.1, [arcstr] 1.2.0, [hipstr] 0.8.0 | small or shared strings for `Str`/`Symbol` | changes allocation in the reader, key cost in the env, and copies in the printer | a `Value` representation choice |
| [triomphe] 0.1.17, [rclite] 0.4.2, [archery] 1.2.3 | `Rc` without weak counts, smaller counts, or `Rc`/`Arc` behind one type | every clone in every row | a `Value` representation choice |
| [rapidhash] 4.5.1 (now a row), [gxhash] 3.5.0, [xxhash-rust] 0.8.21, [highway] 1.3.0 | hashers | the same hasher behaves differently on short symbol keys inside different tables | `hasher` parts (xxhash-rust is one now); gxhash needs AES target features |
| [bumpalo] 3.20.4, [bump-scope] 2.4.1 | arena allocation per REPL line | reader output, eval temporaries and printer buffers in one arena | refinement 8 (readers build any value type) |
| [jrsonnet-gcmodule] 0.5.0, [boa_gc] 0.22.0, [dumpster] 2.1.0 | cycle collection / tracing GC | changes the cost of every closure and scope, so the env rows rank differently | a new evaluator row with its own value type (refinement 8) |
| [thin-vec] 0.2.21 | `Rc<ThinVec<Value>>` lists | one less indirection for every row that walks lists | a `Value` representation choice |

Avoid, according to RustSec as of 2026-11: `chrono` (unmaintained, use
`jiff` or `time`), `im`/`im-rc` (unmaintained, use `imbl`), `smartstring`
(unmaintained), `fxhash` (use `rustc-hash`), `generational-arena`, and
`internment` 0.8.7 (malicious release; pin 0.8.6 or earlier).

The cheapest next axis to add is the global allocator. It needs no trait
change: give `mal` one cargo feature per allocator, have
`cargo xtask bench --allocator <name>` pass that feature through, and
record the allocator in the run file next to the toolchain.

[mimalloc]: https://crates.io/crates/mimalloc
[tikv-jemallocator]: https://crates.io/crates/tikv-jemallocator
[snmalloc-rs]: https://crates.io/crates/snmalloc-rs
[dhat]: https://crates.io/crates/dhat
[stats_alloc]: https://crates.io/crates/stats_alloc
[ustr]: https://crates.io/crates/ustr
[string-interner]: https://crates.io/crates/string-interner
[symbol_table]: https://crates.io/crates/symbol_table
[nohash-hasher]: https://crates.io/crates/nohash-hasher
[compact_str]: https://crates.io/crates/compact_str
[smol_str]: https://crates.io/crates/smol_str
[ecow]: https://crates.io/crates/ecow
[arcstr]: https://crates.io/crates/arcstr
[hipstr]: https://crates.io/crates/hipstr
[triomphe]: https://crates.io/crates/triomphe
[rclite]: https://crates.io/crates/rclite
[archery]: https://crates.io/crates/archery
[rapidhash]: https://crates.io/crates/rapidhash
[gxhash]: https://crates.io/crates/gxhash
[xxhash-rust]: https://crates.io/crates/xxhash-rust
[highway]: https://crates.io/crates/highway
[bumpalo]: https://crates.io/crates/bumpalo
[bump-scope]: https://crates.io/crates/bump-scope
[jrsonnet-gcmodule]: https://crates.io/crates/jrsonnet-gcmodule
[boa_gc]: https://crates.io/crates/boa_gc
[dumpster]: https://crates.io/crates/dumpster
[thin-vec]: https://crates.io/crates/thin-vec
