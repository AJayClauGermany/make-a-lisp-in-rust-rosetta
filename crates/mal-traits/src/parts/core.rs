//! Parts of the core namespace: everything it needs from the host.

use std::io;
use std::rc::Rc;

/// Wall-clock time, for `time-ms`.
pub trait Clock {
    /// Milliseconds since the Unix epoch, or why they cannot be told.
    fn now_ms(&self) -> Result<i64, String>;
}

impl<T: Clock + ?Sized> Clock for Rc<T> {
    fn now_ms(&self) -> Result<i64, String> {
        (**self).now_ms()
    }
}

/// The file system, for `slurp` and so for `load-file`.
pub trait Files {
    /// The contents of the UTF-8 file at `path`.
    fn read_to_string(&self, path: &str) -> io::Result<String>;
}

impl<T: Files + ?Sized> Files for Rc<T> {
    fn read_to_string(&self, path: &str) -> io::Result<String> {
        (**self).read_to_string(path)
    }
}

/// Splits a string into what a user would call its characters, for `count`
/// and `seq`.
///
/// The mal suite only uses ASCII, where every definition agrees.
pub trait Segmenter {
    /// The segments of `s`, in order. Joined, they are `s` again.
    fn segments<'a>(&self, s: &'a str) -> Vec<&'a str>;

    /// How many segments `s` has.
    fn count(&self, s: &str) -> usize {
        self.segments(s).len()
    }
}

impl<T: Segmenter + ?Sized> Segmenter for Rc<T> {
    fn segments<'a>(&self, s: &'a str) -> Vec<&'a str> {
        (**self).segments(s)
    }

    fn count(&self, s: &str) -> usize {
        (**self).count(s)
    }
}

/// The program's standard input and output, for `prn`, `println` and
/// `readline`.
///
/// Separate from [`LineEditor`](crate::LineEditor), which belongs to the loop
/// around the interpreter: a program run from a file has a console and no
/// line editor.
pub trait Console {
    /// Write `text` and a newline.
    fn print_line(&self, text: &str) -> io::Result<()>;

    /// Show `prompt` and read one line, without its newline. `None` at end of
    /// input.
    fn read_line(&self, prompt: &str) -> io::Result<Option<String>>;
}

impl<T: Console + ?Sized> Console for Rc<T> {
    fn print_line(&self, text: &str) -> io::Result<()> {
        (**self).print_line(text)
    }

    fn read_line(&self, prompt: &str) -> io::Result<Option<String>> {
        (**self).read_line(prompt)
    }
}
