use super::canon::{INPUT_TOKEN, INPUT_TOKENS};
use super::prepared_value::PreparedValue;
use crate::Expression;
use crate::eval::NO_UNIT;
use crate::parts::{Binder, Binders, Scope};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::sync::Arc;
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
    forms: RefCell<FxHashMap<usize, Arc<PreparedValue>>>,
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
    pub(super) fn of(expressions: &[Expression]) -> Self {
        Self::of_each(&expressions.iter())
    }

    fn of_each<'e>(expressions: &(impl Iterator<Item = &'e Expression> + Clone)) -> Self {
        let binders = Binders::of(expressions.clone());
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
            forms: RefCell::default(),
        };
        let mut scope = Scope::default();
        while expressions
            .clone()
            .any(|expression| shared.narrowed(expression, &mut scope))
        {}
        shared
    }

    pub(super) fn across(groups: &[Vec<Expression>]) -> Self {
        let expressions = groups.iter().flatten();
        let mut shared = Self::of_each(&expressions);
        shared.set = NEXT_UNIT.fetch_add(1, Ordering::Relaxed);
        let binders = Binders::of(expressions);
        let values: FxHashMap<usize, &Expression> = binders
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

    pub(super) fn form_of(&self, slot: usize, value: &Expression) -> Arc<PreparedValue> {
        if !self.steady(slot) {
            return Arc::new(PreparedValue::of(value, self));
        }
        if let Some(built) = self.forms.borrow().get(&slot) {
            return Arc::clone(built);
        }
        let built = Arc::new(PreparedValue::of(value, self));
        self.forms.borrow_mut().insert(slot, Arc::clone(&built));
        built
    }

    fn steady(&self, slot: usize) -> bool {
        self.kinds.get(&slot) == Some(&Kind::Steady)
    }

    fn bound(&self, slot: usize) -> bool {
        self.kinds
            .get(&slot)
            .is_some_and(|kind| *kind != Kind::Unbound)
    }

    fn narrowed(&mut self, expression: &Expression, scope: &mut Scope) -> bool {
        match expression {
            Expression::Bind { slot, value, body } => {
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
            Expression::Sweep {
                slot, source, body, ..
            } => {
                let mut changed = self.narrowed(source, scope);
                scope.open(*slot);
                changed |= self.narrowed(body, scope);
                scope.close();
                changed
            }
            Expression::Fold {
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
                expression.each_part(&mut |part| changed |= self.narrowed(part, scope));
                changed
            }
        }
    }

    fn settles(&self, expression: &Expression, scope: &mut Scope, looping: &mut Scope) -> bool {
        match expression {
            Expression::Local(slot) => {
                looping.holds(*slot)
                    || !self.bound(*slot)
                    || (self.steady(*slot) && scope.holds(*slot))
            }
            Expression::Bind { slot, value, body } => {
                if !self.steady(*slot) || !self.settles(value, scope, looping) {
                    return false;
                }
                scope.open(*slot);
                let settles = self.settles(body, scope, looping);
                scope.close();
                settles
            }
            Expression::Sweep {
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
            Expression::Fold {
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
                expression.each_part(&mut |part| settles &= self.settles(part, scope, looping));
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

fn holds_a_loop(expression: &Expression) -> bool {
    if matches!(
        expression,
        Expression::Sweep { .. } | Expression::Fold { .. }
    ) {
        return true;
    }
    let mut found = false;
    expression.each_part(&mut |part| found |= holds_a_loop(part));
    found
}

struct Walk<'w, 'e> {
    values: &'w FxHashMap<usize, &'e Expression>,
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

    fn inputs_in(
        &self,
        expression: &Expression,
        read: &mut FxHashMap<usize, Option<u64>>,
    ) -> Option<u64> {
        if let Expression::Local(slot) = expression {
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
        expression.each_part(&mut |part| {
            found = found
                .zip(self.inputs_in(part, read))
                .map(|(one, other)| one | other);
        });
        found
    }
}

#[cfg(test)]
mod tests {
    use super::{PreparedValue, Shared};
    use crate::code::Code;
    use crate::{Expression, Frame, Math, Operator, Order};
    use earnest_value::Value;
    use std::sync::Arc;

    const SLOT: usize = 5;

    fn bound(value: Expression, body: Expression) -> Expression {
        Expression::Bind {
            slot: SLOT,
            value: Box::new(value),
            body: Box::new(body),
        }
    }

    fn compared(order: Order, number: i64) -> Expression {
        Expression::Apply(
            Operator::Order(order),
            vec![
                Expression::Local(SLOT),
                Expression::Const(Value::Int(number)),
            ],
        )
    }

    fn equal(number: i64) -> Expression {
        Expression::Apply(
            Operator::Equal,
            vec![
                Expression::Local(SLOT),
                Expression::Const(Value::Int(number)),
            ],
        )
    }

    #[test]
    fn a_slot_bound_to_one_value_at_two_places_has_one_prepared_value() {
        let value = Expression::Apply(
            Operator::Math(Math::Add),
            vec![Expression::Field(0), Expression::Const(Value::Int(1))],
        );
        let twice = Expression::And(
            Box::new(bound(value.clone(), compared(Order::Greater, 0))),
            Box::new(bound(value, compared(Order::Less, 9))),
        );
        let shared = Shared::of(std::slice::from_ref(&twice));
        let prepared = PreparedValue::of(&twice, &shared);
        let forms = shared.forms.borrow();
        let kept = forms
            .get(&SLOT)
            .expect("the slot's value is prepared once and kept");
        assert_eq!(
            Arc::strong_count(kept),
            3,
            "the kept value and both bindings hold the one prepared value"
        );
        drop(prepared);
    }

    #[test]
    fn a_slot_bound_to_other_values_at_two_places_reads_each_value_where_it_is_bound() {
        let both = Expression::And(
            Box::new(bound(Expression::Const(Value::Int(1)), equal(1))),
            Box::new(bound(Expression::Const(Value::Int(2)), equal(2))),
        );
        let state = [Value::Int(0)];
        assert_eq!(
            Code::new(both).truth(&mut Frame::new(&state, SLOT + 1)),
            Ok(true),
            "the second binding gives 2, not the 1 of the first"
        );
    }

    #[test]
    fn two_slots_each_bound_to_one_value_keep_a_prepared_value_each() {
        let other = SLOT + 1;
        let both = Expression::And(
            Box::new(bound(Expression::Field(0), equal(0))),
            Box::new(Expression::Bind {
                slot: other,
                value: Box::new(Expression::Const(Value::Int(7))),
                body: Box::new(Expression::Apply(
                    Operator::Equal,
                    vec![Expression::Local(other), Expression::Const(Value::Int(7))],
                )),
            }),
        );
        let shared = Shared::of(std::slice::from_ref(&both));
        let prepared = PreparedValue::of(&both, &shared);
        let forms = shared.forms.borrow();
        let (Some(first), Some(second)) = (forms.get(&SLOT), forms.get(&other)) else {
            panic!("each slot keeps its own prepared value: {forms:?}");
        };
        assert!(
            !Arc::ptr_eq(first, second),
            "the field and the 7 are prepared apart"
        );
        drop(prepared);
        let state = [Value::Int(0)];
        assert_eq!(
            Code::new(both).truth(&mut Frame::new(&state, other + 1)),
            Ok(true),
            "the first slot reads the field and the second the 7"
        );
    }

    #[test]
    fn groups_that_bind_one_slot_to_their_own_inputs_read_their_own_inputs() {
        let (first_input, second_input) = (1, 2);
        let of_input = |input: usize| Expression::Bind {
            slot: SLOT,
            value: Box::new(Expression::Apply(
                Operator::Math(Math::Add),
                vec![Expression::Local(input), Expression::Const(Value::Int(1))],
            )),
            body: Box::new(equal(2)),
        };
        let groups = Code::across(vec![
            (vec![of_input(first_input)], vec![first_input]),
            (vec![of_input(second_input)], vec![second_input]),
        ]);
        let [first, second] = groups.as_slice() else {
            panic!("two groups: {}", groups.len());
        };
        let state = [Value::Int(0)];
        let mut frame = Frame::new(&state, SLOT + 1);
        frame.put(first_input, Value::Int(1));
        frame.put(second_input, Value::Int(5));
        assert_eq!(
            (first[0].truth(&mut frame), second[0].truth(&mut frame)),
            (Ok(true), Ok(false)),
            "the first group adds 1 to its input 1, the second to its input 5"
        );
    }
}
