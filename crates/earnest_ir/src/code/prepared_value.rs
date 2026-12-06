use super::cond::Cond;
use super::number::{Number, Stop};
use super::shared::{Recall, Shared};
use crate::eval::{
    Folding, OWN_SLOT, Test, applied, changed, each, field_of, fields_of, mapped, named,
    wrong_or_null,
};
use crate::{
    Expression, Fault, Frame, MapOperator, Operator, SequenceOperator, SetOperator, Shelf, Sweep,
};
use earnest_value::{Symbol, Value};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(super) enum Place {
    Field(usize),
    Local(usize),
    Own(usize),
    Get(Box<Self>, Symbol),
}

impl Place {
    fn local(slot: usize) -> Self {
        if slot & OWN_SLOT == 0 {
            Self::Local(slot)
        } else {
            Self::Own(slot ^ OWN_SLOT)
        }
    }

    pub(super) fn of(expression: &Expression) -> Option<Self> {
        match expression.plain() {
            Expression::Field(index) => Some(Self::Field(*index)),
            Expression::Local(slot) => Some(Self::local(*slot)),
            Expression::Get(inner, name) => Some(Self::Get(Box::new(Self::of(inner)?), *name)),
            _ => None,
        }
    }

    pub(super) fn find<'f>(&self, frame: &'f Frame<'_>) -> Result<&'f Value, Fault> {
        match self {
            Self::Field(index) => frame.state.get(*index).ok_or(Fault::WrongKind),
            Self::Local(slot) => frame.locals.get(*slot).ok_or(Fault::WrongKind),
            Self::Own(at) => frame.own(*at).ok_or(Fault::WrongKind),
            Self::Get(inner, name) => {
                let record = inner.find(frame)?;
                record.field(*name).ok_or_else(|| wrong_or_null(record))
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Binding<T> {
    slot: usize,
    unit: u64,
    keeps: bool,
    value: Arc<PreparedValue>,
    recalled_by: Option<Recall>,
    pub(super) body: T,
}

impl<T> Binding<T> {
    pub(super) fn of(slot: usize, value: &Expression, body: T, shared: &Shared) -> Self {
        Self {
            slot,
            unit: shared.unit(),
            keeps: shared.keeps(slot),
            value: shared.form_of(slot, value),
            recalled_by: shared.recalled_by(slot),
            body,
        }
    }

    pub(super) fn enter(&self, frame: &mut Frame<'_>) -> Result<(), Fault> {
        if self.keeps && frame.kept(self.unit, self.slot) {
            return Ok(());
        }
        if let Some(recall) = &self.recalled_by {
            return self.recall(recall, frame);
        }
        let bound = self.value.eval(frame)?;
        frame.write(self.unit, self.slot, bound);
        if self.keeps {
            frame.keep(self.slot);
        }
        Ok(())
    }

    #[inline(never)]
    fn recall(&self, recall: &Recall, frame: &mut Frame<'_>) -> Result<(), Fault> {
        let Recall { set, inputs } = recall;
        let bound = if let Some(answer) = frame.recall(self.slot, *set, inputs) {
            answer
        } else {
            let answer = self.value.eval(frame)?;
            frame.remember(self.slot, *set, inputs, &answer);
            answer
        };
        frame.write(self.unit, self.slot, bound);
        frame.keep(self.slot);
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub(super) struct Sweeping {
    sweep: Sweep,
    shelf: Shelf,
    slot: usize,
    unit: u64,
    source: PreparedValue,
    body: Cond,
}

#[derive(Clone, Debug)]
pub(super) struct Carrying {
    shelf: Shelf,
    total: usize,
    item: usize,
    unit: u64,
    source: PreparedValue,
    start: PreparedValue,
    body: PreparedValue,
}

#[derive(Clone, Debug)]
pub(super) struct Growing {
    shelf: Shelf,
    item: usize,
    unit: u64,
    source: PreparedValue,
    start: PreparedValue,
    step: Step,
}

#[derive(Clone, Debug)]
enum Step {
    Add(PreparedValue),
    Push(PreparedValue),
    Put(PreparedValue, PreparedValue),
}

#[derive(Clone, Debug)]
pub(super) enum PreparedValue {
    Const(Value),
    Read(Place),
    Number(Number),
    Cond(Cond),
    Choose(Box<(Cond, Self, Self)>),
    Bind(Box<Binding<Self>>),
    Get(Box<Self>, Symbol),
    Record(Box<[(Symbol, Self)]>),
    With(Box<Self>, Box<[(Symbol, Self)]>),
    Apply(Operator, Box<[Self]>),
    SetOf(Box<[Self]>),
    SequenceOf(Box<[Self]>),
    MapOf(Box<[(Self, Self)]>),
    Sweep(Box<Sweeping>),
    Fold(Box<Carrying>),
    Grow(Box<Growing>),
}

fn all_of(items: &[Expression], shared: &Shared) -> Box<[PreparedValue]> {
    items
        .iter()
        .map(|item| PreparedValue::of(item, shared))
        .collect()
}

fn constants(items: &[PreparedValue]) -> Option<Vec<Value>> {
    items.iter().map(PreparedValue::constant).collect()
}

fn all_named(fields: &[(Symbol, Expression)], shared: &Shared) -> Box<[(Symbol, PreparedValue)]> {
    fields
        .iter()
        .map(|(name, inner)| (*name, PreparedValue::of(inner, shared)))
        .collect()
}

impl PreparedValue {
    pub(super) fn of(expression: &Expression, shared: &Shared) -> Self {
        let expression = expression.plain();
        match expression {
            Expression::Const(Value::Bool(flag)) => Self::Cond(Cond::Const(*flag)),
            Expression::Const(value) => Self::Const(value.clone()),
            Expression::Field(index) => Self::Read(Place::Field(*index)),
            Expression::Local(slot) => Self::Read(Place::local(*slot)),
            Expression::Get(inner, name) => match Place::of(inner) {
                Some(place) => Self::Read(Place::Get(Box::new(place), *name)),
                None => Self::Get(Box::new(Self::of(inner, shared)), *name),
            },
            Expression::Choose(test, yes, no) => Self::Choose(Box::new((
                Cond::of(test, shared),
                Self::of(yes, shared),
                Self::of(no, shared),
            ))),
            Expression::Bind { slot, value, body } => {
                let binding = Binding::of(*slot, value, Self::of(body, shared), shared);
                Self::Bind(Box::new(binding))
            }
            Expression::Record(fields) => {
                let fields = all_named(fields, shared);
                fields
                    .iter()
                    .map(|(name, inner)| Some((*name, inner.constant()?)))
                    .collect::<Option<Vec<_>>>()
                    .map_or(Self::Record(fields), |built| {
                        Self::Const(Value::record(built))
                    })
            }
            Expression::With(base, changes) => {
                Self::With(Box::new(Self::of(base, shared)), all_named(changes, shared))
            }
            Expression::SetOf(items) => {
                let items = all_of(items, shared);
                constants(&items).map_or(Self::SetOf(items), |built| {
                    Self::Const(Value::set(built.into_iter().collect()))
                })
            }
            Expression::SequenceOf(items) => {
                let items = all_of(items, shared);
                constants(&items).map_or(Self::SequenceOf(items), |built| {
                    Self::Const(Value::sequence(built))
                })
            }
            Expression::MapOf(entries) => {
                let entries: Box<[(Self, Self)]> = entries
                    .iter()
                    .map(|(key, value)| (Self::of(key, shared), Self::of(value, shared)))
                    .collect();
                entries
                    .iter()
                    .map(|(key, value)| Some((key.constant()?, value.constant()?)))
                    .collect::<Option<_>>()
                    .map_or(Self::MapOf(entries), |built| Self::Const(Value::map(built)))
            }
            Expression::Sweep {
                sweep,
                shelf,
                slot,
                source,
                body,
            } => Self::Sweep(Box::new(Sweeping {
                sweep: *sweep,
                shelf: *shelf,
                slot: *slot,
                unit: shared.unit(),
                source: Self::of(source, shared),
                body: Cond::of(body, shared),
            })),
            Expression::Fold {
                shelf,
                source,
                start,
                total,
                item,
                body,
            } => Self::folded(*shelf, [source, start, body], [*total, *item], shared),
            Expression::And(..) | Expression::Or(..) => Self::Cond(Cond::of(expression, shared)),
            Expression::Apply(operator, arguments) => {
                if let Some(number) = Number::shaped(expression, shared) {
                    Self::Number(number)
                } else if let Some(cond) = Cond::shaped(expression, shared) {
                    Self::Cond(cond)
                } else {
                    Self::Apply(*operator, all_of(arguments, shared))
                }
            }
        }
    }

    fn folded(
        shelf: Shelf,
        parts: [&Expression; 3],
        [total, item]: [usize; 2],
        shared: &Shared,
    ) -> Self {
        let [source, start, body] = parts;
        let source = Self::of(source, shared);
        let start = Self::of(start, shared);
        match Step::of(body, total, shared) {
            Some(step) => Self::Grow(Box::new(Growing {
                shelf,
                item,
                unit: shared.unit(),
                source,
                start,
                step,
            })),
            None => Self::Fold(Box::new(Carrying {
                shelf,
                total,
                item,
                unit: shared.unit(),
                source,
                start,
                body: Self::of(body, shared),
            })),
        }
    }

    fn constant(&self) -> Option<Value> {
        match self {
            Self::Const(value) => Some(value.clone()),
            Self::Cond(Cond::Const(flag)) => Some(Value::Bool(*flag)),
            _ => None,
        }
    }

    pub(super) fn eval(&self, frame: &mut Frame<'_>) -> Result<Value, Fault> {
        match self {
            Self::Const(value) => Ok(value.clone()),
            Self::Read(place) => place.find(frame).cloned(),
            Self::Number(number) => number.eval(frame).map(Value::Int).map_err(Stop::fault),
            Self::Cond(cond) => cond.eval(frame).map(Value::Bool),
            Self::Choose(branches) => {
                if branches.0.eval(frame)? {
                    branches.1.eval(frame)
                } else {
                    branches.2.eval(frame)
                }
            }
            Self::Bind(binding) => {
                binding.enter(frame)?;
                binding.body.eval(frame)
            }
            Self::Get(inner, name) => field_of(&inner.eval(frame)?, *name),
            Self::Record(fields) => Ok(Value::record(named(fields, frame, Self::eval)?)),
            Self::With(base, changes) => {
                let fields = fields_of(base.eval(frame)?)?;
                Ok(changed(fields, named(changes, frame, Self::eval)?))
            }
            Self::Apply(operator, arguments) => applied(*operator, arguments, frame, Self::eval),
            Self::SetOf(items) => Ok(Value::set(
                each(items, frame, Self::eval)?.into_iter().collect(),
            )),
            Self::SequenceOf(items) => Ok(Value::sequence(each(items, frame, Self::eval)?)),
            Self::MapOf(entries) => mapped(entries, frame, Self::eval),
            Self::Sweep(sweeping) => {
                let test = Test {
                    sweep: sweeping.sweep,
                    shelf: sweeping.shelf,
                    slot: sweeping.slot,
                    body: &sweeping.body,
                    unit: sweeping.unit,
                };
                test.over(&sweeping.source.eval(frame)?, frame, Cond::eval)
            }
            Self::Fold(carrying) => {
                let collection = carrying.source.eval(frame)?;
                let first = carrying.start.eval(frame)?;
                let folding = Folding {
                    shelf: carrying.shelf,
                    total: carrying.total,
                    item: carrying.item,
                    body: &carrying.body,
                    unit: carrying.unit,
                };
                folding.over(&collection, first, frame, Self::eval)
            }
            Self::Grow(growing) => growing.eval(frame),
        }
    }
}

impl Step {
    fn of(body: &Expression, total: usize, shared: &Shared) -> Option<Self> {
        let Expression::Apply(operator, arguments) = body else {
            return None;
        };
        let (Some(Expression::Local(read)), rest) = (arguments.first(), arguments.get(1..)?) else {
            return None;
        };
        if *read != total || rest.iter().any(|part| reads(part, total)) {
            return None;
        }
        match (operator, rest) {
            (Operator::Set(SetOperator::Add), [added]) => {
                Some(Self::Add(PreparedValue::of(added, shared)))
            }
            (Operator::Sequence(SequenceOperator::Push), [pushed]) => {
                Some(Self::Push(PreparedValue::of(pushed, shared)))
            }
            (Operator::Map(MapOperator::Set), [key, value]) => Some(Self::Put(
                PreparedValue::of(key, shared),
                PreparedValue::of(value, shared),
            )),
            _ => None,
        }
    }

    fn apply(&self, so_far: &mut Value, frame: &mut Frame<'_>) -> Result<(), Fault> {
        match self {
            Self::Add(added) => {
                let added = added.eval(frame)?;
                match so_far {
                    Value::Set(items) => Arc::make_mut(items).insert(added),
                    other => return Err(wrong_or_null(other)),
                };
            }
            Self::Push(pushed) => {
                let pushed = pushed.eval(frame)?;
                match so_far {
                    Value::Sequence(items) => Arc::make_mut(items).push(pushed),
                    other => return Err(wrong_or_null(other)),
                }
            }
            Self::Put(key, value) => {
                let key = key.eval(frame)?;
                let value = value.eval(frame)?;
                match so_far {
                    Value::Map(entries) => Arc::make_mut(entries).insert(key, value),
                    other => return Err(wrong_or_null(other)),
                };
            }
        }
        Ok(())
    }
}

impl Growing {
    #[inline(never)]
    fn eval(&self, frame: &mut Frame<'_>) -> Result<Value, Fault> {
        let collection = self.source.eval(frame)?;
        let mut so_far = self.start.eval(frame)?;
        match (self.shelf, &collection) {
            (Shelf::Set, Value::Set(items)) => self.through(items.iter(), &mut so_far, frame)?,
            (Shelf::Sequence, Value::Sequence(items)) => {
                self.through(items.iter(), &mut so_far, frame)?;
            }
            (_, other) => return Err(wrong_or_null(other)),
        }
        Ok(so_far)
    }

    fn through<'v>(
        &self,
        items: impl Iterator<Item = &'v Value>,
        so_far: &mut Value,
        frame: &mut Frame<'_>,
    ) -> Result<(), Fault> {
        for item in items {
            if frame.out_of_time() {
                return Err(Fault::Stopped);
            }
            frame.write(self.unit, self.item, item.clone());
            self.step.apply(so_far, frame)?;
        }
        Ok(())
    }
}

fn reads(expression: &Expression, slot: usize) -> bool {
    if let Expression::Local(read) = expression {
        return *read == slot;
    }
    let mut found = false;
    expression.each_part(&mut |part| found |= reads(part, slot));
    found
}
