use earnest_ir::{Action, Code, Expression, Pick};
use rustc_hash::FxHashMap;

pub(crate) fn picks_for(picks: &[Pick], action: usize) -> Vec<&Pick> {
    picks
        .iter()
        .filter(|pick| pick.script.is_none() && pick.action == action)
        .collect()
}

#[derive(Default)]
struct Renamed {
    forth: FxHashMap<usize, usize>,
    back: FxHashMap<usize, usize>,
}

impl Renamed {
    fn pair(&mut self, mine: usize, theirs: usize) -> bool {
        match (self.forth.get(&mine), self.back.get(&theirs)) {
            (None, None) => {
                self.forth.insert(mine, theirs);
                self.back.insert(theirs, mine);
                true
            }
            (Some(forth), Some(back)) => *forth == theirs && *back == mine,
            _ => false,
        }
    }

    fn codes(&mut self, mine: &Code, theirs: &Code) -> bool {
        mine.is_of_any_size() == theirs.is_of_any_size()
            && self.expressions(mine.expression(), theirs.expression())
    }

    fn all(&mut self, mine: &[Expression], theirs: &[Expression]) -> bool {
        mine.len() == theirs.len()
            && mine
                .iter()
                .zip(theirs)
                .all(|(mine, theirs)| self.expressions(mine, theirs))
    }

    fn named<S: PartialEq>(
        &mut self,
        mine: &[(S, Expression)],
        theirs: &[(S, Expression)],
    ) -> bool {
        mine.len() == theirs.len()
            && mine
                .iter()
                .zip(theirs)
                .all(|((name, mine), (other, theirs))| {
                    name == other && self.expressions(mine, theirs)
                })
    }

    fn expressions(&mut self, mine: &Expression, theirs: &Expression) -> bool {
        match (mine, theirs) {
            (Expression::Const(mine), Expression::Const(theirs)) => mine == theirs,
            (Expression::Field(mine), Expression::Field(theirs)) => mine == theirs,
            (Expression::Local(mine), Expression::Local(theirs)) => self.pair(*mine, *theirs),
            (Expression::Apply(operator, mine), Expression::Apply(other, theirs)) => {
                operator == other && self.all(mine, theirs)
            }
            (Expression::And(first, second), Expression::And(other_first, other_second))
            | (Expression::Or(first, second), Expression::Or(other_first, other_second)) => {
                self.expressions(first, other_first) && self.expressions(second, other_second)
            }
            (
                Expression::Choose(test, then, otherwise),
                Expression::Choose(other_test, other_then, other),
            ) => {
                self.expressions(test, other_test)
                    && self.expressions(then, other_then)
                    && self.expressions(otherwise, other)
            }
            (
                Expression::Bind { slot, value, body },
                Expression::Bind {
                    slot: other_slot,
                    value: other_value,
                    body: other_body,
                },
            ) => {
                self.pair(*slot, *other_slot)
                    && self.expressions(value, other_value)
                    && self.expressions(body, other_body)
            }
            (Expression::Record(mine), Expression::Record(theirs)) => self.named(mine, theirs),
            (Expression::Get(mine, name), Expression::Get(theirs, other)) => {
                name == other && self.expressions(mine, theirs)
            }
            (Expression::With(mine, changes), Expression::With(theirs, other)) => {
                self.expressions(mine, theirs) && self.named(changes, other)
            }
            (Expression::SetOf(mine), Expression::SetOf(theirs))
            | (Expression::SequenceOf(mine), Expression::SequenceOf(theirs)) => {
                self.all(mine, theirs)
            }
            (Expression::MapOf(mine), Expression::MapOf(theirs)) => {
                mine.len() == theirs.len()
                    && mine
                        .iter()
                        .zip(theirs)
                        .all(|((key, value), (other, theirs))| {
                            self.expressions(key, other) && self.expressions(value, theirs)
                        })
            }
            (
                Expression::Sweep {
                    sweep,
                    shelf,
                    slot,
                    source,
                    body,
                },
                Expression::Sweep {
                    sweep: other_sweep,
                    shelf: other_shelf,
                    slot: other_slot,
                    source: other_source,
                    body: other_body,
                },
            ) => {
                sweep == other_sweep
                    && shelf == other_shelf
                    && self.pair(*slot, *other_slot)
                    && self.expressions(source, other_source)
                    && self.expressions(body, other_body)
            }
            (
                Expression::Fold {
                    shelf,
                    source,
                    start,
                    total,
                    item,
                    body,
                },
                Expression::Fold {
                    shelf: other_shelf,
                    source: other_source,
                    start: other_start,
                    total: other_total,
                    item: other_item,
                    body: other_body,
                },
            ) => {
                shelf == other_shelf
                    && self.pair(*total, *other_total)
                    && self.pair(*item, *other_item)
                    && self.expressions(source, other_source)
                    && self.expressions(start, other_start)
                    && self.expressions(body, other_body)
            }
            _ => false,
        }
    }
}

pub(crate) fn same_way(
    (way, way_picks): (&Action, &[&Pick]),
    (known, known_picks): (&Action, &[&Pick]),
) -> bool {
    let mut slots = Renamed::default();
    let same_inputs = way.inputs.len() == known.inputs.len()
        && way.inputs.iter().zip(&known.inputs).all(|(mine, theirs)| {
            mine.domain == theirs.domain
                && mine.values == theirs.values
                && slots.pair(mine.slot, theirs.slot)
        });
    let same_picks = way_picks.len() == known_picks.len()
        && way_picks.iter().zip(known_picks).all(|(mine, theirs)| {
            mine.input == theirs.input && slots.codes(&mine.from, &theirs.from)
        });
    let fields = way.updates.len().max(known.updates.len());
    let same_updates = (0..fields).all(|field| {
        let mine = way.updates.get(field).and_then(Option::as_ref);
        let theirs = known.updates.get(field).and_then(Option::as_ref);
        match (mine, theirs) {
            (Some(mine), Some(theirs)) => slots.codes(mine, theirs),
            (Some(mine), None) => *mine.expression() == Expression::Field(field),
            (None, _) => false,
        }
    });
    same_inputs && same_picks && same_updates && slots.codes(&way.guard, &known.guard)
}
