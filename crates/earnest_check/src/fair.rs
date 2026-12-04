use earnest_ir::{Action, Code, Expr, Pick};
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
        mine.is_of_any_size() == theirs.is_of_any_size() && self.exprs(mine.expr(), theirs.expr())
    }

    fn all(&mut self, mine: &[Expr], theirs: &[Expr]) -> bool {
        mine.len() == theirs.len()
            && mine
                .iter()
                .zip(theirs)
                .all(|(mine, theirs)| self.exprs(mine, theirs))
    }

    fn named<S: PartialEq>(&mut self, mine: &[(S, Expr)], theirs: &[(S, Expr)]) -> bool {
        mine.len() == theirs.len()
            && mine
                .iter()
                .zip(theirs)
                .all(|((name, mine), (other, theirs))| name == other && self.exprs(mine, theirs))
    }

    fn exprs(&mut self, mine: &Expr, theirs: &Expr) -> bool {
        match (mine, theirs) {
            (Expr::Const(mine), Expr::Const(theirs)) => mine == theirs,
            (Expr::Field(mine), Expr::Field(theirs)) => mine == theirs,
            (Expr::Local(mine), Expr::Local(theirs)) => self.pair(*mine, *theirs),
            (Expr::Apply(op, mine), Expr::Apply(other, theirs)) => {
                op == other && self.all(mine, theirs)
            }
            (Expr::And(first, second), Expr::And(other_first, other_second))
            | (Expr::Or(first, second), Expr::Or(other_first, other_second)) => {
                self.exprs(first, other_first) && self.exprs(second, other_second)
            }
            (Expr::Choose(test, then, otherwise), Expr::Choose(other_test, other_then, other)) => {
                self.exprs(test, other_test)
                    && self.exprs(then, other_then)
                    && self.exprs(otherwise, other)
            }
            (
                Expr::Bind { slot, value, body },
                Expr::Bind {
                    slot: other_slot,
                    value: other_value,
                    body: other_body,
                },
            ) => {
                self.pair(*slot, *other_slot)
                    && self.exprs(value, other_value)
                    && self.exprs(body, other_body)
            }
            (Expr::Record(mine), Expr::Record(theirs)) => self.named(mine, theirs),
            (Expr::Get(mine, name), Expr::Get(theirs, other)) => {
                name == other && self.exprs(mine, theirs)
            }
            (Expr::With(mine, changes), Expr::With(theirs, other)) => {
                self.exprs(mine, theirs) && self.named(changes, other)
            }
            (Expr::SetOf(mine), Expr::SetOf(theirs)) | (Expr::SeqOf(mine), Expr::SeqOf(theirs)) => {
                self.all(mine, theirs)
            }
            (Expr::MapOf(mine), Expr::MapOf(theirs)) => {
                mine.len() == theirs.len()
                    && mine
                        .iter()
                        .zip(theirs)
                        .all(|((key, value), (other, theirs))| {
                            self.exprs(key, other) && self.exprs(value, theirs)
                        })
            }
            (
                Expr::Sweep {
                    sweep,
                    shelf,
                    slot,
                    source,
                    body,
                },
                Expr::Sweep {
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
                    && self.exprs(source, other_source)
                    && self.exprs(body, other_body)
            }
            (
                Expr::Fold {
                    shelf,
                    source,
                    start,
                    total,
                    item,
                    body,
                },
                Expr::Fold {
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
                    && self.exprs(source, other_source)
                    && self.exprs(start, other_start)
                    && self.exprs(body, other_body)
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
            (Some(mine), None) => *mine.expr() == Expr::Field(field),
            (None, _) => false,
        }
    });
    same_inputs && same_picks && same_updates && slots.codes(&way.guard, &known.guard)
}
