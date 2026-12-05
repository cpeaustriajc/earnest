use super::bags::BagSpace;
use super::run::{Bound, Inst, SetBin};
use super::ty::{Atoms, Space, Ty, explode, guess};
use crate::eval::OWN_SLOT;
use crate::{Expression, MapOperator, Operator, SeqOperator, SetOperator, Shelf, Sweep};
use earnest_value::{Symbol, Value};
use rustc_hash::FxHashMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(super) struct Span {
    pub(super) at: usize,
    pub(super) ty: Ty,
    owned: bool,
    varies: u64,
}

impl Span {
    pub(super) fn fixed(at: usize, ty: Ty) -> Self {
        Self {
            at,
            ty,
            owned: false,
            varies: 0,
        }
    }

    fn part(&self, offset: usize, ty: Ty) -> Option<Self> {
        Some(Self {
            at: self.at.checked_add(offset)?,
            ty,
            owned: self.owned,
            varies: self.varies,
        })
    }
}

pub(super) struct Registers {
    pub(super) next: usize,
    pub(super) constants: Vec<(usize, Vec<i64>)>,
    pub(super) atoms: Atoms,
    pub(super) known: Vec<Ty>,
}

impl Registers {
    pub(super) fn know(&mut self, ty: &Ty) {
        match ty {
            Ty::Bool | Ty::Int | Ty::Atom | Ty::Bag(_) => return,
            Ty::Opt(inner) | Ty::Seq(inner, _) => self.know(inner),
            Ty::Record(fields) => {
                for (_, inner) in fields {
                    self.know(inner);
                }
            }
            Ty::Set(space) => self.know(&space.item),
            Ty::Map(space, value) => {
                self.know(&space.item);
                self.know(value);
            }
        }
        if !self.known.contains(ty) {
            self.known.push(ty.clone());
        }
    }

    fn record_named(&self, names: &[Symbol]) -> Option<Ty> {
        let mut found = self.known.iter().filter(|ty| match ty {
            Ty::Record(fields) => {
                fields.len() == names.len() && fields.iter().all(|(name, _)| names.contains(name))
            }
            _ => false,
        });
        let first = found.next()?.clone();
        found.all(|other| *other == first).then_some(first)
    }

    fn set_holding(&mut self, items: &[Value]) -> Option<Ty> {
        let known: Vec<Ty> = self
            .known
            .iter()
            .filter(|ty| match ty {
                Ty::Set(space) => items.iter().all(|item| space.keys.rank(item).is_some()),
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

    fn constant(&mut self, ty: &Ty, value: &Value) -> Option<usize> {
        let mut regs = Vec::with_capacity(ty.width());
        explode(ty, value, &mut self.atoms, &mut regs)?;
        let at = self.alloc(regs.len())?;
        self.constants.push((at, regs));
        Some(at)
    }
}

pub(super) struct Compiler<'c> {
    pub(super) regs: &'c mut Registers,
    pub(super) fields: &'c [Option<Span>],
    pub(super) insts: Vec<Inst>,
    pub(super) env: Vec<(usize, Span)>,
    inlined: Vec<(usize, Expression)>,
    memos: FxHashMap<usize, (Span, usize)>,
    peeked: Vec<(usize, Option<Ty>)>,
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
        Expression::SetOf(items) | Expression::SeqOf(items) => items.is_empty(),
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
            env: Vec::new(),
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

    fn temp(&mut self, ty: Ty) -> Option<Span> {
        let at = self.regs.alloc(ty.width())?;
        Some(Span {
            at,
            ty,
            owned: true,
            varies: 0,
        })
    }

    fn owned(&mut self, span: Span) -> Option<Span> {
        if span.owned {
            return Some(span);
        }
        let mut copy = self.temp(span.ty.clone())?;
        copy.varies = span.varies;
        self.emit(Inst::Copy {
            to: copy.at,
            from: span.at,
            width: span.ty.width(),
        });
        Some(copy)
    }

    fn copy_into(&mut self, to: usize, span: &Span) {
        self.emit(Inst::Copy {
            to,
            from: span.at,
            width: span.ty.width(),
        });
    }

    pub(super) fn coerce(&mut self, span: Span, want: &Ty) -> Option<Span> {
        if span.ty == *want {
            return Some(span);
        }
        match want {
            Ty::Opt(inner) if **inner == span.ty => {
                let mut wrapped = self.temp(want.clone())?;
                wrapped.varies = span.varies;
                self.emit(Inst::Set(wrapped.at, 1));
                self.copy_into(wrapped.at.checked_add(1)?, &span);
                Some(wrapped)
            }
            Ty::Seq(item, most) => match &span.ty {
                Ty::Seq(have, fewer) if have == item && fewer <= most => {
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

    fn typed(&mut self, expression: &Expression, want: &Ty) -> Option<Span> {
        let span = self.expression(expression, Some(want))?;
        self.coerce(span, want)
    }

    pub(super) fn truth(&mut self, expression: &Expression) -> Option<Span> {
        let span = self.expression(expression, Some(&Ty::Bool))?;
        (span.ty == Ty::Bool).then_some(span)
    }

    fn int(&mut self, expression: &Expression) -> Option<Span> {
        let span = self.expression(expression, Some(&Ty::Int))?;
        (span.ty == Ty::Int).then_some(span)
    }

    fn result(&mut self, ty: Ty, varies: u64) -> Option<Span> {
        let mut span = self.temp(ty)?;
        span.varies = varies;
        Some(span)
    }

    pub(super) fn expression(
        &mut self,
        expression: &Expression,
        want: Option<&Ty>,
    ) -> Option<Span> {
        match expression {
            Expression::Const(Value::Set(items)) if matches!(want, Some(Ty::Bag(_))) => {
                let items: Vec<Expression> = items.iter().cloned().map(Expression::Const).collect();
                self.bag_of(&items, want?)
            }
            Expression::Const(value) => {
                let ty = match want {
                    Some(ty) if lazy(expression) || guess(value).is_none() => ty.clone(),
                    _ => guess(value).or_else(|| want.cloned())?,
                };
                let at = self.regs.constant(&ty, value)?;
                Some(Span::fixed(at, ty))
            }
            Expression::Field(index) => self.fields.get(*index)?.clone(),
            Expression::Local(slot) => {
                if let Some(inlined) = self.inlined_at(*slot) {
                    return self.expression(&inlined, want);
                }
                self.env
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
                let (offset, ty) = record.ty.field(*name)?;
                let ty = ty.clone();
                record.part(offset, ty)
            }
            Expression::SetOf(items) if matches!(want, Some(Ty::Bag(_))) => {
                self.bag_of(items, want?)
            }
            Expression::With(base, changes) => self.with(base, changes, want),
            Expression::SetOf(items) => self.set_of(items, want),
            Expression::SeqOf(items) => self.seq_of(items, want),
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
        want: Option<&Ty>,
    ) -> Option<Span> {
        let base = self.expression(base, want)?;
        let base = self.owned(base)?;
        let mut varies = base.varies;
        for (name, change) in changes {
            let (offset, ty) = base.ty.field(*name)?;
            let ty = ty.clone();
            let given = self.typed(change, &ty)?;
            varies |= given.varies;
            self.copy_into(base.at.checked_add(offset)?, &given);
        }
        Some(Span { varies, ..base })
    }

    fn set_of(&mut self, items: &[Expression], want: Option<&Ty>) -> Option<Span> {
        let guessed;
        let want = if let Some(ty) = want {
            ty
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
        let Ty::Set(space) = want else {
            return None;
        };
        let space = Arc::clone(space);
        let set = self.result(Ty::Set(Arc::clone(&space)), 0)?;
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

    fn map_of(&mut self, entries: &[(Expression, Expression)], want: Option<&Ty>) -> Option<Span> {
        let Some(Ty::Map(space, value)) = want else {
            return None;
        };
        let (space, value) = (Arc::clone(space), (**value).clone());
        let map = self.result(Ty::Map(Arc::clone(&space), Box::new(value.clone())), 0)?;
        self.emit(Inst::Zero {
            to: map.at,
            width: map.ty.width(),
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
        let rank = self.result(Ty::Int, given.varies)?;
        self.emit(Inst::Rank {
            to: rank.at,
            from: given.at,
            space: Arc::clone(space),
        });
        Some(rank)
    }

    fn logic(&mut self, left: &Expression, right: &Expression, join: Join) -> Option<Span> {
        let both = join == Join::Both;
        let to = self.result(Ty::Bool, 0)?;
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
        want: Option<&Ty>,
    ) -> Option<Span> {
        let ty = match want {
            Some(ty) => ty.clone(),
            None => self.peek(yes).or_else(|| self.peek(no))?,
        };
        let to = self.result(ty.clone(), 0)?;
        let tested = self.truth(test)?;
        let other = self.emit(Inst::JumpUnless(tested.at, 0));
        let first = self.typed(yes, &ty)?;
        self.copy_into(to.at, &first);
        let end = self.emit(Inst::Jump(0));
        let start = self.here();
        self.patch(other, start);
        let second = self.typed(no, &ty)?;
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
        let spanned = self.env.iter().rev().position(|(bound, _)| *bound == slot);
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
            | Expression::SeqOf(items) => items.iter().all(|item| self.never_faults(item)),
            Expression::Record(fields) => fields.iter().all(|(_, inner)| self.never_faults(inner)),
            _ => false,
        }
    }

    fn bind(
        &mut self,
        slot: usize,
        value: &Expression,
        body: &Expression,
        want: Option<&Ty>,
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
        self.env.push((slot, held));
        let body = self.expression(body, want);
        self.env.pop();
        body
    }

    fn memo(&mut self, slot: usize, value: &Expression) -> Option<Span> {
        let known = self.memos.get(&slot).cloned();
        let flag = match &known {
            Some((_, flag)) => *flag,
            None => self.regs.alloc(1)?,
        };
        let check = self.emit(Inst::JumpIfMarked(flag, 0));
        let computed = self.expression(value, known.as_ref().map(|(span, _)| &span.ty))?;
        if computed.varies != 0 {
            let next = check.saturating_add(1);
            if let Some(inst) = self.insts.get_mut(check) {
                *inst = Inst::Jump(next);
            }
            return Some(computed);
        }
        let held = if let Some((held, _)) = known {
            if held.ty != computed.ty {
                return None;
            }
            self.copy_into(held.at, &computed);
            held
        } else {
            let held = self.result(computed.ty.clone(), 0)?;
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

    fn record(&mut self, fields: &[(Symbol, Expression)], want: Option<&Ty>) -> Option<Span> {
        let by_names;
        let want = match want {
            Some(ty) => Some(ty),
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
                .and_then(|ty| ty.field(*name))
                .map(|(_, ty)| ty.clone());
            let part = match &wanted {
                Some(ty) => self.typed(inner, ty)?,
                None => self.expression(inner, None)?,
            };
            parts.push((*name, part));
        }
        parts.sort_by_key(|(name, _)| *name);
        let ty = Ty::Record(
            parts
                .iter()
                .map(|(name, part)| (*name, part.ty.clone()))
                .collect(),
        );
        if want.is_some_and(|wanted| *wanted != ty) {
            return None;
        }
        let varies = parts.iter().fold(0, |all, (_, part)| all | part.varies);
        let to = self.result(ty, varies)?;
        let mut offset = to.at;
        for (_, part) in &parts {
            self.copy_into(offset, part);
            offset = offset.checked_add(part.ty.width())?;
        }
        Some(to)
    }

    fn seq_of(&mut self, items: &[Expression], want: Option<&Ty>) -> Option<Span> {
        let (item, most) = if let Some(Ty::Seq(item, most)) = want {
            ((**item).clone(), *most)
        } else {
            let first = items.first()?;
            (self.peek(first)?, items.len())
        };
        if items.len() > most {
            return None;
        }
        let ty = Ty::Seq(Box::new(item.clone()), most);
        let seq = self.result(ty.clone(), 0)?;
        self.emit(Inst::Zero {
            to: seq.at,
            width: ty.width(),
        });
        self.emit(Inst::Set(seq.at, i64::try_from(items.len()).ok()?));
        let mut at = seq.at.checked_add(1)?;
        let mut varies = 0;
        for each in items {
            let given = self.typed(each, &item)?;
            varies |= given.varies;
            self.copy_into(at, &given);
            at = at.checked_add(item.width())?;
        }
        Some(Span { varies, ..seq })
    }

    fn apply(
        &mut self,
        operator: Operator,
        items: &[Expression],
        want: Option<&Ty>,
    ) -> Option<Span> {
        match operator {
            Operator::Not => {
                let from = self.truth(one(items)?)?;
                let to = self.result(Ty::Bool, from.varies)?;
                self.emit(Inst::Not(to.at, from.at));
                Some(to)
            }
            Operator::Negate => {
                let from = self.int(one(items)?)?;
                let to = self.result(Ty::Int, from.varies)?;
                self.emit(Inst::Negate(to.at, from.at));
                Some(to)
            }
            Operator::SomeOf => {
                let inner = match want {
                    Some(Ty::Opt(inner)) => Some((**inner).clone()),
                    _ => None,
                };
                let given = self.expression(one(items)?, inner.as_ref())?;
                if matches!(given.ty, Ty::Opt(_)) {
                    return Some(given);
                }
                let ty = Ty::Opt(Box::new(given.ty.clone()));
                self.coerce(given, &ty)
            }
            Operator::Unwrap => {
                let wanted = want.map(|ty| Ty::Opt(Box::new(ty.clone())));
                let given = self.expression(one(items)?, wanted.as_ref())?;
                match &given.ty {
                    Ty::Opt(inner) => {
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
                    Operator::Fit(ty) => Bound::Fit(ty),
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
                let to = self.result(Ty::Bool, left.varies | right.varies)?;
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
                let to = self.result(Ty::Int, left.varies | right.varies)?;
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
            Operator::Seq(seq_operator) => self.seq(seq_operator, items, want),
            Operator::Assert => {
                let holds = self.truth(one(items)?)?;
                self.emit(Inst::BailUnless(holds.at));
                let at = self.regs.constant(&Ty::Bool, &Value::Bool(true))?;
                Some(Span::fixed(at, Ty::Bool))
            }
            _ => None,
        }
    }

    fn equal(&mut self, items: &[Expression], operator: Operator) -> Option<Span> {
        let (left, right) = pair(items)?;
        let (first, second) = if lazy(left) || self.peek(left).is_none() {
            let second = self.expression(right, None)?;
            let first = self.expression(left, Some(&second.ty))?;
            (first, second)
        } else {
            let first = self.expression(left, None)?;
            let second = self.expression(right, Some(&first.ty))?;
            (first, second)
        };
        let to = self.result(Ty::Bool, first.varies | second.varies)?;
        let width = first.ty.width();
        if let (Ty::Bag(_), true) = (&first.ty, first.ty == second.ty) {
            self.emit(Inst::BagSame {
                to: to.at,
                left: first.at,
                right: second.at,
            });
        } else if matches!(first.ty, Ty::Bag(_)) || matches!(second.ty, Ty::Bag(_)) {
            return None;
        } else if first.ty == second.ty {
            self.emit(Inst::Same {
                to: to.at,
                left: first.at,
                right: second.at,
                width,
            });
        } else if first.ty == Ty::Opt(Box::new(second.ty.clone())) {
            self.emit(Inst::SameAsPresent {
                to: to.at,
                optional: first.at,
                plain: second.at,
                width: second.ty.width(),
            });
        } else if second.ty == Ty::Opt(Box::new(first.ty.clone())) {
            self.emit(Inst::SameAsPresent {
                to: to.at,
                optional: second.at,
                plain: first.at,
                width,
            });
        } else if let (Ty::Seq(item, _), Ty::Seq(other, _)) = (&first.ty, &second.ty)
            && item == other
        {
            let most = first.ty.width().max(second.ty.width());
            let longest = match (&first.ty, &second.ty) {
                (Ty::Seq(_, first_length), Ty::Seq(_, second_length)) => {
                    (*first_length).max(*second_length)
                }
                _ => return None,
            };
            let ty = Ty::Seq(item.clone(), longest);
            let first = self.coerce(first, &ty)?;
            let second = self.coerce(second, &ty)?;
            self.emit(Inst::Same {
                to: to.at,
                left: first.at,
                right: second.at,
                width: most,
            });
        } else if matches!((&first.ty, &second.ty), (Ty::Opt(_), Ty::Opt(_))) {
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
        want: Option<&Ty>,
    ) -> Option<Span> {
        let (first, rest) = items.split_first()?;
        let peeked = match (want, operator) {
            (Some(ty @ Ty::Set(_)), _) => Some(ty.clone()),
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
        if let Ty::Bag(space) = &set.ty {
            let space = Arc::clone(space);
            return self.bag(operator, &set, rest, &space);
        }
        let Ty::Set(space) = &set.ty else {
            return None;
        };
        let space = Arc::clone(space);
        match operator {
            SetOperator::Has => {
                let rank = self.rank(one(rest)?, &space)?;
                let to = self.result(Ty::Bool, set.varies | rank.varies)?;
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
                let other = self.typed(one(rest)?, &set.ty)?;
                let (bin, ty) = match operator {
                    SetOperator::Union => (SetBin::Union, set.ty.clone()),
                    SetOperator::Intersect => (SetBin::Intersect, set.ty.clone()),
                    SetOperator::Subtract => (SetBin::Subtract, set.ty.clone()),
                    _ => (SetBin::IsSubset, Ty::Bool),
                };
                let to = self.result(ty, set.varies | other.varies)?;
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
                let to = self.result(Ty::Int, set.varies)?;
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
                let ty = if operator == SetOperator::Has {
                    Ty::Bool
                } else {
                    bag.ty.clone()
                };
                let to = self.result(ty, bag.varies | item.varies)?;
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
                let to = self.result(Ty::Int, bag.varies)?;
                self.emit(Inst::BagSize(to.at, bag.at));
                Some(to)
            }
            _ => None,
        }
    }

    fn bag_of(&mut self, items: &[Expression], ty: &Ty) -> Option<Span> {
        let Ty::Bag(space) = ty else {
            return None;
        };
        let space = Arc::clone(space);
        let mut bag = self.result(ty.clone(), 0)?;
        self.emit(Inst::BagEmpty(bag.at));
        for item in items {
            let item = self.typed(item, &space.item)?;
            let next = self.result(ty.clone(), bag.varies | item.varies)?;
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
        want: Option<&Ty>,
    ) -> Option<Span> {
        let (first, rest) = items.split_first()?;
        let wanted = match want {
            Some(ty @ Ty::Map(..)) => Some(ty),
            _ => None,
        };
        let map = self.expression(first, wanted)?;
        let Ty::Map(space, value) = &map.ty else {
            return None;
        };
        let (space, value) = (Arc::clone(space), (**value).clone());
        let stride = value.width().checked_add(1)?;
        let slot_ty = Ty::Opt(Box::new(value.clone()));
        match (operator, rest) {
            (MapOperator::Size | MapOperator::Keys, []) => {
                let keys = operator == MapOperator::Keys;
                if keys && space.keys.values.len() > 64 {
                    return None;
                }
                let ty = if keys {
                    Ty::Set(Arc::clone(&space))
                } else {
                    Ty::Int
                };
                let to = self.result(ty, map.varies)?;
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
                    map.part(rank.checked_mul(stride)?, slot_ty)?
                } else {
                    let rank = self.rank(key, &space)?;
                    let to = self.result(slot_ty, map.varies | rank.varies)?;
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
                    MapOperator::Has => slot.part(0, Ty::Bool),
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
                    let present = self.result(Ty::Bool, 0)?;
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

    fn seq(
        &mut self,
        operator: SeqOperator,
        items: &[Expression],
        want: Option<&Ty>,
    ) -> Option<Span> {
        let (first, rest) = items.split_first()?;
        let wanted = match want {
            Some(ty @ Ty::Seq(..)) => Some(ty),
            _ => None,
        };
        let seq = self.expression(first, wanted)?;
        let Ty::Seq(item, most) = &seq.ty else {
            return None;
        };
        let (item, most) = ((**item).clone(), *most);
        let width = item.width();
        let found_ty = Ty::Opt(Box::new(item.clone()));
        match (operator, rest) {
            (SeqOperator::Size, []) => seq.part(0, Ty::Int),
            (SeqOperator::Get | SeqOperator::Nth, [index]) => {
                let index = self.int(index)?;
                let to = self.result(found_ty, seq.varies | index.varies)?;
                self.emit(Inst::SeqAt {
                    to: to.at,
                    seq: seq.at,
                    index: index.at,
                    width,
                });
                if operator == SeqOperator::Nth {
                    self.emit(Inst::BailUnless(to.at));
                    return to.part(1, item);
                }
                Some(to)
            }
            (SeqOperator::First | SeqOperator::Last | SeqOperator::Head, []) => {
                let to = self.result(found_ty, seq.varies)?;
                self.emit(Inst::SeqEnd {
                    to: to.at,
                    seq: seq.at,
                    width,
                    last: operator == SeqOperator::Last,
                });
                if operator == SeqOperator::Head {
                    self.emit(Inst::BailUnless(to.at));
                    return to.part(1, item);
                }
                Some(to)
            }
            (SeqOperator::Push, [given]) => {
                let given = self.typed(given, &item)?;
                let seq = self.owned(seq)?;
                self.emit(Inst::SeqPush {
                    seq: seq.at,
                    from: given.at,
                    width,
                    most,
                });
                Some(Span {
                    varies: seq.varies | given.varies,
                    ..seq
                })
            }
            (SeqOperator::Shift | SeqOperator::Pop | SeqOperator::Tail, []) => {
                if operator == SeqOperator::Tail {
                    self.emit(Inst::BailUnless(seq.at));
                }
                let seq = self.owned(seq)?;
                self.emit(Inst::SeqDrop {
                    seq: seq.at,
                    width,
                    first: operator != SeqOperator::Pop,
                });
                Some(seq)
            }
            (SeqOperator::Includes, [given]) => {
                let given = self.typed(given, &item)?;
                let to = self.result(Ty::Bool, seq.varies | given.varies)?;
                self.emit(Inst::SeqHas {
                    to: to.at,
                    seq: seq.at,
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
            Expression::Const(value @ (Value::Set(_) | Value::Seq(_))) => self.listed(value)?,
            _ => self.expression(source, None)?,
        };
        if let Ty::Bag(space) = &source.ty {
            let space = Arc::clone(space);
            return self.bag_sweep(sweep, kind, slot, &source, body, &space);
        }
        let result_ty = match (sweep, kind, &source.ty) {
            (Sweep::Every | Sweep::Some, _, _) => Ty::Bool,
            (Sweep::Filter, Shelf::Set, Ty::Set(_)) | (Sweep::Filter, Shelf::Seq, Ty::Seq(..)) => {
                source.ty.clone()
            }
            _ => return None,
        };
        let to = self.result(result_ty, 0)?;
        match sweep {
            Sweep::Every => self.emit(Inst::Set(to.at, 1)),
            Sweep::Some => self.emit(Inst::Set(to.at, 0)),
            Sweep::Filter => self.emit(Inst::Zero {
                to: to.at,
                width: to.ty.width(),
            }),
        };
        let (item_ty, cursor, step) = self.cursor(&source)?;
        let var = self.regs.alloc(item_ty.width())?;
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
                    width: item_ty.width(),
                });
                next
            }
        };
        let item = Span {
            at: var,
            ty: item_ty.clone(),
            owned: false,
            varies: 0,
        };
        let (passed, varies) = self.loop_body(slot, item, body, source.varies)?;
        match sweep {
            Sweep::Every | Sweep::Some => self.decide(sweep, passed.at, top, to.at),
            Sweep::Filter => {
                let skip = self.emit(Inst::JumpUnless(passed.at, 0));
                match (&step, &to.ty) {
                    (Step::Bits(..), _) => {
                        self.emit(Inst::AddBit {
                            set: to.at,
                            bit: cursor,
                        });
                    }
                    (Step::Items(..), Ty::Seq(_, most)) => {
                        self.emit(Inst::SeqPush {
                            seq: to.at,
                            from: var,
                            width: item_ty.width(),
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
        let result_ty = match (sweep, kind) {
            (Sweep::Every | Sweep::Some, _) => Ty::Bool,
            (Sweep::Filter, Shelf::Set) => source.ty.clone(),
            (Sweep::Filter, Shelf::Seq) => return None,
        };
        let to = self.result(result_ty, 0)?;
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
            ty: space.item.clone(),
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

    fn cursor(&mut self, source: &Span) -> Option<(Ty, usize, Step)> {
        match &source.ty {
            Ty::Set(space) => {
                let left = self.regs.alloc(1)?;
                let bit = self.regs.alloc(1)?;
                self.emit(Inst::Copy {
                    to: left,
                    from: source.at,
                    width: 1,
                });
                Some((space.item.clone(), bit, Step::Bits(left, Arc::clone(space))))
            }
            Ty::Seq(item, _) => {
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
        self.env.push((
            slot,
            Span {
                varies: own,
                ..item
            },
        ));
        self.depth = self.depth.checked_add(1)?;
        let passed = self.truth(body);
        self.depth = self.depth.saturating_sub(1);
        self.env.pop();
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
            Value::Seq(items) => items.iter().collect(),
            _ => return None,
        };
        let item = match items.first() {
            Some(first) => guess(first)?,
            None => Ty::Int,
        };
        let ty = Ty::Seq(Box::new(item), items.len());
        let as_seq = Value::seq(items.into_iter().cloned().collect());
        let at = self.regs.constant(&ty, &as_seq)?;
        Some(Span::fixed(at, ty))
    }

    fn peek(&mut self, expression: &Expression) -> Option<Ty> {
        Some(match expression {
            Expression::Const(value) => guess(value)?,
            Expression::Field(index) => self.fields.get(*index)?.as_ref()?.ty.clone(),
            Expression::Local(slot) => {
                if let Some((_, ty)) = self.peeked.iter().rev().find(|(bound, _)| bound == slot) {
                    ty.clone()?
                } else if let Some(inlined) = self.inlined_at(*slot) {
                    self.peek(&inlined)?
                } else {
                    self.env
                        .iter()
                        .rev()
                        .find(|(bound, _)| bound == slot)?
                        .1
                        .ty
                        .clone()
                }
            }
            Expression::Apply(operator, items) => self.peek_apply(*operator, items)?,
            Expression::Choose(_, yes, no) => self.peek(yes).or_else(|| self.peek(no))?,
            Expression::Bind { slot, value, body } => {
                let held = self.peek(value);
                self.peeked.push((*slot, held));
                let ty = self.peek(body);
                self.peeked.pop();
                ty?
            }
            Expression::Record(fields) => {
                let typed: Option<Vec<(Symbol, Ty)>> = fields
                    .iter()
                    .map(|(name, inner)| Some((*name, self.peek(inner)?)))
                    .collect();
                if let Some(mut typed) = typed {
                    typed.sort_by_key(|(name, _)| *name);
                    Ty::Record(typed)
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
            Expression::Sweep { .. } | Expression::And(..) | Expression::Or(..) => Ty::Bool,
            _ => return None,
        })
    }

    fn peek_apply(&mut self, operator: Operator, items: &[Expression]) -> Option<Ty> {
        Some(match operator {
            Operator::Not
            | Operator::Equal
            | Operator::Differ
            | Operator::Order(_)
            | Operator::Assert
            | Operator::Set(SetOperator::Has | SetOperator::IsSubset) => Ty::Bool,
            Operator::Negate
            | Operator::Math(_)
            | Operator::Safe
            | Operator::Fit(_)
            | Operator::Set(SetOperator::Size)
            | Operator::Map(MapOperator::Size)
            | Operator::Seq(SeqOperator::Size) => Ty::Int,
            Operator::SomeOf => {
                let inner = self.peek(one(items)?)?;
                match inner {
                    Ty::Opt(_) => inner,
                    other => Ty::Opt(Box::new(other)),
                }
            }
            Operator::Unwrap => match self.peek(one(items)?)? {
                Ty::Opt(inner) => *inner,
                other => other,
            },
            Operator::Set(_) => self.peek(items.first()?)?,
            Operator::Map(map_operator) => {
                let map = self.peek(items.first()?)?;
                let Ty::Map(space, value) = &map else {
                    return None;
                };
                match map_operator {
                    MapOperator::Has => Ty::Bool,
                    MapOperator::Get => Ty::Opt(value.clone()),
                    MapOperator::MustGet => (**value).clone(),
                    MapOperator::Keys => Ty::Set(Arc::clone(space)),
                    _ => map,
                }
            }
            Operator::Seq(seq_operator) => {
                let seq = self.peek(items.first()?)?;
                let Ty::Seq(item, _) = &seq else {
                    return None;
                };
                match seq_operator {
                    SeqOperator::Get | SeqOperator::First | SeqOperator::Last => {
                        Ty::Opt(item.clone())
                    }
                    SeqOperator::Nth | SeqOperator::Head => (**item).clone(),
                    SeqOperator::Includes => Ty::Bool,
                    _ => seq,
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
