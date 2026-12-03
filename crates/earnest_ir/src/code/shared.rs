use super::canon::{INPUT_TOKEN, INPUT_TOKENS};
use crate::Expr;
use crate::eval::NO_UNIT;
use crate::parts::{Binder, Binders, Scope};
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_UNIT: AtomicU64 = AtomicU64::new(NO_UNIT + 1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Unbound,
    Steady,
    Varied,
}

#[derive(Clone, Debug)]
pub(super) struct Shared {
    unit: u64,
    kinds: FxHashMap<usize, Kind>,
    repeated: FxHashMap<usize, bool>,
    inputs_read: FxHashMap<usize, InputsRead>,
    recalled: FxHashMap<usize, Box<[usize]>>,
    set: u64,
}

#[derive(Clone, Copy, Debug)]
struct InputsRead {
    tokens: u64,
    by_several: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Recall {
    pub(super) set: u64,
    pub(super) inputs: Box<[usize]>,
}

impl Shared {
    pub(super) fn of(exprs: &[Expr]) -> Self {
        Self::of_each(&exprs.iter())
    }

    fn of_each<'e>(exprs: &(impl Iterator<Item = &'e Expr> + Clone)) -> Self {
        let binders = Binders::of(exprs.clone());
        let mut shared = Self {
            unit: NEXT_UNIT.fetch_add(1, Ordering::Relaxed),
            kinds: binders
                .of_slot()
                .map(|(slot, all)| (slot, kind(all)))
                .collect(),
            repeated: binders
                .of_slot()
                .map(|(slot, all)| (slot, repeated(all)))
                .collect(),
            inputs_read: FxHashMap::default(),
            recalled: FxHashMap::default(),
            set: NO_UNIT,
        };
        let mut scope = Scope::default();
        while exprs.clone().any(|expr| shared.narrowed(expr, &mut scope)) {}
        shared
    }

    pub(super) fn across(groups: &[Vec<Expr>]) -> Self {
        let exprs = groups.iter().flatten();
        let mut shared = Self::of_each(&exprs);
        shared.set = NEXT_UNIT.fetch_add(1, Ordering::Relaxed);
        let binders = Binders::of(exprs);
        let values: FxHashMap<usize, &Expr> = binders
            .of_slot()
            .filter(|(slot, _)| shared.steady(*slot))
            .filter_map(|(slot, all)| match all.first() {
                Some(Binder::Bind { value, .. }) => Some((slot, *value)),
                _ => None,
            })
            .collect();
        let walk = Walk {
            values: &values,
            binders: &binders,
        };
        let mut readers: FxHashMap<usize, usize> = FxHashMap::default();
        for group in groups {
            for (slot, _) in Binders::of(group).of_slot() {
                let count = readers.entry(slot).or_default();
                *count = count.saturating_add(1);
            }
        }
        let mut read = FxHashMap::default();
        shared.inputs_read = values
            .iter()
            .filter(|(slot, value)| shared.keeps(**slot) && holds_a_loop(value))
            .filter_map(|(slot, _)| {
                let tokens = walk.inputs_of(*slot, &mut read)?;
                let by_several = readers.get(slot).is_some_and(|count| *count > 1);
                Some((*slot, InputsRead { tokens, by_several }))
            })
            .collect();
        shared
    }

    pub(super) fn for_inputs(&self, inputs: &[usize]) -> Self {
        let mut shared = self.clone();
        shared.unit = NEXT_UNIT.fetch_add(1, Ordering::Relaxed);
        let every_input =
            (0..inputs.len().min(INPUT_TOKENS)).fold(0_u64, |all, token| all | (1_u64 << token));
        shared.recalled = self
            .inputs_read
            .iter()
            .filter(|(_, read)| read.by_several || read.tokens != every_input)
            .filter_map(|(slot, read)| {
                let slots: Option<Box<[usize]>> = (0..INPUT_TOKENS)
                    .filter(|token| read.tokens & (1_u64 << token) != 0)
                    .map(|token| inputs.get(token).copied())
                    .collect();
                Some((*slot, slots?))
            })
            .collect();
        shared
    }

    pub(super) fn recalled_by(&self, slot: usize) -> Option<Recall> {
        self.recalled.get(&slot).map(|inputs| Recall {
            set: self.set,
            inputs: inputs.clone(),
        })
    }

    pub(super) fn unit(&self) -> u64 {
        self.unit
    }

    pub(super) fn keeps(&self, slot: usize) -> bool {
        self.steady(slot) && self.repeated.get(&slot).copied().unwrap_or(false)
    }

    fn steady(&self, slot: usize) -> bool {
        self.kinds.get(&slot) == Some(&Kind::Steady)
    }

    fn bound(&self, slot: usize) -> bool {
        self.kinds
            .get(&slot)
            .is_some_and(|kind| *kind != Kind::Unbound)
    }

    fn narrowed(&mut self, expr: &Expr, scope: &mut Scope) -> bool {
        match expr {
            Expr::Bind { slot, value, body } => {
                let mut changed = false;
                if self.steady(*slot) && !self.settles(value, scope, &mut Scope::default()) {
                    if let Some(kind) = self.kinds.get_mut(slot) {
                        *kind = Kind::Varied;
                    }
                    changed = true;
                }
                changed |= self.narrowed(value, scope);
                scope.open(*slot);
                changed |= self.narrowed(body, scope);
                scope.close();
                changed
            }
            Expr::Sweep {
                slot, source, body, ..
            } => {
                let mut changed = self.narrowed(source, scope);
                scope.open(*slot);
                changed |= self.narrowed(body, scope);
                scope.close();
                changed
            }
            Expr::Fold {
                source,
                start,
                total,
                item,
                body,
                ..
            } => {
                let mut changed = self.narrowed(source, scope);
                changed |= self.narrowed(start, scope);
                scope.open(*total);
                scope.open(*item);
                changed |= self.narrowed(body, scope);
                scope.close();
                scope.close();
                changed
            }
            _ => {
                let mut changed = false;
                expr.each_part(&mut |part| changed |= self.narrowed(part, scope));
                changed
            }
        }
    }

    fn settles(&self, expr: &Expr, scope: &mut Scope, looping: &mut Scope) -> bool {
        match expr {
            Expr::Local(slot) => {
                looping.holds(*slot)
                    || !self.bound(*slot)
                    || (self.steady(*slot) && scope.holds(*slot))
            }
            Expr::Bind { slot, value, body } => {
                if !self.steady(*slot) || !self.settles(value, scope, looping) {
                    return false;
                }
                scope.open(*slot);
                let settles = self.settles(body, scope, looping);
                scope.close();
                settles
            }
            Expr::Sweep {
                slot, source, body, ..
            } => {
                if !self.settles(source, scope, looping) {
                    return false;
                }
                looping.open(*slot);
                let settles = self.settles(body, scope, looping);
                looping.close();
                settles
            }
            Expr::Fold {
                source,
                start,
                total,
                item,
                body,
                ..
            } => {
                if !self.settles(source, scope, looping) || !self.settles(start, scope, looping) {
                    return false;
                }
                looping.open(*total);
                looping.open(*item);
                let settles = self.settles(body, scope, looping);
                looping.close();
                looping.close();
                settles
            }
            _ => {
                let mut settles = true;
                expr.each_part(&mut |part| settles &= self.settles(part, scope, looping));
                settles
            }
        }
    }
}

fn kind(all: &[Binder<'_>]) -> Kind {
    match all {
        [] => Kind::Unbound,
        [Binder::Bind { value: first, .. }, ..]
            if all
                .iter()
                .all(|binder| matches!(binder, Binder::Bind { value, .. } if value == first)) =>
        {
            Kind::Steady
        }
        _ => Kind::Varied,
    }
}

fn repeated(all: &[Binder<'_>]) -> bool {
    match all {
        [] => false,
        [Binder::Bind { in_a_sweep, .. }] => *in_a_sweep,
        _ => true,
    }
}

fn holds_a_loop(expr: &Expr) -> bool {
    if matches!(expr, Expr::Sweep { .. } | Expr::Fold { .. }) {
        return true;
    }
    let mut found = false;
    expr.each_part(&mut |part| found |= holds_a_loop(part));
    found
}

struct Walk<'w, 'e> {
    values: &'w FxHashMap<usize, &'e Expr>,
    binders: &'w Binders<'e>,
}

impl Walk<'_, '_> {
    fn inputs_of(&self, slot: usize, read: &mut FxHashMap<usize, Option<u64>>) -> Option<u64> {
        if let Some(known) = read.get(&slot) {
            return *known;
        }
        read.insert(slot, None);
        let found = self
            .values
            .get(&slot)
            .and_then(|value| self.inputs_in(value, read));
        read.insert(slot, found);
        found
    }

    fn inputs_in(&self, expr: &Expr, read: &mut FxHashMap<usize, Option<u64>>) -> Option<u64> {
        if let Expr::Local(slot) = expr {
            let token = slot.wrapping_sub(INPUT_TOKEN);
            return if token < INPUT_TOKENS {
                Some(1_u64 << token)
            } else if self.values.contains_key(slot) {
                self.inputs_of(*slot, read)
            } else if self.binders.bound(*slot) {
                Some(0)
            } else {
                None
            };
        }
        let mut found = Some(0_u64);
        expr.each_part(&mut |part| {
            found = found
                .zip(self.inputs_in(part, read))
                .map(|(one, other)| one | other);
        });
        found
    }
}
