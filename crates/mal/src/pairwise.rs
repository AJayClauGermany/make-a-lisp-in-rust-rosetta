//! A small set of stacks in which everything meets everything.
//!
//! With the parts there are about 25 million stacks. Bugs in how implementations
//! fit together almost always take two of them (a reader and the printer that
//! has to escape what it read, a scope map and a hasher), so it is enough to
//! run stacks in which every *pair* appears: an all-pairs covering array,
//! built greedily. Its size is about the product of the two largest slots.

use mal_traits::Step;

use crate::select::{Selection, Slot};
use crate::stack;

/// Whether `a` in one slot and `b` in another can be in the same stack. The
/// only rule is that a part needs the row that takes it.
fn compatible(a: (Slot, &str), b: (Slot, &str)) -> bool {
    match (a, b) {
        ((Slot::Part(part), name), (Slot::Component(component), row))
        | ((Slot::Component(component), row), (Slot::Part(part), name)) => {
            part.component() != component || stack::fits(part, name, row)
        }
        _ => true,
    }
}

/// The covering array; a function of the lists of implementations only.
///
/// # Panics
///
/// If a slot cannot be filled, which would mean a part that has no `std` or
/// needs a row that is not listed.
pub fn stacks() -> Vec<Selection> {
    let slots: Vec<(Slot, Vec<&'static str>)> = stack::slots()
        .map(|slot| (slot, stack::names(slot, Step::Mal)))
        .collect();
    let value = |slot: usize, choice: usize| (slots[slot].0, slots[slot].1[choice]);

    // Every pair still to be covered, as ((slot, choice), (slot, choice))
    // with the lower slot first.
    let mut uncovered = std::collections::BTreeSet::new();
    for a in 0..slots.len() {
        for b in a + 1..slots.len() {
            for i in 0..slots[a].1.len() {
                for j in 0..slots[b].1.len() {
                    if compatible(value(a, i), value(b, j)) {
                        uncovered.insert(((a, i), (b, j)));
                    }
                }
            }
        }
    }

    let mut stacks = Vec::new();
    while let Some(&((a, i), (b, j))) = uncovered.first() {
        // Start from a pair that is missing, then fill the other slots with
        // whatever covers the most missing pairs. This cannot get stuck: a
        // part can always be `std`, and a component can always be the row
        // its parts need.
        let mut chosen: Vec<Option<usize>> = vec![None; slots.len()];
        chosen[a] = Some(i);
        chosen[b] = Some(j);
        for slot in 0..slots.len() {
            if chosen[slot].is_some() {
                continue;
            }
            let others: Vec<(usize, usize)> = chosen
                .iter()
                .enumerate()
                .filter_map(|(other, choice)| choice.map(|c| (other, c)))
                .collect();
            let best = (0..slots[slot].1.len())
                .filter(|&choice| {
                    others
                        .iter()
                        .all(|&(o, c)| compatible(value(slot, choice), value(o, c)))
                })
                .max_by_key(|&choice| {
                    let gain = others
                        .iter()
                        .filter(|&&other| {
                            let this = (slot, choice);
                            uncovered.contains(&(this.min(other), this.max(other)))
                        })
                        .count();
                    // The first of equals, so that `std` fills what is left.
                    (gain, std::cmp::Reverse(choice))
                });
            assert!(best.is_some(), "some choice is always compatible");
            chosen[slot] = best;
        }

        let chosen: Vec<(usize, usize)> = chosen.into_iter().flatten().enumerate().collect();
        let mut selection = Selection::default();
        for (n, &this) in chosen.iter().enumerate() {
            let (slot, name) = value(this.0, this.1);
            selection.set(slot, name);
            for &other in &chosen[n + 1..] {
                uncovered.remove(&(this, other));
            }
        }
        stacks.push(selection);
    }
    stacks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_compatible_pair_is_in_a_stack() {
        let stacks = stacks();
        for stack in &stacks {
            assert_eq!(stack::check(stack), Ok(()), "{}", stack::label(stack));
        }
        let mut pairs = 0;
        for a in stack::slots() {
            for b in stack::slots().skip_while(|b| *b != a).skip(1) {
                for x in stack::names(a, Step::Mal) {
                    for y in stack::names(b, Step::Mal) {
                        let together = stacks.iter().any(|s| s.get(a) == x && s.get(b) == y);
                        assert_eq!(together, compatible((a, x), (b, y)), "{a}={x},{b}={y}");
                        pairs += usize::from(together);
                    }
                }
            }
        }
        // The point of the exercise: few enough to run in every `cargo test`.
        assert!(
            stacks.len() < 400,
            "{} stacks for {pairs} pairs",
            stacks.len()
        );
    }
}
