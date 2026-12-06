use crate::{Expression, Operator};
use rustc_hash::FxHashMap;

impl Expression {
    pub(crate) fn plain(&self) -> &Self {
        match self {
            Self::Apply(Operator::SomeOf, arguments) => match arguments.as_slice() {
                [inner] => inner.plain(),
                _ => self,
            },
            _ => self,
        }
    }

    pub(crate) fn reads_plainly(&self, slots: &mut Vec<usize>) -> bool {
        match self {
            Self::Bind { .. } | Self::Sweep { .. } | Self::Fold { .. } => false,
            Self::Local(slot) => {
                slots.push(*slot);
                true
            }
            _ => {
                let mut plain = true;
                self.each_part(&mut |part| plain &= part.reads_plainly(slots));
                plain
            }
        }
    }

    pub(crate) fn every_part_mut(&mut self, visit: &mut impl FnMut(&mut Self)) {
        visit(self);
        match self {
            Self::Const(_) | Self::Field(_) | Self::Local(_) => {}
            Self::Apply(_, items) | Self::SetOf(items) | Self::SequenceOf(items) => {
                for item in items.iter_mut() {
                    item.every_part_mut(visit);
                }
            }
            Self::And(left, right) | Self::Or(left, right) => {
                left.every_part_mut(visit);
                right.every_part_mut(visit);
            }
            Self::Choose(test, yes, no) => {
                test.every_part_mut(visit);
                yes.every_part_mut(visit);
                no.every_part_mut(visit);
            }
            Self::Bind { value, body, .. } => {
                value.every_part_mut(visit);
                body.every_part_mut(visit);
            }
            Self::Record(fields) => fields
                .iter_mut()
                .for_each(|(_, inner)| inner.every_part_mut(visit)),
            Self::Get(inner, _) => inner.every_part_mut(visit),
            Self::With(base, changes) => {
                base.every_part_mut(visit);
                for (_, inner) in changes {
                    inner.every_part_mut(visit);
                }
            }
            Self::MapOf(entries) => entries.iter_mut().for_each(|(key, value)| {
                key.every_part_mut(visit);
                value.every_part_mut(visit);
            }),
            Self::Sweep { source, body, .. } => {
                source.every_part_mut(visit);
                body.every_part_mut(visit);
            }
            Self::Fold {
                source,
                start,
                body,
                ..
            } => {
                source.every_part_mut(visit);
                start.every_part_mut(visit);
                body.every_part_mut(visit);
            }
        }
    }

    /// Calls `visit` on each expression directly inside this one, in the order evaluation meets
    /// them. It does not go deeper: a caller that wants the whole tree calls it again on each part.
    pub fn each_part<'e>(&'e self, visit: &mut impl FnMut(&'e Self)) {
        match self {
            Self::Const(_) | Self::Field(_) | Self::Local(_) => {}
            Self::Apply(_, items) | Self::SetOf(items) | Self::SequenceOf(items) => {
                items.iter().for_each(visit);
            }
            Self::And(left, right) | Self::Or(left, right) => {
                visit(left);
                visit(right);
            }
            Self::Choose(test, yes, no) => {
                visit(test);
                visit(yes);
                visit(no);
            }
            Self::Bind { value, body, .. } => {
                visit(value);
                visit(body);
            }
            Self::Record(fields) => fields.iter().for_each(|(_, inner)| visit(inner)),
            Self::Get(inner, _) => visit(inner),
            Self::With(base, changes) => {
                visit(base);
                for (_, inner) in changes {
                    visit(inner);
                }
            }
            Self::MapOf(entries) => entries.iter().for_each(|(key, value)| {
                visit(key);
                visit(value);
            }),
            Self::Sweep { source, body, .. } => {
                visit(source);
                visit(body);
            }
            Self::Fold {
                source,
                start,
                body,
                ..
            } => {
                visit(source);
                visit(start);
                visit(body);
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Binder<'e> {
    Bind {
        value: &'e Expression,
        in_a_sweep: bool,
    },
    Sweep,
}

pub(crate) struct Binders<'e> {
    of_slot: FxHashMap<usize, Vec<Binder<'e>>>,
    sweeping: usize,
}

impl<'e> Binders<'e> {
    pub(crate) fn of(expressions: impl IntoIterator<Item = &'e Expression>) -> Self {
        let mut binders = Self {
            of_slot: FxHashMap::default(),
            sweeping: 0,
        };
        for expression in expressions {
            binders.gather(expression);
        }
        binders
    }

    fn gather(&mut self, expression: &'e Expression) {
        match expression {
            Expression::Bind { slot, value, .. } => {
                let in_a_sweep = self.sweeping > 0;
                self.add(*slot, Binder::Bind { value, in_a_sweep });
            }
            Expression::Sweep {
                slot, source, body, ..
            } => {
                self.add(*slot, Binder::Sweep);
                self.gather(source);
                self.sweeping = self.sweeping.saturating_add(1);
                self.gather(body);
                self.sweeping = self.sweeping.saturating_sub(1);
                return;
            }
            Expression::Fold {
                source,
                start,
                total,
                item,
                body,
                ..
            } => {
                self.add(*total, Binder::Sweep);
                self.add(*item, Binder::Sweep);
                self.gather(source);
                self.gather(start);
                self.sweeping = self.sweeping.saturating_add(1);
                self.gather(body);
                self.sweeping = self.sweeping.saturating_sub(1);
                return;
            }
            _ => {}
        }
        expression.each_part(&mut |part| self.gather(part));
    }

    fn add(&mut self, slot: usize, binder: Binder<'e>) {
        self.of_slot.entry(slot).or_default().push(binder);
    }

    pub(crate) fn of_slot(&self) -> impl Iterator<Item = (usize, &[Binder<'e>])> {
        self.of_slot
            .iter()
            .map(|(slot, all)| (*slot, all.as_slice()))
    }

    pub(crate) fn bound(&self, slot: usize) -> bool {
        self.of_slot.get(&slot).is_some_and(|all| !all.is_empty())
    }
}

#[derive(Default)]
pub(crate) struct Scope {
    open: Vec<usize>,
}

impl Scope {
    pub(crate) fn open(&mut self, slot: usize) {
        self.open.push(slot);
    }

    pub(crate) fn close(&mut self) {
        self.open.pop();
    }

    pub(crate) fn holds(&self, slot: usize) -> bool {
        self.open.contains(&slot)
    }
}
