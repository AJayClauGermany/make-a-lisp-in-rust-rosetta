//! Probes: for each subject, a generated binary that is the REPL with that
//! one implementation swapped in and `std` everywhere else.
//!
//! `mal` links every row, so its size, memory and start-up say nothing about
//! any of them. A probe depends on the `std` packages and one other, and
//! includes the interpreter's source rather than the `mal` crate, so what it
//! weighs beyond the `std` probe is what the implementation adds.
//!
//! The packages are written to `target/measure/probes/` as a workspace of
//! their own, with a copy of `Cargo.lock` and of the release profile.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use mal_traits::{Component, Part};

use super::{Context, succeed};
use crate::Result;
use crate::subject::{Slot, Subject};

/// The packages every probe is built from.
const BASE: [(&str, &str); 8] = [
    ("mal-traits", "crates/mal-traits"),
    ("mal-types", "crates/mal-types"),
    ("mal-parts", "crates/mal-parts"),
    ("reader-std", "comparisons/reader/std"),
    ("printer-std", "comparisons/printer/std"),
    ("env-std", "comparisons/env/std"),
    ("eval-std", "comparisons/eval/std"),
    ("core-std", "comparisons/core/std"),
];

/// Set to a path, this makes a probe copy its `/proc/self/status` there before
/// it exits, which is how its peak memory is read.
pub const STATUS_VAR: &str = "MAL_PROBE_STATUS";

/// The generated workspace.
pub struct Probes<'a> {
    context: &'a Context,
    dir: PathBuf,
}

/// The expressions a probe's `main` is put together from.
struct Wiring {
    reader: String,
    printer: String,
    env: String,
    evaluator: String,
    host: String,
    diagnostics: Option<String>,
    editor: String,
}

impl Default for Wiring {
    fn default() -> Self {
        Self {
            reader: "reader_std::StdReader".to_owned(),
            printer: "printer_std::StdPrinter".to_owned(),
            env: "env_std::StdEnv::<Value>::default()".to_owned(),
            evaluator: "eval_std::StdEvaluator::new()".to_owned(),
            host: "Host::default()".to_owned(),
            diagnostics: None,
            editor: "baseline::StdinLineEditor::default()".to_owned(),
        }
    }
}

/// The `std` choice for the type parameters of `PartsEnv`.
const ENV_PARTS: [(Part, &str); 3] = [
    (Part::Symbols, "OwnedSymbols"),
    (Part::ScopeMap, "StdScope"),
    (Part::Hasher, "SipHasher"),
];

impl Wiring {
    fn of(subject: &Subject) -> Result<Self> {
        let mut wiring = Self::default();
        match subject.slot {
            Slot::Component(component) => {
                let ty = || {
                    mal::stack::row_type(component, subject.name)
                        .ok_or_else(|| format!("{} has no type to build", subject.id()))
                };
                match component {
                    Component::Reader => wiring.reader = make(ty()?),
                    Component::Printer => wiring.printer = make(ty()?),
                    Component::Env => wiring.env = make(ty()?),
                    Component::LineEditor => wiring.editor = match subject.name {
                        "std" => wiring.editor,
                        "rustyline" => {
                            "line_editor_rustyline::RustylineEditor::new().expect(\"a terminal\")"
                                .to_owned()
                        }
                        "reedline" => "line_editor_reedline::ReedlineEditor::new()".to_owned(),
                        "dialoguer" => "line_editor_dialoguer::DialoguerEditor::new()".to_owned(),
                        other => {
                            return Err(format!(
                                    "line editor `{other}` has no constructor in xtask/src/measure/probe.rs"
                                )
                                .into());
                        }
                    },
                    // There is only `std`, or `echo`, which is handled apart.
                    _ if subject.is_baseline() => {}
                    other => {
                        return Err(format!(
                            "xtask/src/measure/probe.rs cannot build a {other} other than std yet"
                        )
                        .into());
                    }
                }
            }
            Slot::Part(part) => wiring.set_part(part, subject)?,
        }
        Ok(wiring)
    }

    fn set_part(&mut self, part: Part, subject: &Subject) -> Result<()> {
        let ty = mal::parts::part_type(part, subject.name)
            .ok_or_else(|| format!("{} has no type to build", subject.id()))?;
        let host = |field: &str| {
            format!(
                "Host {{ {field}: Rc::new({}), ..Host::default() }}",
                make(ty)
            )
        };
        match part {
            Part::Lexer => self.reader = format!("PartsReader::new({}, SharedBuilder)", make(ty)),
            Part::Diagnostics => self.diagnostics = Some(make(ty)),
            Part::IntFormat => {
                self.printer = format!("PartsPrinter::new({}, CharEscape)", make(ty));
            }
            Part::Escape => {
                self.printer = format!("PartsPrinter::new(StdIntFormat, {})", make(ty));
            }
            Part::Symbols | Part::ScopeMap | Part::Hasher => {
                let types = ENV_PARTS.map(|(p, std)| if p == part { ty } else { std });
                self.env = format!("PartsEnv::<Value, {}>::new()", types.join(", "));
            }
            Part::StackGuard => {
                self.evaluator = format!(
                    "eval_std::StdEvaluator::with_parts({}, NoObserver)",
                    make(ty)
                );
            }
            Part::Observer => {
                let observer = match subject.name {
                    "std" => "NoObserver",
                    _ => "DebugEval::new(printer_std::StdPrinter, StdConsole)",
                };
                self.evaluator = format!("eval_std::StdEvaluator::with_parts(NoGuard, {observer})");
            }
            Part::Clock => self.host = host("clock"),
            Part::Files => self.host = host("files"),
            Part::Segmenter => self.host = host("segmenter"),
            Part::Console => self.host = host("console"),
            other => return Err(format!("probes do not know the part {other}").into()),
        }
        Ok(())
    }

    fn interpreter(&self) -> String {
        let mut out = format!(
            "    let reader = Rc::new({});\n    let printer = {};\n    let host = {};\n",
            self.reader, self.printer, self.host
        );
        out.push_str(
            "    let core = core_std::StdCore::new(printer.clone(), Rc::clone(&reader), host);\n",
        );
        let _ = writeln!(
            out,
            "    let mut mal = interpreter::Mal::new(reader, printer, {}, {}, &core, &[]);",
            self.evaluator, self.env
        );
        if let Some(diagnostics) = &self.diagnostics {
            let _ = writeln!(
                out,
                "    let mut mal = mal.with_diagnostics(Rc::new({diagnostics}));"
            );
            out = out.replace("let mut mal = interpreter", "let mal = interpreter");
        }
        out
    }
}

/// A default value of a type as the registry spells it.
fn make(ty: &str) -> String {
    format!("<{ty}>::default()")
}

/// The package name of a subject's probe.
pub fn package(subject: &Subject) -> String {
    format!("probe-{}-{}", subject.slot, subject.name)
}

impl<'a> Probes<'a> {
    /// Write the probes of every subject.
    pub fn generate(context: &'a Context) -> Result<Self> {
        let dir = context.target.join("measure").join("probes");
        fs::create_dir_all(&dir)?;
        fs::copy(context.root.join("Cargo.lock"), dir.join("Cargo.lock"))?;
        let mut members = String::new();
        for subject in &context.subjects {
            let name = package(subject);
            let _ = writeln!(members, "    \"{name}\",");
            let src = dir.join(&name).join("src");
            fs::create_dir_all(&src)?;
            write_if_changed(&src.join("main.rs"), &source(context, subject)?)?;
            write_if_changed(
                &dir.join(&name).join("Cargo.toml"),
                &manifest(context, subject),
            )?;
        }
        let root = fs::read_to_string(context.root.join("Cargo.toml"))?;
        let profile = root
            .find("[profile.release]")
            .map(|at| &root[at..])
            .ok_or("the workspace has no release profile")?;
        write_if_changed(
            &dir.join("Cargo.toml"),
            &format!("[workspace]\nresolver = \"3\"\nmembers = [\n{members}]\n\n{profile}"),
        )?;
        Ok(Self { context, dir })
    }

    /// Call `f` for every subject, several at a time, and return the results in
    /// the subjects' order. Each worker has a target directory of its own,
    /// because cargo locks it; a subject always gets the same one.
    pub fn each<T: Send>(
        &self,
        f: impl Fn(&Worker, &Subject) -> Result<T> + Sync,
    ) -> Result<Vec<T>> {
        let workers = std::thread::available_parallelism().map_or(1, usize::from);
        let subjects = &self.context.subjects;
        let (cargo, dir) = (&self.context.cargo, &self.dir);
        let mut results: Vec<(usize, std::result::Result<T, String>)> =
            std::thread::scope(|scope| {
                let threads: Vec<_> = (0..workers)
                    .map(|n| {
                        let f = &f;
                        scope.spawn(move || {
                            let worker = Worker {
                                cargo: cargo.clone(),
                                dir: dir.clone(),
                                target: dir.join(format!("target-{n}")),
                            };
                            subjects
                                .iter()
                                .enumerate()
                                .skip(n)
                                .step_by(workers)
                                .map(|(i, s)| (i, f(&worker, s).map_err(|e| e.to_string())))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                threads
                    .into_iter()
                    .flat_map(|thread| thread.join().expect("a worker panicked"))
                    .collect()
            });
        results.sort_by_key(|(i, _)| *i);
        results
            .into_iter()
            .map(|(_, result)| result.map_err(Into::into))
            .collect()
    }
}

/// Builds probes in a target directory of its own.
pub struct Worker {
    cargo: OsString,
    dir: PathBuf,
    target: PathBuf,
}

impl Worker {
    /// A cargo command in the generated workspace.
    pub fn cargo(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.cargo);
        command
            .args(args)
            .current_dir(&self.dir)
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TARGET_DIR", &self.target);
        command
    }

    /// Build the release probe of `subject` and return the executable. One
    /// package per call, or cargo would merge the features they ask for.
    pub fn build(&self, subject: &Subject) -> Result<PathBuf> {
        let name = package(subject);
        succeed(&mut self.cargo(&["build", "--release", "--package", &name]))?;
        Ok(self.target.join("release").join(name))
    }
}

/// Leave files alone that are already right, so nothing is rebuilt for them.
fn write_if_changed(path: &std::path::Path, text: &str) -> Result<()> {
    if fs::read_to_string(path).is_ok_and(|current| current == text) {
        return Ok(());
    }
    fs::write(path, text)?;
    Ok(())
}

fn manifest(context: &Context, subject: &Subject) -> String {
    let mut out = format!(
        "[package]\nname = \"{}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[dependencies]\n",
        package(subject)
    );
    let mut depend = |name: &str, dir: &std::path::Path| {
        let _ = writeln!(out, "{name} = {{ path = {:?} }}", dir.display().to_string());
    };
    for (name, dir) in BASE {
        depend(name, &context.root.join(dir));
    }
    if let Some(own) = &subject.package {
        if BASE.iter().all(|(name, _)| *name != own.name) {
            depend(&own.name, &own.dir);
        }
    }
    out
}

fn source(context: &Context, subject: &Subject) -> Result<String> {
    let mal = context.root.join("crates/mal/src");
    let echo = subject.id() == "eval/echo";
    let (interpreter, editor) = if echo {
        (
            "    let mut mal = baseline::EchoInterpreter;\n".to_owned(),
            Wiring::default().editor,
        )
    } else {
        let wiring = Wiring::of(subject)?;
        (wiring.interpreter(), wiring.editor)
    };
    Ok(format!(
        "//! Generated by `cargo xtask measure`; see xtask/src/measure/probe.rs.\n\
         #![allow(dead_code, unused_imports)]\n\n\
         #[path = {:?}]\nmod baseline;\n#[path = {:?}]\nmod interpreter;\n\n\
         use std::rc::Rc;\n\nuse mal_parts::*;\nuse mal_types::Value;\n\n\
         fn main() {{\n{interpreter}    let mut editor = {editor};\n    \
         let result = mal_traits::run_repl(&mut editor, &mut mal, &mut std::io::stdout().lock());\n    \
         if let Some(path) = std::env::var_os({STATUS_VAR:?}) {{\n        \
         let _ = std::fs::copy(\"/proc/self/status\", path);\n    }}\n    \
         if result.is_err() {{\n        std::process::exit(1);\n    }}\n}}\n",
        mal.join("baseline.rs").display().to_string(),
        mal.join("interpreter.rs").display().to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_root;

    /// A subject without wiring would otherwise only be noticed by whoever
    /// next measures everything.
    #[test]
    fn every_subject_can_be_wired() {
        for subject in Subject::all(&workspace_root()).unwrap() {
            if subject.id() != "eval/echo" {
                Wiring::of(&subject).unwrap_or_else(|e| panic!("{}: {e}", subject.id()));
            }
        }
    }
}
