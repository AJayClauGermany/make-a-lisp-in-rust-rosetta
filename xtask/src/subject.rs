//! What is measured: each row and each part alone, with `std` for the rest, or
//! stacks of several of them.

use std::fs;
use std::path::{Path, PathBuf};

use mal::select::Selection;
use mal::stack::{self, StackSet};
use mal_traits::{Component, CrateRef, Part, Step};

use crate::Result;
use crate::chart::BASELINE;
use crate::report::STACK;

/// One implementation of a component or part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    /// The component or part.
    pub slot: Slot,
    /// The implementation's name in that slot.
    pub name: &'static str,
    /// The crates it is there to compare, headline crate first.
    pub crates: &'static [CrateRef],
    /// The package it lives in, or `None` for the baselines inside `mal`.
    pub package: Option<Package>,
}

/// A component or a part.
pub use mal::select::Slot;

/// A workspace package.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Package {
    /// The package name.
    pub name: String,
    /// Its directory.
    pub dir: PathBuf,
}

/// The package of the glue between parts, and of every part without a crate.
pub const PARTS_PACKAGE: &str = "mal-parts";

impl Subject {
    /// Every registered row and part, grouped by slot with `std` first.
    pub fn all(root: &Path) -> Result<Vec<Subject>> {
        let rows = mal::registry::all()
            .into_iter()
            .map(|imp| (Slot::Component(imp.component), imp.name, imp.crates));
        let parts = mal::registry::parts()
            .into_iter()
            .map(|imp| (Slot::Part(imp.part), imp.name, imp.crates));
        let mut subjects = rows
            .chain(parts)
            .map(|(slot, name, crates)| {
                Ok(Subject {
                    slot,
                    name,
                    crates,
                    package: package(root, slot, name, crates)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let order: Vec<Slot> = Slot::all().collect();
        subjects.sort_by_key(|s| order.iter().position(|slot| *slot == s.slot));
        Ok(subjects)
    }

    /// `<slot>/<name>`, as in benchmark ids.
    pub fn id(&self) -> String {
        format!("{}/{}", self.slot, self.name)
    }

    /// Whether this is what the rest of its slot is compared with.
    pub fn is_baseline(&self) -> bool {
        self.name == BASELINE
    }
}

/// One interpreter to build and measure: a subject with `std` for the rest, or
/// a whole stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// What its measurements are recorded under: `reader/nom`, or
    /// `stack/reader=nom,env=fnv`.
    pub id: String,
    /// What it is made of.
    pub selection: Selection,
    /// The packages of what is not `std` in it.
    pub packages: Vec<Package>,
    /// The slots whose limits it is there to show; all of them for a stack.
    pub slots: Vec<Slot>,
}

impl Target {
    /// The interpreter that shows `subject`.
    pub fn alone(subject: &Subject) -> Self {
        let mut selection = Selection::default();
        selection.set(subject.slot, subject.name);
        Self {
            id: subject.id(),
            selection,
            packages: subject.package.iter().cloned().collect(),
            slots: vec![subject.slot],
        }
    }

    /// The stacks of `set`.
    pub fn stacks(root: &Path, set: &StackSet) -> Result<Vec<Self>> {
        let subjects = Subject::all(root)?;
        set.stacks()
            .iter()
            .map(|selection| {
                let mut packages: Vec<Package> = stack::changed(selection)
                    .into_iter()
                    .filter_map(|slot| {
                        subjects
                            .iter()
                            .find(|s| s.slot == slot && s.name == selection.get(slot))
                            .and_then(|s| s.package.clone())
                    })
                    .collect();
                packages.sort();
                packages.dedup();
                Ok(Self {
                    id: format!("{STACK}/{}", stack::label(selection)),
                    selection: selection.clone(),
                    packages,
                    slots: Slot::all().collect(),
                })
            })
            .collect()
    }

    /// Whether it runs the whole mal suite. The rows that stop earlier cannot
    /// evaluate the interpreter's prelude.
    pub fn runs_programs(&self) -> bool {
        !self.is_echo() && stack::highest_step(&self.selection) == Some(Step::Mal)
    }

    /// Whether this is the echo, which has no parts and no prelude.
    pub fn is_echo(&self) -> bool {
        self.selection.get(Component::Evaluator) == "echo"
    }
}

/// Where an implementation lives: its own package if it has one, the row's if
/// a row crate exports the part too, and `mal-parts` if it needs no crate.
fn package(root: &Path, slot: Slot, name: &str, crates: &[CrateRef]) -> Result<Option<Package>> {
    let mut candidates = vec![(slot.slug(), name)];
    if let Slot::Part(part) = slot {
        candidates.push((part.component().slug(), name));
    }
    for (group, name) in candidates {
        // A part without crates may share its name with a row that has one.
        if matches!(slot, Slot::Part(_)) && crates.is_empty() {
            break;
        }
        let dir = root.join("comparisons").join(group).join(name);
        if dir.join("Cargo.toml").is_file() {
            return Ok(Some(Package {
                name: format!("{group}-{name}"),
                dir,
            }));
        }
    }
    match slot {
        // `echo` and the plain line editor are in `mal` itself.
        Slot::Component(Component::Evaluator | Component::LineEditor) => Ok(None),
        _ if crates.is_empty() => Ok(Some(Package {
            name: PARTS_PACKAGE.to_owned(),
            dir: root.join("crates").join(PARTS_PACKAGE),
        })),
        _ => Err(format!("{slot}/{name} has crates but no package under comparisons/").into()),
    }
}

/// The lines of an adapter: not blank, not comments, not tests.
pub fn adapter_lines(subject: &Subject) -> Result<usize> {
    let package = subject
        .package
        .as_ref()
        .ok_or("part of the `mal` crate, not an adapter")?;
    let src = package.dir.join("src");
    if package.name == PARTS_PACKAGE && matches!(subject.slot, Slot::Part(_)) {
        let (Slot::Part(part), name) = (subject.slot, subject.name) else {
            unreachable!("checked above");
        };
        return part_in_shared_file(&src, part, name);
    }
    // A crate with both a row and a part keeps the part in a file of its own.
    let part_file = src.join("part.rs");
    if matches!(subject.slot, Slot::Part(_)) && part_file.is_file() {
        return Ok(code_lines(&fs::read_to_string(part_file)?).len());
    }
    let mut files = vec![package.dir.join("build.rs")];
    for entry in fs::read_dir(&src)? {
        files.push(entry?.path());
    }
    if package.name == PARTS_PACKAGE {
        return Err("shares its files with the parts it is made of".into());
    }
    let mut total = 0;
    for file in files {
        if file.is_file() && file != part_file {
            total += code_lines(&fs::read_to_string(&file)?).len();
        }
    }
    Ok(total)
}

/// The lines of `source` that count, up to the unit tests at its end.
fn code_lines(source: &str) -> Vec<&str> {
    source
        .lines()
        .take_while(|line| line.trim() != "#[cfg(test)]")
        .filter(|line| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with("//")
        })
        .collect()
}

/// `mal-parts` keeps several implementations in a file, so count the items
/// that belong to one: its type, what is implemented for it, and the private
/// helpers those use. The code is formatted by rustfmt, so a top-level item
/// ends at a line that starts with a closing bracket or ends with `;`.
fn part_in_shared_file(src: &Path, part: Part, name: &str) -> Result<usize> {
    let ty = mal::parts::part_type(part, name).ok_or("not registered")?;
    let ty = ty.rsplit("::").next().unwrap_or(ty).trim();
    let exported = fs::read_to_string(src.join("lib.rs"))?;
    for entry in fs::read_dir(src)? {
        let source = fs::read_to_string(entry?.path())?;
        let items = items(&code_lines(&source));
        if !items.iter().any(|item| item.defines() == Some(ty)) {
            continue;
        }
        let mut names = vec![ty.to_owned()];
        let mut counted = vec![false; items.len()];
        while let Some(name) = names.pop() {
            for (i, item) in items.iter().enumerate() {
                if counted[i] || !item.belongs_to(&name) {
                    continue;
                }
                counted[i] = true;
                names.extend(items.iter().filter_map(Item::defines).filter_map(|helper| {
                    let private = !mentions(&exported, helper);
                    (private && mentions(&item.text, helper)).then(|| helper.to_owned())
                }));
            }
        }
        return Ok(items
            .iter()
            .zip(counted)
            .filter(|(_, counted)| *counted)
            .map(|(item, _)| item.text.lines().count())
            .sum());
    }
    Err(format!("{ty} is not defined in {}", src.display()).into())
}

/// One top-level item, attributes included.
struct Item {
    text: String,
}

impl Item {
    /// The name of the function or type this defines.
    fn defines(&self) -> Option<&str> {
        let header = self.header();
        let mut words = header
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty());
        words
            .find(|w| matches!(*w, "fn" | "struct" | "enum" | "impl" | "part_row"))
            .filter(|w| matches!(*w, "fn" | "struct" | "enum"))
            .and_then(|_| words.next())
    }

    /// Everything up to the body, without attributes.
    fn header(&self) -> &str {
        let start = self
            .text
            .lines()
            .take_while(|line| line.starts_with("#["))
            .map(|line| line.len() + 1)
            .sum();
        let item = self.text.get(start..).unwrap_or_default();
        &item[..item.find('{').unwrap_or(item.len())]
    }

    fn belongs_to(&self, name: &str) -> bool {
        if self.header().contains("part_row!") {
            // The name comes first in the macro's braces.
            return self.text.split(['{', ':', '<']).nth(1).map(str::trim) == Some(name);
        }
        self.defines().map_or_else(
            // `impl Trait for Name`, or `impl Name`: not a mere type argument.
            || {
                let header = self.header();
                let target = header.rsplit(" for ").next().unwrap_or(header);
                header.starts_with("impl") && mentions(target, name)
            },
            |defined| defined == name,
        )
    }
}

fn items(lines: &[&str]) -> Vec<Item> {
    let mut items = Vec::new();
    let mut text = String::new();
    for line in lines {
        text.push_str(line);
        text.push('\n');
        let top_level = !line.starts_with(char::is_whitespace);
        let closed = line.starts_with(['}', ')']) || line.ends_with(['}', ';']);
        if top_level && closed && !line.starts_with("#[") {
            items.push(Item {
                text: std::mem::take(&mut text),
            });
        }
    }
    items
}

/// Whether `text` has `word` as a whole identifier.
fn mentions(text: &str, word: &str) -> bool {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| w == word)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_root;

    fn find(id: &str) -> Subject {
        Subject::all(&workspace_root())
            .unwrap()
            .into_iter()
            .find(|s| s.id() == id)
            .unwrap_or_else(|| panic!("no {id}"))
    }

    #[test]
    fn implementations_are_found_in_their_packages() {
        let package = |id: &str| find(id).package.map(|p| p.name);
        assert_eq!(package("reader/nom").as_deref(), Some("reader-nom"));
        assert_eq!(package("env/parts").as_deref(), Some("mal-parts"));
        assert_eq!(package("hasher/fnv").as_deref(), Some("env-fnv"));
        assert_eq!(
            package("hasher/xxhash-rust").as_deref(),
            Some("hasher-xxhash-rust")
        );
        assert_eq!(package("hasher/std").as_deref(), Some("mal-parts"));
        assert_eq!(package("eval/echo"), None);
    }

    #[test]
    fn targets_know_what_they_are_made_of() {
        let alone = |id: &str| Target::alone(&find(id));
        assert!(!alone("reader/lexpr").runs_programs());
        assert!(!alone("eval/echo").runs_programs());
        assert!(alone("lexer/logos").runs_programs());
        assert!(alone("line-editor/rustyline").runs_programs());

        let set = StackSet::parse("reader=logos hasher=fnv scope-map=btree").unwrap();
        let stacks = Target::stacks(&workspace_root(), &set).unwrap();
        assert_eq!(stacks.len(), 1);
        assert_eq!(
            stacks[0].id,
            "stack/reader=logos,env=parts,scope-map=btree,hasher=fnv"
        );
        let packages: Vec<&str> = stacks[0].packages.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(packages, ["env-fnv", "mal-parts", "reader-logos"]);
        assert!(stacks[0].runs_programs());
    }

    /// The package a subject is attributed to has to depend on its crates, or
    /// its build time and size would be somebody else's.
    #[test]
    fn packages_depend_on_the_crates_they_are_there_for() {
        for subject in Subject::all(&workspace_root()).unwrap() {
            let Some(package) = &subject.package else {
                continue;
            };
            let manifest = fs::read_to_string(package.dir.join("Cargo.toml")).unwrap();
            assert!(manifest.contains(&format!("name = \"{}\"", package.name)));
            for krate in subject.crates {
                assert!(
                    manifest.contains(krate.name),
                    "{}: {} does not depend on {}",
                    subject.id(),
                    package.name,
                    krate.name
                );
            }
        }
    }

    #[test]
    fn adapter_lines_leave_out_comments_tests_and_neighbours() {
        assert_eq!(
            code_lines("//! doc\nuse a;\n\nfn f() {\n    // no\n}\n#[cfg(test)]\nmod tests {}\n"),
            ["use a;", "fn f() {", "}"]
        );
        // Declaration, table entry and a five-line impl.
        assert_eq!(adapter_lines(&find("clock/std")).unwrap(), 12);
        // The lexer's three helper functions belong to it.
        let lexer = adapter_lines(&find("lexer/std")).unwrap();
        assert!((50..90).contains(&lexer), "{lexer}");
        let std_map = adapter_lines(&find("scope-map/std")).unwrap();
        let sip = adapter_lines(&find("hasher/std")).unwrap();
        assert!(std_map > sip, "{std_map} {sip}");
        let pest = find("reader/pest");
        let rust = fs::read_to_string(pest.package.as_ref().unwrap().dir.join("src/lib.rs"));
        assert!(adapter_lines(&pest).unwrap() > code_lines(&rust.unwrap()).len());
    }
}
