//! Choosing rows and parts at run time: `mal --reader nom --hasher ahash`
//! runs the full interpreter with the `nom` reader row, the `ahash` hasher in
//! the environment and `std` everywhere else.
//!
//! Any combination runs in any build. A stack this build has a monomorphised
//! copy of ([`stack::is_compiled`]) uses it; every other one is put together
//! from trait objects by [`crate::dynamic`].

use std::fmt;

use mal_traits::{Component, Implementation, Interpreter, Part, PartImplementation};

use crate::baseline::EchoInterpreter;
use crate::dynamic;
use crate::interpreter::{ReadPrint, ReplError};
use crate::stack::{self, CoreRow, EnvRow, EvalRow, PrinterRow, ReaderRow, StackVisitor};

/// An interpreter chosen at run time.
pub type DynInterpreter = Box<dyn Interpreter<Error = ReplError>>;

/// Something a [`Selection`] has a choice for: a component, or a part of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    /// A whole component; filled by a row.
    Component(Component),
    /// A part inside a component; filled by a part implementation.
    Part(Part),
}

impl Slot {
    /// Every slot: the components, then the parts.
    pub fn all() -> impl Iterator<Item = Slot> {
        Component::ALL
            .into_iter()
            .map(Slot::Component)
            .chain(Part::ALL.into_iter().map(Slot::Part))
    }

    /// The component's or part's slug, which no two slots share.
    pub const fn slug(self) -> &'static str {
        match self {
            Slot::Component(component) => component.slug(),
            Slot::Part(part) => part.slug(),
        }
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

impl From<Component> for Slot {
    fn from(component: Component) -> Self {
        Slot::Component(component)
    }
}

impl From<Part> for Slot {
    fn from(part: Part) -> Self {
        Slot::Part(part)
    }
}

/// What to use for each component and part, by implementation name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    rows: [String; Component::ALL.len()],
    parts: [String; Part::ALL.len()],
    read_print: bool,
}

impl Default for Selection {
    /// `std` for everything.
    fn default() -> Self {
        Self {
            rows: Component::ALL.map(|_| String::from("std")),
            parts: Part::ALL.map(|_| String::from("std")),
            read_print: false,
        }
    }
}

impl Selection {
    /// The selection that runs `imp` with `std` rows for everything else.
    pub fn for_implementation(imp: &Implementation) -> Self {
        let mut selection = Self::default();
        selection.set(imp.component, imp.name);
        selection
    }

    /// The selection that runs `imp` on the row that takes it, with `std`
    /// everywhere else.
    pub fn for_part(imp: &PartImplementation) -> Self {
        let mut selection = Self::default();
        selection.set(imp.part, imp.name);
        selection
    }

    /// Use `name` for a component or part.
    ///
    /// Choosing a part other than `std` also moves its component from the
    /// `std` row to the one that takes the part, if that is another
    /// ([`stack::row_taking`]). A row chosen explicitly is left alone;
    /// [`stack::check`] reports the ones that do not go together.
    pub fn set(&mut self, slot: impl Into<Slot>, name: &str) {
        let slot = slot.into();
        if let Slot::Part(part) = slot {
            let component_is_std = self.get(part.component()) == "std";
            match stack::row_taking(part) {
                Some(row) if name != "std" && component_is_std => self.set(part.component(), row),
                _ => {}
            }
        }
        name.clone_into(match slot {
            Slot::Component(component) => &mut self.rows[index(&Component::ALL, component)],
            Slot::Part(part) => &mut self.parts[index(&Part::ALL, part)],
        });
    }

    /// What is chosen for a component or part.
    pub fn get(&self, slot: impl Into<Slot>) -> &str {
        match slot.into() {
            Slot::Component(component) => &self.rows[index(&Component::ALL, component)],
            Slot::Part(part) => &self.parts[index(&Part::ALL, part)],
        }
    }

    /// Run as `step1_read_print`: read and print, without evaluating. The
    /// step1 tests check the reader and printer alone, so this composes
    /// with any reader or printer but not with another evaluator row; parts
    /// of the evaluator and the core namespace have nothing to do.
    pub fn set_read_print(&mut self, read_print: bool) {
        self.read_print = read_print;
    }

    /// Whether [`set_read_print`](Self::set_read_print) is on.
    pub fn read_print(&self) -> bool {
        self.read_print
    }

    /// The command-line flags that reproduce this selection, e.g.
    /// `["--reader", "nom"]`. `std` needs no flag.
    pub fn to_args(&self) -> Vec<String> {
        let mut args: Vec<String> = Slot::all()
            .filter(|slot| self.get(*slot) != "std")
            .flat_map(|slot| [format!("--{slot}"), self.get(slot).to_owned()])
            .collect();
        if self.read_print {
            args.push("--read-print".to_owned());
        }
        args
    }
}

fn index<T: PartialEq + Copy>(all: &[T], item: T) -> usize {
    all.iter()
        .position(|other| *other == item)
        .expect("ALL lists every variant")
}

/// Build the interpreter for `selection`, with `argv` as `*ARGV*`. The line
/// editor is not part of the interpreter; see the binary.
pub fn build(selection: &Selection, argv: &[String]) -> Result<DynInterpreter, String> {
    let evaluator = selection.get(Component::Evaluator);
    if evaluator == "echo" {
        let mut others: Vec<String> = stack::changed(selection)
            .into_iter()
            .filter(|slot| *slot != Slot::Component(Component::Evaluator))
            .map(|slot| format!("--{slot} {}", selection.get(slot)))
            .collect();
        if selection.read_print {
            others.push("--read-print".to_owned());
        }
        if !others.is_empty() {
            return Err(format!(
                "the echo evaluator reads, evaluates and prints nothing, so it takes no other rows; got {}",
                others.join(" ")
            ));
        }
        return Ok(Box::new(Echo));
    }
    stack::check(selection).map_err(|e| e.to_string())?;
    if selection.read_print && evaluator != "std" {
        return Err(format!(
            "--read-print replaces the evaluator, so it cannot be combined with --eval {evaluator}"
        ));
    }
    if !stack::is_compiled(selection) {
        return if selection.read_print {
            dynamic::read_print(selection).map(|i| Box::new(i) as DynInterpreter)
        } else {
            dynamic::build(selection, argv).map(|i| Box::new(i) as DynInterpreter)
        }
        .map_err(|e| e.to_string());
    }
    stack::visit(
        selection,
        Build {
            argv,
            read_print: selection.read_print,
        },
    )
    .map_err(|e| e.to_string())
}

/// Builds the interpreter for the rows it is visited with.
struct Build<'a> {
    argv: &'a [String],
    read_print: bool,
}

impl StackVisitor for Build<'_> {
    type Output = DynInterpreter;

    fn visit<R: ReaderRow, P: PrinterRow, E: EnvRow, Ev: EvalRow, C: CoreRow>(
        self,
    ) -> DynInterpreter {
        if self.read_print {
            Box::new(ReadPrint::new(R::default(), P::default()))
        } else {
            Box::new(stack::build::<R, P, E, Ev, C>(self.argv))
        }
    }
}

/// [`EchoInterpreter`] with the error type the other interpreters share.
struct Echo;

impl Interpreter for Echo {
    type Error = ReplError;

    fn rep(&mut self, line: &str) -> Result<Option<String>, ReplError> {
        match EchoInterpreter.rep(line) {
            Ok(printed) => Ok(printed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry;

    #[test]
    fn every_registered_row_can_be_built() {
        for imp in registry::all() {
            let selection = Selection::for_implementation(imp);
            if imp.component == Component::LineEditor {
                continue;
            }
            assert!(
                build(&selection, &[]).is_ok(),
                "{}/{} is registered but cannot be selected",
                imp.component,
                imp.name
            );
        }
        for part in registry::parts() {
            let built = build(&Selection::for_part(part), &[]);
            assert!(
                built.is_ok(),
                "{}/{} is registered but cannot be selected",
                part.part,
                part.name
            );
        }
    }

    #[test]
    fn any_combination_runs() {
        let mut selection = Selection::default();
        selection.set(Component::Reader, "nom");
        selection.set(Component::Env, "fnv");
        selection.set(Part::Escape, "memchr");
        assert_eq!(
            selection.to_args(),
            [
                "--reader",
                "nom",
                "--printer",
                "parts",
                "--env",
                "fnv",
                "--escape",
                "memchr"
            ]
        );
        let mut mal = build(&selection, &[]).unwrap();
        assert_eq!(mal.rep("(+ 1 2)").unwrap().as_deref(), Some("3"));

        selection.set_read_print(true);
        let mut read_print = build(&selection, &[]).unwrap();
        assert_eq!(
            read_print.rep("(+ 1 2)").unwrap().as_deref(),
            Some("(+ 1 2)")
        );
        // Parts with nothing to do are ignored, unlike a whole evaluator.
        selection.set(Part::StackGuard, "limit");
        selection.set(Part::Clock, "jiff");
        assert!(build(&selection, &[]).is_ok());
    }

    #[test]
    fn echo_takes_no_other_rows() {
        let mut selection = Selection::default();
        selection.set(Component::Evaluator, "echo");
        assert!(build(&selection, &[]).is_ok());
        selection.set(Component::Reader, "nom");
        let err = build(&selection, &[]).err().unwrap();
        assert!(err.contains("--reader nom"), "{err}");
    }

    #[test]
    fn unknown_rows_are_reported() {
        let mut selection = Selection::default();
        selection.set(Component::Printer, "nope");
        let err = build(&selection, &[]).err().unwrap();
        assert_eq!(
            err,
            "unknown printer implementation `nope`; `mal --list` shows what is available"
        );
    }
}
