//! What the core namespace needs from the host, using the standard library,
//! and in-memory stand-ins for it.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::{self, BufRead, Write};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use mal_traits::parts::{Clock, Console, Files, Segmenter};

use mal_traits::part_row;

/// Everything a core namespace asks of the world outside the interpreter.
///
/// These are trait objects even in an interpreter whose rows are all known at
/// compile time: each call is a system call or walks a string, so there is
/// nothing to gain from compiling the core once per clock.
#[derive(Clone)]
pub struct Host {
    /// For `time-ms`.
    pub clock: Rc<dyn Clock>,
    /// For `slurp`.
    pub files: Rc<dyn Files>,
    /// For `count` and `seq` on strings.
    pub segmenter: Rc<dyn Segmenter>,
    /// For `prn`, `println` and `readline`.
    pub console: Rc<dyn Console>,
}

impl Default for Host {
    /// The real one, through the standard library.
    fn default() -> Self {
        Self {
            clock: Rc::new(StdClock),
            files: Rc::new(StdFiles),
            segmenter: Rc::new(CharSegmenter),
            console: Rc::new(StdConsole),
        }
    }
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Host")
    }
}

/// The `std` clock: [`SystemTime`].
#[derive(Debug, Clone, Copy, Default)]
pub struct StdClock;

part_row! { StdClock: Clock, "std", &[], "SystemTime since UNIX_EPOCH" }

impl Clock for StdClock {
    fn now_ms(&self) -> Result<i64, String> {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis();
        i64::try_from(ms).map_err(|_| "clock out of range".to_owned())
    }
}

/// The `std` files: [`std::fs`].
#[derive(Debug, Clone, Copy, Default)]
pub struct StdFiles;

part_row! { StdFiles: Files, "std", &[], "std::fs::read_to_string" }

impl Files for StdFiles {
    fn read_to_string(&self, path: &str) -> io::Result<String> {
        fs::read_to_string(path)
    }
}

/// Files that exist only in memory, for tests and for programs that must not
/// see the real ones. Not a table row: it needs to be told its contents.
#[derive(Debug, Clone, Default)]
pub struct MemoryFiles(pub BTreeMap<String, String>);

impl Files for MemoryFiles {
    fn read_to_string(&self, path: &str) -> io::Result<String> {
        self.0
            .get(path)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such file"))
    }
}

/// The `std` segmenter: Unicode scalar values.
#[derive(Debug, Clone, Copy, Default)]
pub struct CharSegmenter;

part_row! { CharSegmenter: Segmenter, "std", &[], "chars (Unicode scalar values)" }

impl Segmenter for CharSegmenter {
    fn segments<'a>(&self, s: &'a str) -> Vec<&'a str> {
        s.char_indices()
            .map(|(i, c)| &s[i..i + c.len_utf8()])
            .collect()
    }

    fn count(&self, s: &str) -> usize {
        s.chars().count()
    }
}

/// The `std` console: standard input and output.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdConsole;

part_row! { StdConsole: Console, "std", &[], "std::io::stdin and stdout" }

impl Console for StdConsole {
    fn print_line(&self, text: &str) -> io::Result<()> {
        writeln!(io::stdout().lock(), "{text}")
    }

    fn read_line(&self, prompt: &str) -> io::Result<Option<String>> {
        let mut stdout = io::stdout().lock();
        stdout.write_all(prompt.as_bytes())?;
        stdout.flush()?;
        let mut line = String::new();
        if io::stdin().lock().read_line(&mut line)? == 0 {
            return Ok(None);
        }
        Ok(Some(line.trim_end_matches(['\n', '\r']).to_owned()))
    }
}

/// A console that keeps what is printed and replays scripted input, for tests
/// and for embedding. Clones share it. Not a table row: nobody would see its
/// output.
#[derive(Debug, Clone, Default)]
pub struct MemoryConsole(Rc<RefCell<MemoryConsoleState>>);

#[derive(Debug, Default)]
struct MemoryConsoleState {
    input: VecDeque<String>,
    output: String,
}

impl MemoryConsole {
    /// A console on which `lines` will be typed.
    pub fn with_input(lines: impl IntoIterator<Item = String>) -> Self {
        Self(Rc::new(RefCell::new(MemoryConsoleState {
            input: lines.into_iter().collect(),
            output: String::new(),
        })))
    }

    /// Take everything printed since the last call.
    pub fn take_output(&self) -> String {
        std::mem::take(&mut self.0.borrow_mut().output)
    }
}

impl Console for MemoryConsole {
    fn print_line(&self, text: &str) -> io::Result<()> {
        let output = &mut self.0.borrow_mut().output;
        output.push_str(text);
        output.push('\n');
        Ok(())
    }

    fn read_line(&self, prompt: &str) -> io::Result<Option<String>> {
        let state = &mut *self.0.borrow_mut();
        state.output.push_str(prompt);
        Ok(state.input.pop_front())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_conform() {
        mal_testkit::check_clock(&StdClock);
        mal_testkit::check_files(&StdFiles);
        mal_testkit::check_segmenter(&CharSegmenter);
    }

    #[test]
    fn memory_console_replays_and_records() {
        let console = MemoryConsole::with_input(["typed".to_owned()]);
        console.print_line("a").unwrap();
        assert_eq!(console.read_line("? ").unwrap().as_deref(), Some("typed"));
        assert_eq!(console.read_line("? ").unwrap(), None);
        assert_eq!(console.clone().take_output(), "a\n? ? ");
        assert_eq!(console.take_output(), "");
    }
}
