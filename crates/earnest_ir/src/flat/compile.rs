use super::bags::BagSpace;
use super::flat_type::{Atoms, FlatType, Space, explode, guess};
use super::run::{Bound, Inst, SetBin};
use crate::eval::OWN_SLOT;
use crate::{Expression, MapOperator, Operator, SequenceOperator, SetOperator, Shelf, Sweep};
use earnest_value::{Symbol, Value};
use rustc_hash::FxHashMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(super) struct Span {
    pub(super) at: usize,
    pub(super) value_type: FlatType,
    owned: bool,
    varies: u64,
}

impl Span {
    pub(super) fn fixed(at: usize, value_type: FlatType) -> Self {
        Self {
            at,
            value_type,
            owned: false,
            varies: 0,
        }
    }

    fn part(&self, offset: usize, value_type: FlatType) -> Option<Self> {
        Some(Self {
            at: self.at.checked_add(offset)?,
            value_type,
            owned: self.owned,
            varies: self.varies,
        })
    }
}

pub(super) struct Registers {
    pub(super) next: usize,
    pub(super) constants: Vec<(usize, Vec<i64>)>,
    pub(super) atoms: Atoms,
    pub(super) known: Vec<FlatType>,
}

impl Registers {
    pub(super) fn know(&mut self, value_type: &FlatType) {
        match value_type {
            FlatType::Bool | FlatType::Int | FlatType::Atom | FlatType::Bag(_) => return,
            FlatType::Optional(inner) | FlatType::Sequence(inner, _) => self.know(inner),
            FlatType::Record(fields) => {
                for (_, inner) in fields {
                    self.know(inner);
                }
            }
            FlatType::Set(space) => self.know(&space.item),
            FlatType::Map(space, value) => {
                self.know(&space.item);
                self.know(value);
            }
        }
        if !self.known.contains(value_type) {
            self.known.push(value_type.clone());
        }
    }

    fn record_named(&self, names: &[Symbol]) -> Option<FlatType> {
        let mut found = self.known.iter().filter(|value_type| match value_type {
            FlatType::Record(fields) => {
                fields.len() == names.len() && fields.iter().all(|(name, _)| names.contains(name))
            }
            _ => false,
        });
        let first = found.next()?.clone();
        found.all(|other| *other == first).then_some(first)
    }

    fn set_holding(&mut self, items: &[Value]) -> Option<FlatType> {
        let known: Vec<FlatType> = self
            .known
            .iter()
            .filter(|value_type| match value_type {
                FlatType::Set(space) => items.iter().all(|item| space.keys.rank(item).is_some()),
                _ => false,
            })
            .cloned()
            .collect();
        let first = known.first()?.clone();
        known.iter().all(|other| *other == first).then_some(first)
    }

    pub(super) fn alloc(&mut self, width: usize) -> Option<usize> {
        let taken = self.next;
        self.next = taken.checked_add(width)?;
        Some(taken)
    }

    fn constant(&mut self, value_type: &FlatType, value: &Value) -> Option<usize> {
        let mut regs = Vec::with_capacity(value_type.width());
        explode(value_type, value, &mut self.atoms, &mut regs)?;
        let at = self.alloc(regs.len())?;
        self.constants.push((at, regs));
        Some(at)
    }
}

pub(super) struct Compiler<'c> {
    pub(super) regs: &'c mut Registers,
    pub(super) fields: &'c [Option<Span>],
    pub(super) insts: Vec<Inst>,
    pub(super) environment: Vec<(usize, Span)>,
    inlined: Vec<(usize, Expression)>,
    memos: FxHashMap<usize, (Span, usize)>,
    peeked: Vec<(usize, Option<FlatType>)>,
    depth: u32,
}

fn pair(items: &[Expression]) -> Option<(&Expression, &Expression)> {
    match items {
        [first, second] => Some((first, second)),
        _ => None,
    }
}

fn one(items: &[Expression]) -> Option<&Expression> {
    match items {
        [only] => Some(only),
        _ => None,
    }
}

fn lazy(expression: &Expression) -> bool {
    match expression {
        Expression::Const(value) => guess(value).is_none(),
        Expression::SetOf(items) | Expression::SequenceOf(items) => items.is_empty(),
        Expression::MapOf(entries) => entries.is_empty(),
        _ => false,
    }
}

impl<'c> Compiler<'c> {
    pub(super) fn new(regs: &'c mut Registers, fields: &'c [Option<Span>]) -> Self {
        Self {
            regs,
            fields,
            insts: Vec::new(),
            environment: Vec::new(),
            inlined: Vec::new(),
            memos: FxHashMap::default(),
            peeked: Vec::new(),
            depth: 0,
        }
    }

    fn emit(&mut self, inst: Inst) -> usize {
        self.insts.push(inst);
        self.insts.len().saturating_sub(1)
    }

    fn here(&self) -> usize {
        self.insts.len()
    }

    fn patch(&mut self, at: usize, to: usize) {
        if let Some(
            Inst::Jump(target)
            | Inst::JumpIfMarked(_, target)
            | Inst::JumpIf(_, target)
            | Inst::JumpUnless(_, target)
            | Inst::NextBit { done: target, .. }
            | Inst::NextIndex { done: target, .. }
            | Inst::BagNext { done: target, .. },
        ) = self.insts.get_mut(at)
        {
            *target = to;
        }
    }

    fn temp(&mut self, value_type: FlatType) -> Option<Span> {
        let at = self.regs.alloc(value_type.width())?;
        Some(Span {
            at,
            value_type,
            owned: true,
            varies: 0,
        })
    }

    fn owned(&mut self, span: Span) -> Option<Span> {
        if span.owned {
            return Some(span);
        }
        let mut copy = self.temp(span.value_type.clone())?;
        copy.varies = span.varies;
        self.emit(Inst::Copy {
            to: copy.at,
            from: span.at,
            width: span.value_type.width(),
        });
        Some(copy)
    }

    fn copy_into(&mut self, to: usize, span: &Span) {
        self.emit(Inst::Copy {
            to,
            from: span.at,
            width: span.value_type.width(),
        });
    }

    pub(super) fn coerce(&mut self, span: Span, want: &FlatType) -> Option<Span> {
        if span.value_type == *want {
            return Some(span);
        }
        match want {
            FlatType::Optional(inner) if **inner == span.value_type => {
                let mut wrapped = self.temp(want.clone())?;
                wrapped.varies = span.varies;
                self.emit(Inst::Set(wrapped.at, 1));
                self.copy_into(wrapped.at.checked_add(1)?, &span);
                Some(wrapped)
            }
            FlatType::Sequence(item, most) => match &span.value_type {
                FlatType::Sequence(have, fewer) if have == item && fewer <= most => {
                    let mut grown = self.temp(want.clone())?;
                    grown.varies = span.varies;
                    self.emit(Inst::Zero {
                        to: grown.at,
                        width: want.width(),
                    });
                    self.copy_into(grown.at, &span);
                    Some(grown)
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn typed(&mut self, expression: &Expression, want: &FlatType) -> Option<Span> {
        let span = self.expression(expression, Some(want))?;
        self.coerce(span, want)
    }

    pub(super) fn truth(&mut self, expression: &Expression) -> Option<Span> {
        let span = self.expression(expression, Some(&FlatType::Bool))?;
        (span.value_type == FlatType::Bool).then_some(span)
    }

    fn int(&mut self, expression: &Expression) -> Option<Span> {
        let span = self.expression(expression, Some(&FlatType::Int))?;
        (span.value_type == FlatType::Int).then_some(span)
    }

    fn result(&mut self, value_type: FlatType, varies: u64) -> Option<Span> {
        let mut span = self.temp(value_type)?;
        span.varies = varies;
        Some(span)
    }

    pub(super) fn expression(
        &mut self,
        expression: &Expression,
        want: Option<&FlatType>,
    ) -> Option<Span> {
        match expression {
            Expression::Const(Value::Set(items)) if matches!(want, Some(FlatType::Bag(_))) => {
                let items: Vec<Expression> = items.iter().cloned().map(Expression::Const).collect();
                self.bag_of(&items, want?)
            }
            Expression::Const(value) => {
                let value_type = match want {
                    Some(value_type) if lazy(expression) || guess(value).is_none() => {
                        value_type.clone()
                    }
                    _ => guess(value).or_else(|| want.cloned())?,
                };
                let at = self.regs.constant(&value_type, value)?;
                Some(Span::fixed(at, value_type))
            }
            Expression::Field(index) => self.fields.get(*index)?.clone(),
            Expression::Local(slot) => {
                if let Some(inlined) = self.inlined_at(*slot) {
                    return self.expression(&inlined, want);
                }
                self.environment
                    .iter()
                    .rev()
                    .find(|(bound, _)| bound == slot)
                    .map(|(_, span)| Span {
                        owned: false,
                        ..span.clone()
                    })
            }
            Expression::Apply(operator, items) => self.apply(*operator, items, want),
            Expression::And(left, right) => self.logic(left, right, Join::Both),
            Expression::Or(left, right) => self.logic(left, right, Join::Either),
            Expression::Choose(test, yes, no) => self.choose(test, yes, no, want),
            Expression::Bind { slot, value, body } => self.bind(*slot, value, body, want),
            Expression::Record(fields) => self.record(fields, want),
            Expression::Get(inner, name) => {
                let record = self.expression(inner, None)?;
                let (offset, value_type) = record.value_type.field(*name)?;
                let value_type = value_type.clone();
                record.part(offset, value_type)
            }
            Expression::SetOf(items) if matches!(want, Some(FlatType::Bag(_))) => {
                self.bag_of(items, want?)
            }
            Expression::With(base, changes) => self.with(base, changes, want),
            Expression::SetOf(items) => self.set_of(items, want),
            Expression::SequenceOf(items) => self.sequence_of(items, want),
            Expression::MapOf(entries) => self.map_of(entries, want),
            Expression::Sweep {
                sweep,
                shelf,
                slot,
                source,
                body,
            } => self.sweep(*sweep, *shelf, *slot, source, body),
            Expression::Fold { .. } => None,
        }
    }

    fn with(
        &mut self,
        base: &Expression,
        changes: &[(Symbol, Expression)],
        want: Option<&FlatType>,
    ) -> Option<Span> {
        let base = self.expression(base, want)?;
        let base = self.owned(base)?;
        let mut varies = base.varies;
        for (name, change) in changes {
            let (offset, value_type) = base.value_type.field(*name)?;
            let value_type = value_type.clone();
            let given = self.typed(change, &value_type)?;
            varies |= given.varies;
            self.copy_into(base.at.checked_add(offset)?, &given);
        }
        Some(Span { varies, ..base })
    }

    fn set_of(&mut self, items: &[Expression], want: Option<&FlatType>) -> Option<Span> {
        let guessed;
        let want = if let Some(value_type) = want {
            value_type
        } else {
            let constants: Vec<Value> = items
                .iter()
                .map(|item| match item {
                    Expression::Const(value) => Some(value.clone()),
                    _ => None,
                })
                .collect::<Option<_>>()?;
            guessed = self.regs.set_holding(&constants)?;
            &guessed
        };
        let FlatType::Set(space) = want else {
            return None;
        };
        let space = Arc::clone(space);
        let set = self.result(FlatType::Set(Arc::clone(&space)), 0)?;
        self.emit(Inst::Set(set.at, 0));
        let mut varies = 0;
        for item in items {
            let rank = self.rank(item, &space)?;
            varies |= rank.varies;
            self.emit(Inst::BitAdd {
                set: set.at,
                rank: rank.at,
            });
        }
        Some(Span { varies, ..set })
    }

    fn map_of(
        &mut self,
        entries: &[(Expression, Expression)],
        want: Option<&FlatType>,
    ) -> Option<Span> {
        let Some(FlatType::Map(space, value)) = want else {
            return None;
        };
        let (space, value) = (Arc::clone(space), (**value).clone());
        let map = self.result(
            FlatType::Map(Arc::clone(&space), Box::new(value.clone())),
            0,
        )?;
        self.emit(Inst::Zero {
            to: map.at,
            width: map.value_type.width(),
        });
        let stride = value.width().checked_add(1)?;
        let mut varies = 0;
        for (key, each) in entries {
            let rank = self.rank(key, &space)?;
            let given = self.typed(each, &value)?;
            varies |= rank.varies | given.varies;
            self.emit(Inst::SlotWrite {
                base: map.at,
                rank: rank.at,
                stride,
                from: given.at,
            });
        }
        Some(Span { varies, ..map })
    }

    fn rank(&mut self, key: &Expression, space: &Arc<Space>) -> Option<Span> {
        let given = self.typed(key, &space.item)?;
        let rank = self.result(FlatType::Int, given.varies)?;
        self.emit(Inst::Rank {
            to: rank.at,
            from: given.at,
            space: Arc::clone(space),
        });
        Some(rank)
    }

    fn logic(&mut self, left: &Expression, right: &Expression, join: Join) -> Option<Span> {
        let both = join == Join::Both;
        let to = self.result(FlatType::Bool, 0)?;
        self.emit(Inst::Set(to.at, i64::from(!both)));
        let first = self.truth(left)?;
        let skip = if both {
            self.emit(Inst::JumpUnless(first.at, 0))
        } else {
            self.emit(Inst::JumpIf(first.at, 0))
        };
        let second = self.truth(right)?;
        self.emit(Inst::Copy {
            to: to.at,
            from: second.at,
            width: 1,
        });
        let end = self.here();
        self.patch(skip, end);
        Some(Span {
            varies: first.varies | second.varies,
            ..to
        })
    }

    fn choose(
        &mut self,
        test: &Expression,
        yes: &Expression,
        no: &Expression,
        want: Option<&FlatType>,
    ) -> Option<Span> {
        let value_type = match want {
            Some(value_type) => value_type.clone(),
            None => self.peek(yes).or_else(|| self.peek(no))?,
        };
        let to = self.result(value_type.clone(), 0)?;
        let tested = self.truth(test)?;
        let other = self.emit(Inst::JumpUnless(tested.at, 0));
        let first = self.typed(yes, &value_type)?;
        self.copy_into(to.at, &first);
        let end = self.emit(Inst::Jump(0));
        let start = self.here();
        self.patch(other, start);
        let second = self.typed(no, &value_type)?;
        self.copy_into(to.at, &second);
        let finish = self.here();
        self.patch(end, finish);
        Some(Span {
            varies: tested.varies | first.varies | second.varies,
            ..to
        })
    }

    fn inlined_at(&self, slot: usize) -> Option<Expression> {
        let inlined = self.inlined.iter().rev().find(|(bound, _)| *bound == slot);
        let spanned = self
            .environment
            .iter()
            .rev()
            .position(|(bound, _)| *bound == slot);
        match (inlined, spanned) {
            (Some((_, expression)), None) => Some(expression.clone()),
            _ => None,
        }
    }

    fn never_faults(&self, expression: &Expression) -> bool {
        match expression {
            Expression::Const(_) => true,
            Expression::Local(slot) => self.inlined_at(*slot).is_some(),
            Expression::Apply(Operator::SomeOf, items)
            | Expression::SetOf(items)
            | Expression::SequenceOf(items) => items.iter().all(|item| self.never_faults(item)),
            Expression::Record(fields) => fields.iter().all(|(_, inner)| self.never_faults(inner)),
            _ => false,
        }
    }

    fn bind(
        &mut self,
        slot: usize,
        value: &Expression,
        body: &Expression,
        want: Option<&FlatType>,
    ) -> Option<Span> {
        if self.peek(value).is_none() && self.never_faults(value) {
            self.inlined.push((slot, value.clone()));
            let body = self.expression(body, want);
            self.inlined.pop();
            return body;
        }
        let held = if slot & OWN_SLOT == 0 || trivial(value) {
            let held = self.expression(value, None)?;
            Span {
                owned: false,
                ..held
            }
        } else {
            self.memo(slot, value)?
        };
        self.environment.push((slot, held));
        let body = self.expression(body, want);
        self.environment.pop();
        body
    }

    fn memo(&mut self, slot: usize, value: &Expression) -> Option<Span> {
        let known = self.memos.get(&slot).cloned();
        let flag = match &known {
            Some((_, flag)) => *flag,
            None => self.regs.alloc(1)?,
        };
        let check = self.emit(Inst::JumpIfMarked(flag, 0));
        let computed = self.expression(value, known.as_ref().map(|(span, _)| &span.value_type))?;
        if computed.varies != 0 {
            let next = check.saturating_add(1);
            if let Some(inst) = self.insts.get_mut(check) {
                *inst = Inst::Jump(next);
            }
            return Some(computed);
        }
        let held = if let Some((held, _)) = known {
            if held.value_type != computed.value_type {
                return None;
            }
            self.copy_into(held.at, &computed);
            held
        } else {
            let held = self.result(computed.value_type.clone(), 0)?;
            self.copy_into(held.at, &computed);
            self.memos.insert(slot, (held.clone(), flag));
            held
        };
        self.emit(Inst::Mark(flag));
        let end = self.here();
        self.patch(check, end);
        Some(Span {
            owned: false,
            ..held
        })
    }

    fn record(&mut self, fields: &[(Symbol, Expression)], want: Option<&FlatType>) -> Option<Span> {
        let by_names;
        let want = match want {
            Some(value_type) => Some(value_type),
            None if fields.iter().any(|(_, inner)| self.peek(inner).is_none()) => {
                let names: Vec<Symbol> = fields.iter().map(|(name, _)| *name).collect();
                by_names = self.regs.record_named(&names)?;
                Some(&by_names)
            }
            None => None,
        };
        let mut parts = Vec::with_capacity(fields.len());
        for (name, inner) in fields {
            let wanted = want
                .and_then(|value_type| value_type.field(*name))
                .map(|(_, value_type)| value_type.clone());
            let part = match &wanted {
                Some(value_type) => self.typed(inner, value_type)?,
                None => self.expression(inner, None)?,
            };
            parts.push((*name, part));
        }
        parts.sort_by_key(|(name, _)| *name);
        let value_type = FlatType::Record(
            parts
                .iter()
                .map(|(name, part)| (*name, part.value_type.clone()))
                .collect(),
        );
        if want.is_some_and(|wanted| *wanted != value_type) {
            return None;
        }
        let varies = parts.iter().fold(0, |all, (_, part)| all | part.varies);
        let to = self.result(value_type, varies)?;
        let mut offset = to.at;
        for (_, part) in &parts {
            self.copy_into(offset, part);
            offset = offset.checked_add(part.value_type.width())?;
        }
        Some(to)
    }

    fn sequence_of(&mut self, items: &[Expression], want: Option<&FlatType>) -> Option<Span> {
        let (item, most) = if let Some(FlatType::Sequence(item, most)) = want {
            ((**item).clone(), *most)
        } else {
            let first = items.first()?;
            (self.peek(first)?, items.len())
        };
        if items.len() > most {
            return None;
        }
        let value_type = FlatType::Sequence(Box::new(item.clone()), most);
        let sequence = self.result(value_type.clone(), 0)?;
        self.emit(Inst::Zero {
            to: sequence.at,
            width: value_type.width(),
        });
        self.emit(Inst::Set(sequence.at, i64::try_from(items.len()).ok()?));
        let mut at = sequence.at.checked_add(1)?;
        let mut varies = 0;
        for each in items {
            let given = self.typed(each, &item)?;
            varies |= given.varies;
            self.copy_into(at, &given);
            at = at.checked_add(item.width())?;
        }
        Some(Span { varies, ..sequence })
    }

    fn apply(
        &mut self,
        operator: Operator,
        items: &[Expression],
        want: Option<&FlatType>,
    ) -> Option<Span> {
        match operator {
            Operator::Not => {
                let from = self.truth(one(items)?)?;
                let to = self.result(FlatType::Bool, from.varies)?;
                self.emit(Inst::Not(to.at, from.at));
                Some(to)
            }
            Operator::Negate => {
                let from = self.int(one(items)?)?;
                let to = self.result(FlatType::Int, from.varies)?;
                self.emit(Inst::Negate(to.at, from.at));
                Some(to)
            }
            Operator::SomeOf => {
                let inner = match want {
                    Some(FlatType::Optional(inner)) => Some((**inner).clone()),
                    _ => None,
                };
                let given = self.expression(one(items)?, inner.as_ref())?;
                if matches!(given.value_type, FlatType::Optional(_)) {
                    return Some(given);
                }
                let value_type = FlatType::Optional(Box::new(given.value_type.clone()));
                self.coerce(given, &value_type)
            }
            Operator::Unwrap => {
                let wanted =
                    want.map(|value_type| FlatType::Optional(Box::new(value_type.clone())));
                let given = self.expression(one(items)?, wanted.as_ref())?;
                match &given.value_type {
                    FlatType::Optional(inner) => {
                        let inner = (**inner).clone();
                        self.emit(Inst::BailUnless(given.at));
                        given.part(1, inner)
                    }
                    _ => Some(given),
                }
            }
            Operator::Safe | Operator::Fit(_) => {
                let given = self.int(one(items)?)?;
                let bound = match operator {
                    Operator::Fit(value_type) => Bound::Fit(value_type),
                    _ => Bound::Safe,
                };
                self.emit(Inst::Bounded(given.at, bound));
                Some(given)
            }
            Operator::Equal | Operator::Differ => self.equal(items, operator),
            Operator::Order(order) => {
                let (left, right) = pair(items)?;
                let left = self.int(left)?;
                let right = self.int(right)?;
                let to = self.result(FlatType::Bool, left.varies | right.varies)?;
                self.emit(Inst::Order {
                    to: to.at,
                    left: left.at,
                    right: right.at,
                    order,
                });
                Some(to)
            }
            Operator::Math(math) => {
                let (left, right) = pair(items)?;
                let left = self.int(left)?;
                let right = self.int(right)?;
                let to = self.result(FlatType::Int, left.varies | right.varies)?;
                self.emit(Inst::Math {
                    to: to.at,
                    left: left.at,
                    right: right.at,
                    math,
                });
                Some(to)
            }
            Operator::Set(set_operator) => self.set(set_operator, items, want),
            Operator::Map(map_operator) => self.map(map_operator, items, want),
            Operator::Sequence(sequence_operator) => self.sequence(sequence_operator, items, want),
            Operator::Assert => {
                let holds = self.truth(one(items)?)?;
                self.emit(Inst::BailUnless(holds.at));
                let at = self.regs.constant(&FlatType::Bool, &Value::Bool(true))?;
                Some(Span::fixed(at, FlatType::Bool))
            }
            _ => None,
        }
    }

    fn equal(&mut self, items: &[Expression], operator: Operator) -> Option<Span> {
        let (left, right) = pair(items)?;
        let (first, second) = if lazy(left) || self.peek(left).is_none() {
            let second = self.expression(right, None)?;
            let first = self.expression(left, Some(&second.value_type))?;
            (first, second)
        } else {
            let first = self.expression(left, None)?;
            let second = self.expression(right, Some(&first.value_type))?;
            (first, second)
        };
        let to = self.result(FlatType::Bool, first.varies | second.varies)?;
        let width = first.value_type.width();
        if let (FlatType::Bag(_), true) = (&first.value_type, first.value_type == second.value_type)
        {
            self.emit(Inst::BagSame {
                to: to.at,
                left: first.at,
                right: second.at,
            });
        } else if matches!(first.value_type, FlatType::Bag(_))
            || matches!(second.value_type, FlatType::Bag(_))
        {
            return None;
        } else if first.value_type == second.value_type {
            self.emit(Inst::Same {
                to: to.at,
                left: first.at,
                right: second.at,
                width,
            });
        } else if first.value_type == FlatType::Optional(Box::new(second.value_type.clone())) {
            self.emit(Inst::SameAsPresent {
                to: to.at,
                optional: first.at,
                plain: second.at,
                width: second.value_type.width(),
            });
        } else if second.value_type == FlatType::Optional(Box::new(first.value_type.clone())) {
            self.emit(Inst::SameAsPresent {
                to: to.at,
                optional: second.at,
                plain: first.at,
                width,
            });
        } else if let (FlatType::Sequence(item, _), FlatType::Sequence(other, _)) =
            (&first.value_type, &second.value_type)
            && item == other
        {
            let most = first.value_type.width().max(second.value_type.width());
            let longest = match (&first.value_type, &second.value_type) {
                (FlatType::Sequence(_, first_length), FlatType::Sequence(_, second_length)) => {
                    (*first_length).max(*second_length)
                }
                _ => return None,
            };
            let value_type = FlatType::Sequence(item.clone(), longest);
            let first = self.coerce(first, &value_type)?;
            let second = self.coerce(second, &value_type)?;
            self.emit(Inst::Same {
                to: to.at,
                left: first.at,
                right: second.at,
                width: most,
            });
        } else if matches!(
            (&first.value_type, &second.value_type),
            (FlatType::Optional(_), FlatType::Optional(_))
        ) {
            return None;
        } else {
            self.emit(Inst::Set(to.at, 0));
        }
        if operator == Operator::Differ {
            self.emit(Inst::Not(to.at, to.at));
        }
        Some(to)
    }

    fn set(
        &mut self,
        operator: SetOperator,
        items: &[Expression],
        want: Option<&FlatType>,
    ) -> Option<Span> {
        let (first, rest) = items.split_first()?;
        let peeked = match (want, operator) {
            (Some(value_type @ FlatType::Set(_)), _) => Some(value_type.clone()),
            (
                _,
                SetOperator::Union
                | SetOperator::Intersect
                | SetOperator::Subtract
                | SetOperator::IsSubset,
            ) if self.peek(first).is_none() => rest.first().and_then(|other| self.peek(other)),
            _ => None,
        };
        let set = self.expression(first, peeked.as_ref())?;
        if let FlatType::Bag(space) = &set.value_type {
            let space = Arc::clone(space);
            return self.bag(operator, &set, rest, &space);
        }
        let FlatType::Set(space) = &set.value_type else {
            return None;
        };
        let space = Arc::clone(space);
        match operator {
            SetOperator::Has => {
                let rank = self.rank(one(rest)?, &space)?;
                let to = self.result(FlatType::Bool, set.varies | rank.varies)?;
                self.emit(Inst::BitHas {
                    to: to.at,
                    set: set.at,
                    rank: rank.at,
                });
                Some(to)
            }
            SetOperator::Add | SetOperator::Delete => {
                let rank = self.rank(one(rest)?, &space)?;
                let set = self.owned(set)?;
                if operator == SetOperator::Add {
                    self.emit(Inst::BitAdd {
                        set: set.at,
                        rank: rank.at,
                    });
                } else {
                    self.emit(Inst::BitDelete {
                        set: set.at,
                        rank: rank.at,
                    });
                }
                Some(Span {
                    varies: set.varies | rank.varies,
                    ..set
                })
            }
            SetOperator::Union
            | SetOperator::Intersect
            | SetOperator::Subtract
            | SetOperator::IsSubset => {
                let other = self.typed(one(rest)?, &set.value_type)?;
                let (bin, value_type) = match operator {
                    SetOperator::Union => (SetBin::Union, set.value_type.clone()),
                    SetOperator::Intersect => (SetBin::Intersect, set.value_type.clone()),
                    SetOperator::Subtract => (SetBin::Subtract, set.value_type.clone()),
                    _ => (SetBin::IsSubset, FlatType::Bool),
                };
                let to = self.result(value_type, set.varies | other.varies)?;
                self.emit(Inst::Bits {
                    to: to.at,
                    left: set.at,
                    right: other.at,
                    bin,
                });
                Some(to)
            }
            SetOperator::Size => {
                if !rest.is_empty() {
                    return None;
                }
                let to = self.result(FlatType::Int, set.varies)?;
                self.emit(Inst::Count(to.at, set.at));
                Some(to)
            }
        }
    }

    fn bag(
        &mut self,
        operator: SetOperator,
        bag: &Span,
        rest: &[Expression],
        space: &Arc<BagSpace>,
    ) -> Option<Span> {
        match (operator, rest) {
            (SetOperator::Has | SetOperator::Add | SetOperator::Delete, [item]) => {
                let item = self.typed(item, &space.item)?;
                let value_type = if operator == SetOperator::Has {
                    FlatType::Bool
                } else {
                    bag.value_type.clone()
                };
                let to = self.result(value_type, bag.varies | item.varies)?;
                if operator == SetOperator::Has {
                    self.emit(Inst::BagHas {
                        to: to.at,
                        bag: bag.at,
                        item: item.at,
                        space: Arc::clone(space),
                    });
                } else {
                    self.emit(Inst::BagPut {
                        to: to.at,
                        bag: bag.at,
                        item: item.at,
                        space: Arc::clone(space),
                        add: operator == SetOperator::Add,
                    });
                }
                Some(to)
            }
            (SetOperator::Size, []) => {
                let to = self.result(FlatType::Int, bag.varies)?;
                self.emit(Inst::BagSize(to.at, bag.at));
                Some(to)
            }
            _ => None,
        }
    }

    fn bag_of(&mut self, items: &[Expression], value_type: &FlatType) -> Option<Span> {
        let FlatType::Bag(space) = value_type else {
            return None;
        };
        let space = Arc::clone(space);
        let mut bag = self.result(value_type.clone(), 0)?;
        self.emit(Inst::BagEmpty(bag.at));
        for item in items {
            let item = self.typed(item, &space.item)?;
            let next = self.result(value_type.clone(), bag.varies | item.varies)?;
            self.emit(Inst::BagPut {
                to: next.at,
                bag: bag.at,
                item: item.at,
                space: Arc::clone(&space),
                add: true,
            });
            bag = next;
        }
        Some(bag)
    }

    fn static_rank(key: &Expression, space: &Space) -> Option<usize> {
        let Expression::Const(value) = key else {
            return None;
        };
        usize::try_from(space.keys.rank(value)?).ok()
    }

    fn map(
        &mut self,
        operator: MapOperator,
        items: &[Expression],
        want: Option<&FlatType>,
    ) -> Option<Span> {
        let (first, rest) = items.split_first()?;
        let wanted = match want {
            Some(value_type @ FlatType::Map(..)) => Some(value_type),
            _ => None,
        };
        let map = self.expression(first, wanted)?;
        let FlatType::Map(space, value) = &map.value_type else {
            return None;
        };
        let (space, value) = (Arc::clone(space), (**value).clone());
        let stride = value.width().checked_add(1)?;
        let slot_type = FlatType::Optional(Box::new(value.clone()));
        match (operator, rest) {
            (MapOperator::Size | MapOperator::Keys, []) => {
                let keys = operator == MapOperator::Keys;
                if keys && space.keys.values.len() > 64 {
                    return None;
                }
                let value_type = if keys {
                    FlatType::Set(Arc::clone(&space))
                } else {
                    FlatType::Int
                };
                let to = self.result(value_type, map.varies)?;
                self.emit(Inst::SlotsPresent {
                    to: to.at,
                    base: map.at,
                    stride,
                    slots: space.keys.values.len(),
                    mask: keys,
                });
                Some(to)
            }
            (MapOperator::Get | MapOperator::Has | MapOperator::MustGet, [key]) => {
                let slot = if let Some(rank) = Self::static_rank(key, &space) {
                    map.part(rank.checked_mul(stride)?, slot_type)?
                } else {
                    let rank = self.rank(key, &space)?;
                    let to = self.result(slot_type, map.varies | rank.varies)?;
                    self.emit(Inst::SlotRead {
                        to: to.at,
                        base: map.at,
                        rank: rank.at,
                        stride,
                    });
                    to
                };
                match operator {
                    MapOperator::Get => Some(slot),
                    MapOperator::Has => slot.part(0, FlatType::Bool),
                    _ => {
                        self.emit(Inst::BailUnless(slot.at));
                        slot.part(1, value)
                    }
                }
            }
            (MapOperator::Set | MapOperator::Replace, [key, given]) => {
                let rank = self.rank(key, &space)?;
                let given = self.typed(given, &value)?;
                let map = self.owned(map)?;
                if operator == MapOperator::Replace {
                    let present = self.result(FlatType::Bool, 0)?;
                    self.emit(Inst::SlotPresent {
                        to: present.at,
                        base: map.at,
                        rank: rank.at,
                        stride,
                    });
                    self.emit(Inst::BailUnless(present.at));
                }
                self.emit(Inst::SlotWrite {
                    base: map.at,
                    rank: rank.at,
                    stride,
                    from: given.at,
                });
                Some(Span {
                    varies: map.varies | rank.varies | given.varies,
                    ..map
                })
            }
            (MapOperator::Delete, [key]) => {
                let rank = self.rank(key, &space)?;
                let map = self.owned(map)?;
                self.emit(Inst::SlotClear {
                    base: map.at,
                    rank: rank.at,
                    stride,
                });
                Some(Span {
                    varies: map.varies | rank.varies,
                    ..map
                })
            }
            _ => None,
        }
    }

    fn sequence(
        &mut self,
        operator: SequenceOperator,
        items: &[Expression],
        want: Option<&FlatType>,
    ) -> Option<Span> {
        let (first, rest) = items.split_first()?;
        let wanted = match want {
            Some(value_type @ FlatType::Sequence(..)) => Some(value_type),
            _ => None,
        };
        let sequence = self.expression(first, wanted)?;
        let FlatType::Sequence(item, most) = &sequence.value_type else {
            return None;
        };
        let (item, most) = ((**item).clone(), *most);
        let width = item.width();
        let found_type = FlatType::Optional(Box::new(item.clone()));
        match (operator, rest) {
            (SequenceOperator::Size, []) => sequence.part(0, FlatType::Int),
            (SequenceOperator::Get | SequenceOperator::Nth, [index]) => {
                let index = self.int(index)?;
                let to = self.result(found_type, sequence.varies | index.varies)?;
                self.emit(Inst::SequenceAt {
                    to: to.at,
                    sequence: sequence.at,
                    index: index.at,
                    width,
                });
                if operator == SequenceOperator::Nth {
                    self.emit(Inst::BailUnless(to.at));
                    return to.part(1, item);
                }
                Some(to)
            }
            (SequenceOperator::First | SequenceOperator::Last | SequenceOperator::Head, []) => {
                let to = self.result(found_type, sequence.varies)?;
                self.emit(Inst::SequenceEnd {
                    to: to.at,
                    sequence: sequence.at,
                    width,
                    last: operator == SequenceOperator::Last,
                });
                if operator == SequenceOperator::Head {
                    self.emit(Inst::BailUnless(to.at));
                    return to.part(1, item);
                }
                Some(to)
            }
            (SequenceOperator::Push, [given]) => {
                let given = self.typed(given, &item)?;
                let sequence = self.owned(sequence)?;
                self.emit(Inst::SequencePush {
                    sequence: sequence.at,
                    from: given.at,
                    width,
                    most,
                });
                Some(Span {
                    varies: sequence.varies | given.varies,
                    ..sequence
                })
            }
            (SequenceOperator::Shift | SequenceOperator::Pop | SequenceOperator::Tail, []) => {
                if operator == SequenceOperator::Tail {
                    self.emit(Inst::BailUnless(sequence.at));
                }
                let sequence = self.owned(sequence)?;
                self.emit(Inst::SequenceDrop {
                    sequence: sequence.at,
                    width,
                    first: operator != SequenceOperator::Pop,
                });
                Some(sequence)
            }
            (SequenceOperator::Includes, [given]) => {
                let given = self.typed(given, &item)?;
                let to = self.result(FlatType::Bool, sequence.varies | given.varies)?;
                self.emit(Inst::SequenceHas {
                    to: to.at,
                    sequence: sequence.at,
                    item: given.at,
                    width,
                });
                Some(to)
            }
            _ => None,
        }
    }

    fn sweep(
        &mut self,
        sweep: Sweep,
        kind: Shelf,
        slot: usize,
        source: &Expression,
        body: &Expression,
    ) -> Option<Span> {
        let source = match source {
            Expression::Const(value @ (Value::Set(_) | Value::Sequence(_))) => {
                self.listed(value)?
            }
            _ => self.expression(source, None)?,
        };
        if let FlatType::Bag(space) = &source.value_type {
            let space = Arc::clone(space);
            return self.bag_sweep(sweep, kind, slot, &source, body, &space);
        }
        let result_type = match (sweep, kind, &source.value_type) {
            (Sweep::Every | Sweep::Some, _, _) => FlatType::Bool,
            (Sweep::Filter, Shelf::Set, FlatType::Set(_))
            | (Sweep::Filter, Shelf::Sequence, FlatType::Sequence(..)) => source.value_type.clone(),
            _ => return None,
        };
        let to = self.result(result_type, 0)?;
        match sweep {
            Sweep::Every => self.emit(Inst::Set(to.at, 1)),
            Sweep::Some => self.emit(Inst::Set(to.at, 0)),
            Sweep::Filter => self.emit(Inst::Zero {
                to: to.at,
                width: to.value_type.width(),
            }),
        };
        let (item_type, cursor, step) = self.cursor(&source)?;
        let var = self.regs.alloc(item_type.width())?;
        let top = self.here();
        let next = match &step {
            Step::Bits(left, space) => {
                let next = self.emit(Inst::NextBit {
                    left: *left,
                    bit: cursor,
                    done: 0,
                });
                self.emit(Inst::Unrank {
                    to: var,
                    rank: cursor,
                    space: Arc::clone(space),
                });
                next
            }
            Step::Items(limit, base) => {
                let next = self.emit(Inst::NextIndex {
                    index: cursor,
                    limit: *limit,
                    done: 0,
                });
                self.emit(Inst::Item {
                    to: var,
                    base: *base,
                    index: cursor,
                    width: item_type.width(),
                });
                next
            }
        };
        let item = Span {
            at: var,
            value_type: item_type.clone(),
            owned: false,
            varies: 0,
        };
        let (passed, varies) = self.loop_body(slot, item, body, source.varies)?;
        match sweep {
            Sweep::Every | Sweep::Some => self.decide(sweep, passed.at, top, to.at),
            Sweep::Filter => {
                let skip = self.emit(Inst::JumpUnless(passed.at, 0));
                match (&step, &to.value_type) {
                    (Step::Bits(..), _) => {
                        self.emit(Inst::AddBit {
                            set: to.at,
                            bit: cursor,
                        });
                    }
                    (Step::Items(..), FlatType::Sequence(_, most)) => {
                        self.emit(Inst::SequencePush {
                            sequence: to.at,
                            from: var,
                            width: item_type.width(),
                            most: *most,
                        });
                    }
                    _ => return None,
                }
                self.patch(skip, top);
                self.emit(Inst::Jump(top));
            }
        }
        let done = self.here();
        self.patch(next, done);
        Some(Span { varies, ..to })
    }

    fn bag_sweep(
        &mut self,
        sweep: Sweep,
        kind: Shelf,
        slot: usize,
        source: &Span,
        body: &Expression,
        space: &Arc<BagSpace>,
    ) -> Option<Span> {
        let result_type = match (sweep, kind) {
            (Sweep::Every | Sweep::Some, _) => FlatType::Bool,
            (Sweep::Filter, Shelf::Set) => source.value_type.clone(),
            (Sweep::Filter, Shelf::Sequence) => return None,
        };
        let to = self.result(result_type, 0)?;
        match sweep {
            Sweep::Every => self.emit(Inst::Set(to.at, 1)),
            Sweep::Some => self.emit(Inst::Set(to.at, 0)),
            Sweep::Filter => self.emit(Inst::BagEmpty(to.at)),
        };
        let index = self.regs.alloc(1)?;
        let code = self.regs.alloc(1)?;
        let var = self.regs.alloc(space.item.width())?;
        self.emit(Inst::Set(index, -1));
        let top = self.here();
        let next = self.emit(Inst::BagNext {
            bag: source.at,
            index,
            code,
            var,
            done: 0,
            space: Arc::clone(space),
        });
        let item = Span {
            at: var,
            value_type: space.item.clone(),
            owned: false,
            varies: 0,
        };
        let (passed, varies) = self.loop_body(slot, item, body, source.varies)?;
        match sweep {
            Sweep::Every | Sweep::Some => self.decide(sweep, passed.at, top, to.at),
            Sweep::Filter => {
                let skip = self.emit(Inst::JumpUnless(passed.at, 0));
                self.patch(skip, top);
                self.emit(Inst::BagAppend { bag: to.at, code });
                self.emit(Inst::Jump(top));
            }
        }
        let done = self.here();
        self.patch(next, done);
        Some(Span { varies, ..to })
    }

    fn cursor(&mut self, source: &Span) -> Option<(FlatType, usize, Step)> {
        match &source.value_type {
            FlatType::Set(space) => {
                let left = self.regs.alloc(1)?;
                let bit = self.regs.alloc(1)?;
                self.emit(Inst::Copy {
                    to: left,
                    from: source.at,
                    width: 1,
                });
                Some((space.item.clone(), bit, Step::Bits(left, Arc::clone(space))))
            }
            FlatType::Sequence(item, _) => {
                let index = self.regs.alloc(1)?;
                self.emit(Inst::Set(index, -1));
                Some((
                    (**item).clone(),
                    index,
                    Step::Items(source.at, source.at.checked_add(1)?),
                ))
            }
            _ => None,
        }
    }

    fn loop_body(
        &mut self,
        slot: usize,
        item: Span,
        body: &Expression,
        outside: u64,
    ) -> Option<(Span, u64)> {
        let own = 1_u64.checked_shl(self.depth)?;
        self.environment.push((
            slot,
            Span {
                varies: own,
                ..item
            },
        ));
        self.depth = self.depth.checked_add(1)?;
        let passed = self.truth(body);
        self.depth = self.depth.saturating_sub(1);
        self.environment.pop();
        let passed = passed?;
        let varies = (outside | passed.varies) & !own;
        Some((passed, varies))
    }

    fn decide(&mut self, sweep: Sweep, passed: usize, top: usize, to: usize) {
        let every = sweep == Sweep::Every;
        let decided = if every {
            self.emit(Inst::JumpUnless(passed, 0))
        } else {
            self.emit(Inst::JumpIf(passed, 0))
        };
        self.emit(Inst::Jump(top));
        let settle = self.here();
        self.patch(decided, settle);
        self.emit(Inst::Set(to, i64::from(!every)));
    }

    fn listed(&mut self, value: &Value) -> Option<Span> {
        let items: Vec<&Value> = match value {
            Value::Set(items) => items.iter().collect(),
            Value::Sequence(items) => items.iter().collect(),
            _ => return None,
        };
        let item = match items.first() {
            Some(first) => guess(first)?,
            None => FlatType::Int,
        };
        let value_type = FlatType::Sequence(Box::new(item), items.len());
        let as_sequence = Value::sequence(items.into_iter().cloned().collect());
        let at = self.regs.constant(&value_type, &as_sequence)?;
        Some(Span::fixed(at, value_type))
    }

    fn peek(&mut self, expression: &Expression) -> Option<FlatType> {
        Some(match expression {
            Expression::Const(value) => guess(value)?,
            Expression::Field(index) => self.fields.get(*index)?.as_ref()?.value_type.clone(),
            Expression::Local(slot) => {
                if let Some((_, value_type)) =
                    self.peeked.iter().rev().find(|(bound, _)| bound == slot)
                {
                    value_type.clone()?
                } else if let Some(inlined) = self.inlined_at(*slot) {
                    self.peek(&inlined)?
                } else {
                    self.environment
                        .iter()
                        .rev()
                        .find(|(bound, _)| bound == slot)?
                        .1
                        .value_type
                        .clone()
                }
            }
            Expression::Apply(operator, items) => self.peek_apply(*operator, items)?,
            Expression::Choose(_, yes, no) => self.peek(yes).or_else(|| self.peek(no))?,
            Expression::Bind { slot, value, body } => {
                let held = self.peek(value);
                self.peeked.push((*slot, held));
                let value_type = self.peek(body);
                self.peeked.pop();
                value_type?
            }
            Expression::Record(fields) => {
                let typed: Option<Vec<(Symbol, FlatType)>> = fields
                    .iter()
                    .map(|(name, inner)| Some((*name, self.peek(inner)?)))
                    .collect();
                if let Some(mut typed) = typed {
                    typed.sort_by_key(|(name, _)| *name);
                    FlatType::Record(typed)
                } else {
                    let names: Vec<Symbol> = fields.iter().map(|(name, _)| *name).collect();
                    self.regs.record_named(&names)?
                }
            }
            Expression::SetOf(items) => {
                let constants: Vec<Value> = items
                    .iter()
                    .map(|item| match item {
                        Expression::Const(value) => Some(value.clone()),
                        _ => None,
                    })
                    .collect::<Option<_>>()?;
                if constants.is_empty() {
                    return None;
                }
                self.regs.set_holding(&constants)?
            }
            Expression::Get(inner, name) => self.peek(inner)?.field(*name)?.1.clone(),
            Expression::With(base, _) => self.peek(base)?,
            Expression::Sweep {
                sweep: Sweep::Filter,
                source,
                ..
            } => self.peek(source)?,
            Expression::Sweep { .. } | Expression::And(..) | Expression::Or(..) => FlatType::Bool,
            _ => return None,
        })
    }

    fn peek_apply(&mut self, operator: Operator, items: &[Expression]) -> Option<FlatType> {
        Some(match operator {
            Operator::Not
            | Operator::Equal
            | Operator::Differ
            | Operator::Order(_)
            | Operator::Assert
            | Operator::Set(SetOperator::Has | SetOperator::IsSubset) => FlatType::Bool,
            Operator::Negate
            | Operator::Math(_)
            | Operator::Safe
            | Operator::Fit(_)
            | Operator::Set(SetOperator::Size)
            | Operator::Map(MapOperator::Size)
            | Operator::Sequence(SequenceOperator::Size) => FlatType::Int,
            Operator::SomeOf => {
                let inner = self.peek(one(items)?)?;
                match inner {
                    FlatType::Optional(_) => inner,
                    other => FlatType::Optional(Box::new(other)),
                }
            }
            Operator::Unwrap => match self.peek(one(items)?)? {
                FlatType::Optional(inner) => *inner,
                other => other,
            },
            Operator::Set(_) => self.peek(items.first()?)?,
            Operator::Map(map_operator) => {
                let map = self.peek(items.first()?)?;
                let FlatType::Map(space, value) = &map else {
                    return None;
                };
                match map_operator {
                    MapOperator::Has => FlatType::Bool,
                    MapOperator::Get => FlatType::Optional(value.clone()),
                    MapOperator::MustGet => (**value).clone(),
                    MapOperator::Keys => FlatType::Set(Arc::clone(space)),
                    _ => map,
                }
            }
            Operator::Sequence(sequence_operator) => {
                let sequence = self.peek(items.first()?)?;
                let FlatType::Sequence(item, _) = &sequence else {
                    return None;
                };
                match sequence_operator {
                    SequenceOperator::Get | SequenceOperator::First | SequenceOperator::Last => {
                        FlatType::Optional(item.clone())
                    }
                    SequenceOperator::Nth | SequenceOperator::Head => (**item).clone(),
                    SequenceOperator::Includes => FlatType::Bool,
                    _ => sequence,
                }
            }
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Join {
    Both,
    Either,
}

fn trivial(expression: &Expression) -> bool {
    match expression {
        Expression::Const(_) | Expression::Field(_) | Expression::Local(_) => true,
        Expression::Get(inner, _) => trivial(inner),
        _ => false,
    }
}

enum Step {
    Bits(usize, Arc<Space>),
    Items(usize, usize),
}
