# Parts: below the component

The components follow the file layout of the mal guide, and that is coarse.
The `itoa`, `ufmt` and `lexical` printers differ in one function; seven of
the environments differ in a hasher or a map. Written as whole rows, trying
FxHash *in* an `indexmap` *with* interned symbols would be a new crate. A
**part** is the piece that actually differs, with a trait of its own, so that
combination is three flags:

```bash
cargo run -p mal -- --hasher rustc-hash --scope-map indexmap --symbols lasso
```

## The parts

One small trait each, in `mal_traits::parts`. `mal --list` prints this with
exact versions and a note per implementation.

| component | part (`--flag`) | trait | decides | implementations |
|-----------|------|-------|---------|-----------------|
| reader | `lexer` | `Lexer` | text to tokens | std, logos, regex |
| reader | `diagnostics` | `Diagnostics` | how a syntax error is shown | std (message only), caret, ariadne, codespan-reporting, annotate-snippets |
| printer | `int-format` | `IntFormat` | integers to digits | std, itoa, lexical, ufmt, numtoa |
| printer | `escape` | `Escape` | string escaping | std, memchr, aho-corasick |
| env | `symbols` | `Symbols` | how a symbol becomes a map key | std (`String`), rc-str, lasso, string-interner |
| env | `scope-map` | `ScopeMapPart` | the map behind one scope | std, btree, hashbrown, indexmap, imbl, rpds, smallvec, litemap |
| env | `hasher` | `HasherPart` | the hash function | std (SipHash), rustc-hash, ahash, foldhash, fnv, rapidhash, xxhash-rust |
| eval | `stack-guard` | `StackGuard` | what deep recursion does | std (abort), limit (a catchable error), stacker (grow) |
| eval | `observer` | `Observer` | who watches each step | std (nobody), debug-eval |
| core | `clock` | `Clock` | `time-ms` | std, jiff, quanta |
| core | `files` | `Files` | `slurp` | std, fs-err |
| core | `segmenter` | `Segmenter` | what `count` and `seq` call a character | std (`char`), unicode-segmentation |
| core | `console` | `Console` | where `prn` and `readline` go | std |

Several go beyond the mal guide: showing where a syntax error is, making
runaway recursion catchable, counting graphemes, and `--multiline`, which
keeps reading while the reader says a form is unfinished. `debug-eval` *is* in
the guide, and no row could do it before, because the evaluator had no way to
print; it turns the 17 soft failures of the mal suite into passes.

`mal-parts` holds every implementation that needs no crate, including a
`MemoryConsole` and `MemoryFiles` for tests and embedding.

## Which row takes a part

Most rows are one piece, written the way a user of their crate would write
them, and stay that way. Parts plug into rows made to take them:

- **reader, printer, env**: a row called `parts` that is only the glue
  (`PartsReader`, `PartsPrinter`, `PartsEnv` in `mal-parts`). With every part
  at its default it does what `std` does. Naming a part selects it, so
  `--hasher fnv` means `--env parts --hasher fnv`. Asking for a part of a
  one-piece row (`--env lasso --hasher fnv`) is an error, not ignored.
- **evaluator**: the `std` row, `StdEvaluator<E, G, O>`.
- **core**: every core row; they are handed a `Host` with the four parts.
- **diagnostics**: any reader, because they work from what `ReaderError`
  promises (a message, whether input ran out, and an offset if known).
  A reader whose error has no offset gets the plain message.

## What the parts cost

`cargo xtask bench --parts` times each part with the others at `std`; the
numbers are on the [results page](results.md#parts). From the first run:

- **SipHash is what the `std` environment pays for.** Any fast hasher takes 11
  to 20% off the evaluation programs, except xxhash-rust, whose large state is
  built for long inputs. So does not hashing at all (`btree`, `smallvec`: 14 to
  22%). The hashbrown map with the `std` hasher gains nothing over `HashMap`.
- **Lookup benchmarks alone mislead.** `smallvec` and `btree` lose to `HashMap`
  on scopes of 64 bindings and still win on the programs, where a call's scope
  holds one or two.
- **Interning does not pay off here.** The evaluator looks symbols up by their
  text, so an interner hashes that first and then its key.
- **A guard costs about a fifth** of evaluation, `limit` a little less than
  `stacker`.
- **Hiding a stack behind trait objects is nearly free.** It costs 5% on two
  programs and 1% on the REPL session. It ran the third program 15% *faster*,
  which is probably where the compiler happened to place the code; read other
  differences of that size between single benchmarks with the same care.

## How everything combines

There are about 25 million stacks of rows and parts. Three things keep that
workable:

- **Traits hide the implementation at run time.** `mal_traits::erased` has one
  type per component (`DynReader`, `DynPrinter`, `DynEnv`, `DynEvaluator`)
  that implements the component's trait over a trait object.
  `mal::dynamic::DynMal` is an interpreter over those: compiled once, it runs
  any combination, in every build. The `matrix` feature is now only for
  *measuring* combinations; see [Stacks](stacks.md#default-build-versus-matrix).
- **Parts compose inside a component.** `mal::parts::env` is the only place
  that expands a product (symbols × maps × hashers, 224 environments), and it
  hides the result at once.
- **Tests cover pairs.** The `pairwise` stack set has about 340 stacks in
  which every two implementations that can meet do. `cargo test -p mal --test
  stacks` compares each of them with `std`, console output included, in a few
  seconds.

## Adding a part implementation

1. If the crate is already a row, add the part next to it (`reader-logos`
   exports `LogosLexer`). Otherwise create `comparisons/<part>/<crate>/`,
   package `<part>-<crate>`, and add it to the workspace members and to the
   dependencies of `crates/mal`.
2. Implement the trait, and describe it with `part_row!`:

   ```rust
   part_row! {
       NumtoaFormat: IntFormat, "numtoa",
       &[CrateRef::new("numtoa", "0.3.1", "https://codeberg.org/mmstick/numtoa")],
       "digits into the end of a stack buffer"
   }
   ```

3. Call the shared check from a test (`mal_testkit::check_int_format`, one per
   part).
4. Add the type to its list in `crates/mal/src/parts.rs`. That makes it
   selectable, listed, and part of the `parts` and `pairwise` stack sets.

## Adding a part

A part is worth having when two implementations of a component would be the
same code apart from it. Add a variant to `mal_traits::Part`, a trait in
`mal_traits::parts` (object safe if it can be; the ones on the hot path of the
environment and evaluator are generic instead), a `std` implementation and a
check. The compiler then points at the matches that need the new variant.

## Not implemented yet

Found while looking for candidates, with what each is waiting for:

| candidate | where | needs |
|-----------|-------|-------|
| [mimalloc], [tikv-jemallocator], [snmalloc-rs] | a global allocator axis | a cargo feature per allocator, since a binary has exactly one; cuts across every row |
| [tracing] | `observer` | nothing; a span per evaluation instead of a printed line |
| [micromap] | `scope-map` | a fallback for full maps: its capacity is fixed |
| [elsa] | `scope-map` | nothing can be rebound in a `FrozenMap`, and `def!` rebinds |
| [ustr] | `symbols` | its licence (BSD-2-Clause-Patent) in `deny.toml` |
| [gxhash], [highway] | `hasher` | gxhash needs AES target features at build time |
| [miette] | `diagnostics` | miette's fancy renderer pulls in a terminal stack; the plain one is close to `caret` |
| [num-bigint], [dashu-int], [bnum], [rug] | a number part of the core | refinement 10: a number type `Value` does not fix |
| [compact_str], [smol_str], [triomphe], [thin-vec] | a string and pointer part of `Value` | `Value` generic over its representation, refinement 8 |
| a `Builder` over another value type | the reader | an evaluator that brings one; the seam is there (`PartsReader<L, B>`) |

[mimalloc]: https://crates.io/crates/mimalloc
[tikv-jemallocator]: https://crates.io/crates/tikv-jemallocator
[snmalloc-rs]: https://crates.io/crates/snmalloc-rs
[tracing]: https://crates.io/crates/tracing
[micromap]: https://crates.io/crates/micromap
[elsa]: https://crates.io/crates/elsa
[ustr]: https://crates.io/crates/ustr
[gxhash]: https://crates.io/crates/gxhash
[highway]: https://crates.io/crates/highway
[miette]: https://crates.io/crates/miette
[num-bigint]: https://crates.io/crates/num-bigint
[dashu-int]: https://crates.io/crates/dashu-int
[bnum]: https://crates.io/crates/bnum
[rug]: https://crates.io/crates/rug
[compact_str]: https://crates.io/crates/compact_str
[smol_str]: https://crates.io/crates/smol_str
[triomphe]: https://crates.io/crates/triomphe
[thin-vec]: https://crates.io/crates/thin-vec
