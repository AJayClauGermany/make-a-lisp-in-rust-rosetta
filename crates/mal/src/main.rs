//! The `mal` binary: a stepA Make-a-Lisp interpreter assembled from the
//! comparison rows, plus a listing of everything available for comparison.
//!
//! By default every component is its `std` baseline row. Rows are swapped in
//! with `--<component> <name>` (see `mal --list`), which is how the
//! conformance tests run the mal test suite against each row. The parts inside
//! a component are swapped the same way, with `--<part> <name>`. Any
//! combination runs in any build (see `mal::select`).
//!
//! Argument parsing is done by hand so that it adds nothing to the size and
//! build-time columns of the comparison tables. The binary links every row
//! so any of them can be selected at run time.

use std::io;
use std::process::ExitCode;

use line_editor_dialoguer::DialoguerEditor;
use line_editor_reedline::ReedlineEditor;
use line_editor_rustyline::RustylineEditor;
use mal::baseline::StdinLineEditor;
use mal::registry;
use mal::select::{self, Selection, Slot};
use mal_traits::{Component, Interpreter, LineEditor, ReplOutcome, run_repl, run_repl_multiline};

const USAGE: &str = "\
Usage: mal [CHOICES] [FILE [ARGS...]]
       mal --list

With no FILE, start the REPL. With FILE, run it with ARGS as *ARGV* and exit.

Rows, one per component (default std):
      --reader NAME       --printer NAME      --env NAME
      --eval NAME         --core NAME         --line-editor NAME

Parts, inside a component (default std). The parts of the reader, printer and
env belong to the row called `parts`, which naming one selects:
      --lexer NAME        --diagnostics NAME
      --int-format NAME   --escape NAME
      --symbols NAME      --scope-map NAME    --hasher NAME
      --stack-guard NAME  --observer NAME
      --clock NAME        --files NAME        --segmenter NAME
      --console NAME

Modes:
      --read-print        step1 mode: read and print without evaluating
      --multiline         keep reading while a form is unfinished

Options:
  -l, --list      List the implementations available for comparison
  -h, --help      Print this help
  -V, --version   Print the version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["-l" | "--list"] => {
            print!("{}", registry::render_table());
            return ExitCode::SUCCESS;
        }
        ["-h" | "--help"] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        ["-V" | "--version"] => {
            println!("mal {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    match parse(&args) {
        Ok((options, script)) => run(&options, script),
        Err(e) => {
            eprintln!("error: {e}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

struct Options {
    selection: Selection,
    multiline: bool,
}

/// The flags, then an optional script and its arguments.
fn parse(args: &[String]) -> Result<(Options, &[String]), String> {
    let mut options = Options {
        selection: Selection::default(),
        multiline: false,
    };
    let mut rest = args;
    while let [flag, tail @ ..] = rest {
        let Some(slug) = flag.strip_prefix("--") else {
            break;
        };
        rest = tail;
        match slug {
            "read-print" => options.selection.set_read_print(true),
            "multiline" => options.multiline = true,
            _ => {
                let slot = Slot::all()
                    .find(|slot| slot.slug() == slug)
                    .ok_or_else(|| format!("unrecognised option `{flag}`"))?;
                let [name, tail @ ..] = tail else {
                    return Err(format!("`{flag}` needs an implementation name"));
                };
                options.selection.set(slot, name);
                rest = tail;
            }
        }
    }
    Ok((options, rest))
}

fn run(options: &Options, script: &[String]) -> ExitCode {
    let selection = &options.selection;
    let multiline = options.multiline;
    if let Err(e) = check(selection, !script.is_empty()) {
        eprintln!("error: {e}");
        return ExitCode::from(2);
    }
    let argv = script.get(1..).unwrap_or_default();
    let mut interpreter = match select::build(selection, argv) {
        Ok(interpreter) => interpreter,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    if let Some(file) = script.first() {
        return run_file(interpreter.as_mut(), file);
    }
    match selection.get(Component::LineEditor) {
        "std" => repl(
            &mut StdinLineEditor::default(),
            interpreter.as_mut(),
            multiline,
        ),
        "rustyline" => match RustylineEditor::new() {
            Ok(mut editor) => repl(&mut editor, interpreter.as_mut(), multiline),
            Err(e) => {
                eprintln!("error: cannot start rustyline: {e}");
                ExitCode::FAILURE
            }
        },
        "reedline" => repl(&mut ReedlineEditor::new(), interpreter.as_mut(), multiline),
        "dialoguer" => repl(&mut DialoguerEditor::new(), interpreter.as_mut(), multiline),
        other => unreachable!("line editor `{other}` passed `check` but has no constructor"),
    }
}

/// Reject selections the binary cannot honour before doing anything: an
/// unregistered line editor, and a script run by an interpreter that does
/// not evaluate (the echo evaluator, `--read-print`).
fn check(selection: &Selection, script: bool) -> Result<(), String> {
    let editor = selection.get(Component::LineEditor);
    let registered = registry::all()
        .into_iter()
        .any(|imp| imp.component == Component::LineEditor && imp.name == editor);
    if !registered {
        return Err(format!(
            "unknown line-editor implementation `{editor}`; `mal --list` shows what is available"
        ));
    }
    if script && (selection.read_print() || selection.get(Component::Evaluator) == "echo") {
        return Err("running a FILE needs an evaluator; drop --read-print / --eval echo".into());
    }
    Ok(())
}

fn run_file(interpreter: &mut (impl Interpreter + ?Sized), file: &str) -> ExitCode {
    let escaped = file.replace('\\', "\\\\").replace('"', "\\\"");
    match interpreter.rep(&format!("(load-file \"{escaped}\")")) {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn repl<L: LineEditor>(
    editor: &mut L,
    interpreter: &mut (impl Interpreter + ?Sized),
    multiline: bool,
) -> ExitCode {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let outcome = if multiline {
        run_repl_multiline(editor, interpreter, &mut out)
    } else {
        run_repl(editor, interpreter, &mut out)
    };
    match outcome {
        Ok(ReplOutcome::EndOfInput) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
