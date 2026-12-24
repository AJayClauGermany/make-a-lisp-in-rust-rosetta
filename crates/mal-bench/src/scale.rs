//! The same jobs at growing input sizes.
//!
//! The [`corpus`](crate::corpus) has one size of everything, which hides where
//! rankings cross: a linear scan beats hashing in a scope of four symbols and
//! loses badly in one of a thousand. Every workload here is called
//! `scale/<what>/<size>` and declares its size as the number of
//! [elements](crate::Input::Elements), so results can be read per element.

use std::hint::black_box;

use mal_traits::{Env, Printer, Reader};

use crate::{GroupId, Harness, Input, corpus};

/// What every workload name here starts with.
pub const PREFIX: &str = "scale/";

/// Bindings in one scope.
pub const SCOPES: [usize; 5] = [4, 16, 64, 256, 1024];
/// Items in one list, for readers, lexers and printers.
pub const LISTS: [usize; 4] = [10, 100, 1_000, 10_000];
/// Bytes in one string, for the parts that walk text.
pub const TEXTS: [usize; 4] = [16, 256, 4_096, 65_536];

/// A flat list of `items` items, alternating symbols, integers and strings.
pub fn list_source(items: usize) -> String {
    let item = |i: usize| match i % 3 {
        0 => format!("sym-{i}"),
        1 => i.to_string(),
        _ => format!("\"text {i}\""),
    };
    let items: Vec<String> = (0..items).map(item).collect();
    format!("({})", items.join(" "))
}

/// `bytes` bytes of text with a quote to escape in every 64.
pub fn text(bytes: usize) -> String {
    "a line of text, most of it plain, with one \"quote in every 64. \n"
        .chars()
        .cycle()
        .take(bytes)
        .collect()
}

/// Read a flat list.
pub fn reader<R: Reader>(h: &mut impl Harness, id: impl Into<GroupId>, new: impl Fn() -> R) {
    let id = id.into();
    for size in LISTS {
        let source = &list_source(size);
        let input = Some(Input::Elements(size as u64));
        h.repeat(&id, &format!("{PREFIX}read_str/{size}"), input, || {
            let reader = new();
            move || reader.read_str(black_box(source))
        });
    }
}

/// Print a flat list. `values` pairs each size with the list to print.
pub fn printer<P: Printer>(
    h: &mut impl Harness,
    id: impl Into<GroupId>,
    printer: &P,
    values: &[(usize, P::Value)],
) {
    let id = id.into();
    for (size, value) in values {
        let input = Some(Input::Elements(*size as u64));
        h.repeat(&id, &format!("{PREFIX}pr_str/{size}"), input, || {
            let mut out = String::new();
            move || {
                out.clear();
                printer.pr_str_into(black_box(value), true, &mut out);
            }
        });
    }
}

/// Bind and look up every symbol of one scope.
pub fn env<E: Env>(
    h: &mut impl Harness,
    id: impl Into<GroupId>,
    new: impl Fn() -> E,
    value: impl Fn(usize) -> E::Value,
) {
    let id = id.into();
    for size in SCOPES {
        let symbols = &corpus::symbols(size);
        let input = Some(Input::Elements(size as u64));
        let bind_all = |env: E| {
            for (i, symbol) in symbols.iter().enumerate() {
                env.set(symbol, value(i));
            }
            env
        };
        h.batched(&id, &format!("{PREFIX}set/{size}"), input, || {
            (&new, bind_all)
        });
        h.repeat(&id, &format!("{PREFIX}get/{size}"), input, || {
            let env = bind_all(new());
            move || {
                for symbol in symbols {
                    black_box(env.get(black_box(symbol)));
                }
            }
        });
    }
}

/// Do something with a text. The elements are bytes.
pub fn text_call<T, F: FnMut(&str) -> T>(
    h: &mut impl Harness,
    id: impl Into<GroupId>,
    what: &str,
    prepare: impl Fn() -> F,
) {
    let id = id.into();
    for size in TEXTS {
        let text = &text(size);
        let input = Some(Input::Elements(size as u64));
        h.repeat(&id, &format!("{PREFIX}{what}/{size}"), input, || {
            let mut call = prepare();
            move || call(black_box(text))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_have_the_size_they_claim() {
        assert_eq!(list_source(4), "(sym-0 1 \"text 2\" sym-3)");
        for size in TEXTS {
            assert_eq!(text(size).len(), size);
        }
        assert_eq!(text(256).matches('"').count(), 4);
    }
}
