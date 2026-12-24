//! Every stack prints exactly what the `std` stack prints.
//!
//! Rows are only interchangeable if any combination of them behaves the
//! same: a reader feeding a printer it was not written against, a core
//! namespace calling back into a different reader for `read-string`, an
//! evaluator binding parameters in a different environment. This runs one
//! transcript (definitions, the benchmark session and programs, errors, and
//! the built-ins that cross components) through each stack in process and
//! compares it, line for line, with the `std` stack's.
//!
//! It runs twice. Once over the stacks this build has monomorphised copies
//! of: `MAL_STACKS` if set (see `mal::stack::StackSet`), else the sweep, every
//! combination of rows in a `--features matrix` build, and every combination of
//! the parts inside a component in a `--features matrix-parts` build. Once with
//! everything hidden behind trait objects, which reaches the parts too:
//! `MAL_STACKS`, else every part swapped in alone and the `pairwise` set.
//! What a part does *differently* from `std` (its reason to exist) has a test
//! of its own at the end.
//!
//! Stacks containing a row that does not reach `stepA_mal` are skipped, since
//! the transcript needs all of mal. The full mal test suite runs against
//! stacks in `tests/conformance.rs`.

use std::rc::Rc;

use mal::dynamic::{self, DynMal};
use mal::interpreter::ReplError;
use mal::select::Selection;
use mal::stack::{
    self, CoreRow, EnvRow, EvalRow, PickReader, PrinterRow, ReaderRow, StackSet, StackVisitor,
};
use mal_bench::corpus;
use mal_parts::MemoryConsole;
use mal_traits::{Component, Interpreter, Part, ReaderError, Step};

/// Forms whose results depend on more than one row at once.
const CROSSING: &[&str] = &[
    // core -> reader -> printer
    r#"(pr-str (read-string "(a [b {:c \"d\\n\"}] ~e ~@f @g ^{:m 1} h)"))"#,
    r#"(str "x" 1 :k nil (list 1 "y") [2] {"z" 3})"#,
    // core -> evaluator -> env
    "(map (fn* [x] (* x x)) [1 2 3])",
    "(apply + 1 2 (list 3 4))",
    "(let* [a (atom 1)] (do (swap! a (fn* [x y] (+ x y)) 41) @a))",
    // macros and quasiquote through the evaluator and env
    "(defmacro! unless (fn* [p a b] `(if ~p ~b ~a)))",
    "(unless false 7 8)",
    // errors, rendered with the printer
    r#"(try* (throw {:k [1 "two"]}) (catch* e (pr-str e)))"#,
    "(throw (list 1 \"x\"))",
    "undefined-symbol",
    "(1 2",
    "\"unterminated",
    "{:a}",
    // deeper scopes than the programs use
    "(let* [a 1] (let* [b 2] (let* [c 3] (let* [d 4] (+ a b c d)))))",
    "(def! deep (fn* [n] (if (= n 0) 0 (+ 1 (deep (- n 1))))))",
    "(deep 200)",
    "(meta (with-meta [1] {:m true}))",
];

fn transcript_lines() -> Vec<&'static str> {
    let mut lines: Vec<&'static str> = corpus::BINDINGS.to_vec();
    lines.extend(corpus::session());
    lines.extend(corpus::PROGRAMS.iter().map(|p| p.source));
    lines.extend(CROSSING);
    lines
}

struct Transcript;

impl StackVisitor for Transcript {
    type Output = Vec<String>;

    fn visit<R: ReaderRow, P: PrinterRow, E: EnvRow, Ev: EvalRow, C: CoreRow>(self) -> Vec<String> {
        transcript(
            &mut stack::build::<R, P, E, Ev, C>(&[]),
            &transcript_lines(),
        )
    }
}

fn transcript(mal: &mut impl Interpreter<Error = ReplError>, lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match mal.rep(line) {
            Ok(Some(out)) => out,
            Ok(None) => String::new(),
            Err(e) => format!("Error: {e}"),
        })
        .collect()
}

/// The set `MAL_STACKS` names, if it is set.
fn requested() -> Option<StackSet> {
    let spec = std::env::var("MAL_STACKS").ok()?;
    if spec.trim().is_empty() {
        return None;
    }
    Some(StackSet::parse(&spec).unwrap_or_else(|e| panic!("MAL_STACKS: {e}")))
}

/// Errors from the reader carry each row's own wording, which the mal
/// suite only checks loosely (`.*(EOF|end of input|unbalanced).*`); compare
/// those by kind, everything else exactly.
fn normalise(line: &str, out: &str) -> String {
    let reader_error = matches!(line, "(1 2" | "\"unterminated" | "{:a}");
    if reader_error && out.starts_with("Error: ") {
        "Error: <reader>".to_owned()
    } else {
        out.to_owned()
    }
}

/// Run `run` over every stack that reaches `stepA_mal` and compare what it
/// returns with `expected`, one output per line.
fn compare(
    set: &StackSet,
    lines: &[&str],
    expected: &[String],
    run: impl Fn(&Selection) -> Vec<String>,
) {
    let mut checked = 0;
    let mut mismatches = Vec::new();
    for selection in set.stacks() {
        if stack::highest_step(selection) != Some(Step::Mal) {
            continue;
        }
        let got = run(selection);
        checked += 1;
        for ((line, want), have) in lines.iter().zip(expected).zip(&got) {
            if normalise(line, want) != normalise(line, have) {
                mismatches.push(format!(
                    "{}: {line}\n    std:   {want}\n    stack: {have}",
                    stack::label(selection)
                ));
            }
        }
    }
    eprintln!("checked {checked} stacks against std");
    assert!(checked > 0, "no stack reaches stepA_mal");
    assert!(
        mismatches.is_empty(),
        "{} differences:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

fn std_transcript() -> Vec<String> {
    let expected = stack::visit(&Selection::default(), Transcript).unwrap();
    for (line, out) in transcript_lines().iter().zip(&expected) {
        assert!(
            !out.starts_with("Error:") || CROSSING.contains(line),
            "the std stack fails on {line}: {out}"
        );
    }
    expected
}

/// Every combination of the parts inside one component: what the
/// `matrix-parts` feature compiles.
const PART_PRODUCTS: &str =
    "symbols=* scope-map=* hasher=* + int-format=* escape=* + lexer=* + stack-guard=*";

/// Every stack this build has a monomorphised copy of.
fn compiled() -> StackSet {
    let rows = if stack::MATRIX { "all" } else { "sweep" };
    let spec = if stack::MATRIX_PARTS {
        format!("{rows} + {PART_PRODUCTS}")
    } else {
        rows.to_owned()
    };
    StackSet::parse(&spec).expect("the specs parse")
}

/// `cargo xtask` turns on the features a set asks for, so they have to be the
/// ones that compile it.
#[test]
fn sets_know_the_features_they_need() {
    let features = |spec: &str| StackSet::parse(spec).unwrap().features();
    assert_eq!(features("sweep").unwrap(), [""; 0]);
    assert_eq!(features("reader=nom env=fnv").unwrap(), ["matrix"]);
    assert_eq!(features(PART_PRODUCTS).unwrap(), ["matrix-parts"]);
    assert_eq!(
        features(&format!("all + {PART_PRODUCTS}")).unwrap(),
        ["matrix", "matrix-parts"]
    );
    // Two components at once, or a part with nothing to measure.
    assert!(features("lexer=logos hasher=fnv").is_err());
    assert!(features("reader=nom hasher=fnv").is_err());
    assert_eq!(features("clock=jiff").unwrap_err(), "clock=jiff");
}

#[test]
fn every_compiled_stack_matches_std() {
    let set = match requested() {
        // What is not compiled is covered by the other test.
        Some(set) if !set.is_compiled() => return,
        Some(set) => set,
        None => compiled(),
    };
    assert!(set.is_compiled());
    compare(&set, &transcript_lines(), &std_transcript(), |selection| {
        stack::visit(selection, Transcript).unwrap()
    });
}

/// An interpreter with everything hidden, on a console that can be read back.
fn hidden(selection: &Selection, input: &[&str]) -> (DynMal, MemoryConsole) {
    let console = MemoryConsole::with_input(input.iter().map(|line| (*line).to_owned()));
    let mut host = dynamic::host(selection).unwrap();
    host.console = Rc::new(console.clone());
    let mal = dynamic::build_with_host(selection, &[], host).unwrap();
    (mal, console)
}

#[test]
fn every_stack_matches_std_with_its_implementations_hidden() {
    let sets = match requested() {
        Some(set) => vec![set],
        None => vec![StackSet::parts(), StackSet::pairwise()],
    };
    // Forms that reach the outside, which the other test cannot check
    // because it would have to capture the process's own stdout.
    let slurp = format!(
        "(slurp {:?})",
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mal/tests/inc.mal")
    );
    let mut lines = transcript_lines();
    lines.extend([
        r#"(do (prn "a\n" 1) (println "a\n" [1 "b"]) (readline "name? "))"#,
        r#"(readline "")"#,
        slurp.as_str(),
        r#"(try* (slurp "/no/such/file") (catch* e "caught"))"#,
        "(> (time-ms) 1700000000000)",
        r#"[(count "abc") (seq "abc")]"#,
    ]);
    let run = |selection: &Selection| {
        let (mut mal, console) = hidden(selection, &["Ada"]);
        let mut out = transcript(&mut mal, &lines);
        out.push(console.take_output());
        out
    };

    let expected = run(&Selection::default());
    let std = std_transcript();
    assert_eq!(
        expected[..std.len()],
        std,
        "hiding the std rows changes them"
    );
    assert_eq!(
        expected[std.len()..],
        [
            "\"Ada\"",
            "nil",
            &format!(
                "{:?}",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/mal/tests/inc.mal"
                ))
            ),
            "\"caught\"",
            "true",
            r#"[3 ("a" "b" "c")]"#,
            "\"a\\n\" 1\na\n [1 b]\nname? ",
        ]
    );

    // One more output than forms: the console, named for the report.
    let mut named = lines.clone();
    named.push("<console>");
    for set in &sets {
        compare(set, &named, &expected, run);
    }
}

fn with(part: Part, name: &str) -> Selection {
    let mut selection = Selection::default();
    selection.set(part, name);
    selection
}

const DEEP: &str = "(def! deep (fn* [n] (if (= n 0) 0 (+ 1 (deep (- n 1))))))";

#[test]
fn a_depth_limit_makes_runaway_recursion_catchable() {
    let run = || {
        let (mut mal, _) = hidden(&with(Part::StackGuard, "limit"), &[]);
        mal.rep(DEEP).unwrap();
        let caught = mal
            .rep(r#"(try* (deep 1000000) (catch* e (str "caught: " e)))"#)
            .unwrap()
            .unwrap();
        assert!(caught.starts_with("\"caught: "), "{caught}");
        // And the interpreter is as good as new afterwards.
        assert_eq!(mal.rep("(deep 100)").unwrap().as_deref(), Some("100"));
    };
    // The main thread's usual stack, which is what the binary runs on.
    let thread = std::thread::Builder::new().stack_size(8 << 20);
    thread.spawn(run).unwrap().join().unwrap();
}

#[test]
fn a_growing_stack_recurses_past_the_thread_stack() {
    let (mut mal, _) = hidden(&with(Part::StackGuard, "stacker"), &[]);
    mal.rep(DEEP).unwrap();
    // Several times what the 2 MiB of a test thread can hold.
    assert_eq!(mal.rep("(deep 20000)").unwrap().as_deref(), Some("20000"));
}

#[test]
fn debug_eval_prints_through_the_chosen_printer_and_console() {
    let mut selection = with(Part::Observer, "debug-eval");
    selection.set(Component::Printer, "itoa");
    let (mut mal, console) = hidden(&selection, &[]);
    mal.rep("(+ 1 2)").unwrap();
    assert_eq!(console.take_output(), "");
    mal.rep("(let* [DEBUG-EVAL true] (+ 1 \"x\"))").unwrap_err();
    let out = console.take_output();
    assert!(out.starts_with("EVAL: (+ 1 \"x\")\n"), "{out}");
}

#[test]
fn graphemes_count_what_a_reader_sees() {
    // A flag is two code points and one character.
    let count = "(count \"\u{1F1E9}\u{1F1EA}\")";
    for (name, expected) in [("std", "2"), ("unicode-segmentation", "1")] {
        let (mut mal, _) = hidden(&with(Part::Segmenter, name), &[]);
        assert_eq!(mal.rep(count).unwrap().as_deref(), Some(expected), "{name}");
    }
}

/// Whether a reader row knows where in the input it found a mistake.
struct KnowsWhere(&'static str);

impl PickReader for KnowsWhere {
    type Output = bool;
    fn reader<R: ReaderRow>(self) -> bool {
        match R::default().read_str(self.0) {
            Ok(_) => panic!("`{}` is not a syntax error", self.0),
            Err(e) => e.offset().is_some(),
        }
    }
}

#[test]
fn diagnostics_show_the_source_when_the_reader_knows_where() {
    const WRONG: &str = "(first [1 2)";
    for reader in stack::names(Component::Reader.into(), Step::Mal) {
        let knows = stack::pick_reader(reader, KnowsWhere(WRONG)).unwrap();
        let mut plain = None;
        for diagnostics in stack::names(Part::Diagnostics.into(), Step::Mal) {
            let mut selection = with(Part::Diagnostics, diagnostics);
            selection.set(Component::Reader, reader);
            let (mut mal, _) = hidden(&selection, &[]);
            let shown = mal.rep(WRONG).unwrap_err().0;
            if knows && diagnostics != "std" {
                assert!(shown.contains(WRONG), "{reader}/{diagnostics}: {shown}");
            }
            // Inside a program a syntax error is a mal value: the reader's
            // own message, whatever shows errors at the prompt.
            let caught = mal
                .rep(r#"(try* (read-string "(1") (catch* e e))"#)
                .unwrap();
            assert_eq!(&caught, plain.get_or_insert(caught.clone()));
        }
    }
}
