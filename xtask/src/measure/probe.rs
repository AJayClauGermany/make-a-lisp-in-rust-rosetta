//! Probes: for each target, a generated binary that is the REPL with that one
//! implementation, or that stack, swapped in and `std` everywhere else.
//!
//! `mal` links every row, so its size, memory and start-up say nothing about
//! any of them. A probe depends on the `std` packages and its own, and
//! includes the interpreter's source rather than the `mal` crate, so what it
//! weighs beyond the `std` probe is what they add.
//!
//! The packages are written to `target/measure/probes/` as a workspace of
//! their own, with a copy of `Cargo.lock` and of the release profile.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use mal::select::Selection;
use mal_traits::{Component, Part};

use super::{Context, in_parallel, succeed};
use crate::Result;
use crate::subject::Target;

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

impl Wiring {
    fn of(selection: &Selection) -> Result<Self> {
        let mut wiring = Self::default();
        let row = |component: Component| -> Result<Option<String>> {
            let name = selection.get(component);
            if name == "std" {
                return Ok(None);
            }
            mal::stack::row_type(component, name)
                .map(|ty| Some(make(ty)))
                .ok_or_else(|| format!("{component}/{name} has no type to build").into())
        };
        let part = |part: Part| -> Result<&'static str> {
            let name = selection.get(part);
            mal::parts::part_type(part, name)
                .ok_or_else(|| format!("{part}/{name} has no type to build").into())
        };
        let swapped = |parts: &[Part]| parts.iter().any(|part| selection.get(*part) != "std");

        if let Some(reader) = row(Component::Reader)? {
            wiring.reader = reader;
        }
        if swapped(&[Part::Lexer]) {
            wiring.reader = format!(
                "PartsReader::new({}, SharedBuilder)",
                make(part(Part::Lexer)?)
            );
        }
        if let Some(printer) = row(Component::Printer)? {
            wiring.printer = printer;
        }
        if swapped(&[Part::IntFormat, Part::Escape]) {
            wiring.printer = format!(
                "PartsPrinter::new({}, {})",
                make(part(Part::IntFormat)?),
                make(part(Part::Escape)?)
            );
        }
        if let Some(env) = row(Component::Env)? {
            wiring.env = env;
        }
        let env_parts = [Part::Symbols, Part::ScopeMap, Part::Hasher];
        if swapped(&env_parts) {
            let types = env_parts
                .iter()
                .map(|p| part(*p))
                .collect::<Result<Vec<_>>>()?;
            wiring.env = format!("PartsEnv::<Value, {}>::new()", types.join(", "));
        }
        // There is only `std`, or `echo`, which is handled apart.
        for component in [Component::Evaluator, Component::Core] {
            if selection.get(component) != "std" {
                return Err(format!(
                    "xtask/src/measure/probe.rs cannot build a {component} other than std yet"
                )
                .into());
            }
        }
        let observer = match selection.get(Part::Observer) {
            "std" => "NoObserver",
            _ => "DebugEval::new(printer.clone(), StdConsole)",
        };
        if swapped(&[Part::StackGuard, Part::Observer]) {
            wiring.evaluator = format!(
                "eval_std::StdEvaluator::with_parts({}, {observer})",
                make(part(Part::StackGuard)?)
            );
        }
        if swapped(&[Part::Diagnostics]) {
            wiring.diagnostics = Some(make(part(Part::Diagnostics)?));
        }
        let mut host = String::new();
        for field in [Part::Clock, Part::Files, Part::Segmenter, Part::Console] {
            if swapped(&[field]) {
                let _ = write!(host, "{field}: Rc::new({}), ", make(part(field)?));
            }
        }
        if !host.is_empty() {
            wiring.host = format!("Host {{ {host}..Host::default() }}");
        }
        match selection.get(Component::LineEditor) {
            "std" => {}
            "rustyline" => {
                "line_editor_rustyline::RustylineEditor::new().expect(\"a terminal\")"
                    .clone_into(&mut wiring.editor);
            }
            "reedline" => {
                "line_editor_reedline::ReedlineEditor::new()".clone_into(&mut wiring.editor);
            }
            "dialoguer" => {
                "line_editor_dialoguer::DialoguerEditor::new()".clone_into(&mut wiring.editor);
            }
            other => {
                return Err(format!(
                    "line editor `{other}` has no constructor in xtask/src/measure/probe.rs"
                )
                .into());
            }
        }
        Ok(wiring)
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

/// The package name of a target's probe.
pub fn package(target: &Target) -> String {
    let id = target.id.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    format!("probe-{id}")
}

impl<'a> Probes<'a> {
    /// Write the probes of every target.
    pub fn generate(context: &'a Context) -> Result<Self> {
        let dir = context.target.join("measure").join("probes");
        fs::create_dir_all(&dir)?;
        fs::copy(context.root.join("Cargo.lock"), dir.join("Cargo.lock"))?;
        let mut members = String::new();
        for target in &context.targets {
            let name = package(target);
            let _ = writeln!(members, "    \"{name}\",");
            let src = dir.join(&name).join("src");
            fs::create_dir_all(&src)?;
            write_if_changed(&src.join("main.rs"), &source(context, target)?)?;
            write_if_changed(
                &dir.join(&name).join("Cargo.toml"),
                &manifest(context, target),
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

    /// Call `f` for every target, several at a time, and return the results in
    /// the targets' order. Each worker has a target directory of its own,
    /// because cargo locks it; within a run a target always gets the same one.
    pub fn each<T: Send>(
        &self,
        f: impl Fn(&Worker, &Target) -> Result<T> + Sync,
    ) -> Result<Vec<T>> {
        self.workers(&self.context.targets, f)
    }

    /// The same for packages the probes are built from.
    pub fn packages<T: Send>(
        &self,
        names: &[&str],
        f: impl Fn(&Worker, &str) -> Result<T> + Sync,
    ) -> Result<Vec<T>> {
        self.workers(names, |worker, name| f(worker, name))
    }

    fn workers<I: Sync, T: Send>(
        &self,
        items: &[I],
        f: impl Fn(&Worker, &I) -> Result<T> + Sync,
    ) -> Result<Vec<T>> {
        let (cargo, dir) = (&self.context.cargo, &self.dir);
        in_parallel(items, |n, item| {
            let worker = Worker {
                cargo: cargo.clone(),
                dir: dir.clone(),
                target: dir.join(format!("target-{n}")),
            };
            f(&worker, item)
        })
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

    /// Build the release probe of `target` and return the executable. One
    /// package per call, or cargo would merge the features they ask for.
    pub fn build(&self, target: &Target) -> Result<PathBuf> {
        let name = package(target);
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

fn manifest(context: &Context, target: &Target) -> String {
    let mut out = format!(
        "[package]\nname = \"{}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[dependencies]\n",
        package(target)
    );
    let mut depend = |name: &str, dir: &std::path::Path| {
        let _ = writeln!(out, "{name} = {{ path = {:?} }}", dir.display().to_string());
    };
    for (name, dir) in BASE {
        depend(name, &context.root.join(dir));
    }
    for own in &target.packages {
        if BASE.iter().all(|(name, _)| *name != own.name) {
            depend(&own.name, &own.dir);
        }
    }
    out
}

fn source(context: &Context, target: &Target) -> Result<String> {
    let mal = context.root.join("crates/mal/src");
    let (interpreter, editor) = if target.is_echo() {
        (
            "    let mut mal = baseline::EchoInterpreter;\n".to_owned(),
            Wiring::default().editor,
        )
    } else {
        let wiring = Wiring::of(&target.selection)?;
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
    use crate::subject::Subject;
    use crate::workspace_root;

    /// A subject without wiring would otherwise only be noticed by whoever
    /// next measures everything.
    #[test]
    fn every_subject_can_be_wired() {
        for subject in Subject::all(&workspace_root()).unwrap() {
            let target = Target::alone(&subject);
            if !target.is_echo() {
                Wiring::of(&target.selection).unwrap_or_else(|e| panic!("{}: {e}", target.id));
            }
        }
    }

    #[test]
    fn stacks_are_wired_from_all_their_slots() {
        let selection = mal::stack::from_label(
            "reader=nom,printer=parts,env=parts,escape=memchr,scope-map=btree,hasher=fnv",
        )
        .unwrap();
        let wiring = Wiring::of(&selection).unwrap();
        assert!(wiring.reader.contains("NomReader"));
        assert!(wiring.printer.contains("StdIntFormat") && wiring.printer.contains("MemchrEscape"));
        assert!(wiring.env.contains("OwnedSymbols"));
        assert!(wiring.env.contains("BTreeScope") && wiring.env.contains("FnvHasher"));
        assert_eq!(wiring.evaluator, Wiring::default().evaluator);
    }
}
