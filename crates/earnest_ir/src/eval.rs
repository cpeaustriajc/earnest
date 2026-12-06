use crate::{
    Expression, MapOperator, Math, Operator, Order, SequenceOperator, SetOperator, Shelf, Sweep,
};
use earnest_value::{BigInt, IntType, MOST_SAFE_INTEGER, Notation, Symbol, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

const TICKS_BETWEEN_CLOCK_READS: u32 = 1024;
const NO_ROUND: u64 = 0;
const FIRST_ROUND: u64 = 1;
pub(crate) const NO_UNIT: u64 = 0;

/// The most numbers [`Operator::Interval`] and [`Operator::Ascending`] build. A wider range is
/// [`Fault::TooWide`] instead of taking the machine's memory.
pub const MOST_RANGE_VALUES: u64 = 1_000_000;

/// Why an expression has no value in a state.
///
/// The search reports a fault as a finding with the path to the state. All but the last can
/// happen in a well-typed model. [`Fault::WrongKind`] means the expression itself is malformed,
/// which a model lowered by `earnest_semantic` never is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Fault {
    /// A value that must be present is `null`.
    NullRead,
    /// A number does not fit in 64 bits, or in a TypeScript model is past what a JavaScript
    /// number holds exactly. A Quint model's numbers have no size, so it gets this only for a
    /// power whose exponent is past 32 bits.
    Overflow,
    /// A remainder of Quint's `imod` with a negative number or a divisor below 1, on the 64-bit
    /// path. A Quint frame evaluates it again with whole numbers of any size, which take the
    /// floored remainder and have [`Fault::ByZero`] for zero, so a model never reports it.
    Remainder,
    /// A division of Quint's `idiv` with a negative number or a divisor below 1, on the 64-bit
    /// path. A Quint frame evaluates it again with whole numbers of any size, which take the
    /// floor of the exact quotient and have [`Fault::ByZero`] for zero, so a model never
    /// reports it.
    Division,
    /// A division or a remainder by zero, which has no value in any of the languages: Rust
    /// panics, JavaScript gives a number that is not whole, and Quint leaves it undefined.
    ByZero,
    /// A number is outside the integer type the model file gives it, where Rust stops a test
    /// build and wraps around in a release build.
    Outside(IntType),
    /// A map has no value for the key read, a sequence no item at the position read, or a
    /// choice among the tags of a value has no case for its tag.
    Missing,
    /// A power with a negative exponent, zero to the power zero, or a run of numbers that
    /// counts down, which the languages leave undefined.
    Undefined,
    /// An operation got a value of a kind it has no meaning for, too few arguments, or a field
    /// or slot that does not exist.
    WrongKind,
    /// A rule gives a value that is not a boolean.
    NotBoolean,
    /// `setToMap` of a Quint model met two pairs with one key and different values, which
    /// Quint's backends turn into different maps.
    KeyTwice,
    /// A range of whole numbers, `a.to(b)` or `range(a, b)` in a Quint model, holds more than
    /// [`MOST_RANGE_VALUES`] numbers.
    TooWide,
    /// The time limit passed while the expression was being evaluated. It says nothing about
    /// the model: the search drops the state it was evaluating.
    Stopped,
    /// An `assert` in a Quint action is false: `quint run` stops there with an error, where
    /// TLC takes it as a guard.
    Asserted,
}

impl Fault {
    /// The fault as the end of a sentence that starts with what was evaluated, such as "the
    /// rule `total` reads a value that is null".
    #[must_use]
    pub fn describe(self) -> String {
        match self {
            Self::NullRead => "reads a value that is null".to_owned(),
            Self::Overflow => "computes a number too large to hold".to_owned(),
            Self::Remainder => {
                "takes a remainder with a negative number or a divisor below 1".to_owned()
            }
            Self::Division => {
                "takes a division with a negative number or a divisor below 1".to_owned()
            }
            Self::ByZero => "takes a division or a remainder by zero".to_owned(),
            Self::Outside(value_type) => {
                format!("computes a number outside `{}`", value_type.name())
            }
            Self::Missing => "reads a key, a position or a case that is not there".to_owned(),
            Self::Undefined => {
                "computes a power or a run of numbers that is not defined".to_owned()
            }
            Self::WrongKind => "uses a value of the wrong kind".to_owned(),
            Self::NotBoolean => "does not give a boolean".to_owned(),
            Self::KeyTwice => "gives `setToMap` two pairs with one key, which Quint's backends \
                               keep differently (TLC the first in its order, the evaluator the \
                               last written)"
                .to_owned(),
            Self::TooWide => format!(
                "builds a range (`a.to(b)` or `range(a, b)`) of more than the \
                 {MOST_RANGE_VALUES} numbers a range may hold"
            ),
            Self::Stopped => "was stopped by the time limit".to_owned(),
            Self::Asserted => "finds an `assert` false, which `quint run` stops on as an error \
                               and TLC reads as a guard that disables the action"
                .to_owned(),
        }
    }
}

/// One state and the local values an expression is evaluated with.
///
/// Slots hold inputs, bindings and the current item of a test. Evaluation writes to them, so
/// reuse a frame only for expressions that were lowered together, such as one action's guard
/// and updates, or the actions of one [`crate::Code::across`] call, whose answers it keeps for
/// its state.
#[derive(Debug)]
pub struct Frame<'a> {
    pub(crate) state: &'a [Value],
    pub(crate) locals: Vec<Value>,
    deadline: Option<Instant>,
    ticks: u32,
    expired: bool,
    beyond_32_bits: bool,
    unbounded: bool,
    round: u64,
    writer: u64,
    kept_in: Vec<u64>,
    own: Vec<Own>,
    born: u64,
    recalled: Vec<Recalled>,
}

#[derive(Debug, Clone)]
struct Own {
    value: Value,
    kept_in: u64,
}

#[derive(Debug, Default)]
struct Recalled {
    born: u64,
    set: u64,
    answers: Vec<(Box<[Value]>, Value)>,
}

const MOST_ANSWERS_RECALLED: usize = 16;

pub(crate) const OWN_SLOT: usize = 1 << (usize::BITS - 1);

/// The local slots a [`Frame`] leaves behind, kept for [`Frame::reusing`].
#[derive(Debug, Default)]
pub struct Spare {
    locals: Vec<Value>,
    kept_in: Vec<u64>,
    own: Vec<Own>,
    round: u64,
    recalled: Vec<Recalled>,
}

impl<'a> Frame<'a> {
    /// A frame over `state` with `slots` local slots, all `null`.
    ///
    /// `slots` must be at least the `slots` of the action, rule, end or label being evaluated.
    #[must_use]
    pub fn new(state: &'a [Value], slots: usize) -> Self {
        Self {
            state,
            locals: std::iter::repeat_with(|| Value::Null).take(slots).collect(),
            deadline: None,
            ticks: 0,
            expired: false,
            beyond_32_bits: false,
            unbounded: false,
            round: FIRST_ROUND,
            writer: NO_UNIT,
            kept_in: Vec::new(),
            own: Vec::new(),
            born: FIRST_ROUND,
            recalled: Vec::new(),
        }
    }

    /// A frame over `state` with `slots` local slots, built from the buffers an earlier frame
    /// left in `spare`, so that a search does not allocate and clear them for every state.
    ///
    /// The slots hold what the earlier frame left in them, not `null`: use it only for code in
    /// which every local is bound before it is read, as in the actions, rules and ends of a
    /// [`crate::Model`]. No slot counts as kept from the earlier frame.
    #[must_use]
    pub fn reusing(state: &'a [Value], slots: usize, spare: Spare) -> Self {
        let Spare {
            mut locals,
            kept_in,
            own,
            round,
            recalled,
        } = spare;
        locals.resize(slots, Value::Null);
        let round = round.wrapping_add(1).max(FIRST_ROUND);
        // Not `..Self::new(state, 0)`: that builds three vectors to drop them, in every state.
        Self {
            state,
            locals,
            deadline: None,
            ticks: 0,
            expired: false,
            beyond_32_bits: false,
            unbounded: false,
            round,
            writer: NO_UNIT,
            kept_in,
            own,
            born: round,
            recalled,
        }
    }

    /// The buffers of this frame, for [`Frame::reusing`] to build the next frame from.
    #[must_use]
    pub fn into_spare(self) -> Spare {
        Spare {
            locals: self.locals,
            kept_in: self.kept_in,
            own: self.own,
            round: self.round,
            recalled: self.recalled,
        }
    }

    /// Makes the frame stop evaluation at `deadline`: a long loop in an expression then gives
    /// [`Fault::Stopped`]. `None` is no limit and costs nothing.
    #[must_use]
    pub fn until(mut self, deadline: Option<Instant>) -> Self {
        self.deadline = deadline;
        self
    }

    /// Makes the frame evaluate numbers as the language `notation` names has them: in
    /// [`Notation::Quint`] a whole number has no size, so arithmetic that leaves 64 bits gives
    /// a [`Value::Big`] where it would give [`Fault::Overflow`]. Pass the notation of the
    /// model's symbols.
    #[must_use]
    pub fn numbers_of(mut self, notation: Notation) -> Self {
        self.unbounded = matches!(notation, Notation::Quint(_));
        self
    }

    pub(crate) fn of_any_size<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        let was = self.unbounded;
        self.unbounded = true;
        let answer = run(self);
        self.unbounded = was;
        answer
    }

    /// Whether the deadline has passed. The clock is read once in every 1024 calls, and the
    /// answer stays true once it is true. A loop that may run long calls this on each pass.
    pub fn out_of_time(&mut self) -> bool {
        let Some(limit) = self.deadline else {
            return false;
        };
        self.ticks = self.ticks.wrapping_add(1);
        if !self.expired && self.ticks.is_multiple_of(TICKS_BETWEEN_CLOCK_READS) {
            self.expired = Instant::now() >= limit;
        }
        self.expired
    }

    /// Whether any arithmetic evaluated with this frame gave a number outside 32 bits, which
    /// TLC's integers can't hold.
    #[must_use]
    pub fn computed_beyond_32_bits(&self) -> bool {
        self.beyond_32_bits
    }

    pub(crate) fn note_beyond_32_bits(&mut self) {
        self.beyond_32_bits = true;
    }

    fn note_whole(&mut self, answer: &Evaluated) {
        self.beyond_32_bits |= match answer {
            Ok(Value::Int(number)) => i32::try_from(*number).is_err(),
            Ok(_) => true,
            Err(fault) => *fault == Fault::Overflow,
        };
    }

    pub(crate) fn note(&mut self, answer: &Result<i64, Fault>) {
        self.beyond_32_bits |= match answer {
            Ok(number) => i32::try_from(*number).is_err(),
            Err(fault) => *fault == Fault::Overflow,
        };
    }

    /// Puts `value` in `slot`, as the search does with an action's inputs. A slot the frame
    /// does not have is left out, and reading it later is [`Fault::WrongKind`].
    pub fn put(&mut self, slot: usize, value: Value) {
        self.writer = NO_UNIT;
        self.fill(slot, value);
    }

    /// Puts a copy of `value` in `slot`, the same as [`Frame::put`] with a clone of it, and
    /// faster when the slot already holds a number and `value` is one.
    #[inline]
    pub fn put_copy(&mut self, slot: usize, value: &Value) {
        self.writer = NO_UNIT;
        match (self.locals.get_mut(slot), value) {
            (Some(Value::Int(place)), Value::Int(number)) => *place = *number,
            (Some(place), _) => *place = value.clone(),
            (None, _) => {}
        }
    }

    pub(crate) fn write(&mut self, unit: u64, slot: usize, value: Value) {
        self.enter(unit);
        if slot & OWN_SLOT == 0 {
            self.fill(slot, value);
            return;
        }
        let at = slot ^ OWN_SLOT;
        match self.own.get_mut(at) {
            Some(place) => place.value = value,
            None => self.grow(at, value),
        }
    }

    #[cold]
    #[inline(never)]
    fn grow(&mut self, at: usize, value: Value) {
        let empty = Own {
            value: Value::Null,
            kept_in: NO_ROUND,
        };
        self.own.resize(at, empty);
        self.own.push(Own {
            value,
            kept_in: NO_ROUND,
        });
    }

    #[inline]
    pub(crate) fn own(&self, at: usize) -> Option<&Value> {
        self.own.get(at).map(|place| &place.value)
    }

    pub(crate) fn recall(&mut self, slot: usize, set: u64, key: &[usize]) -> Option<Value> {
        if slot & OWN_SLOT == 0 {
            return None;
        }
        let born = self.born;
        let recalled = self.recalled.get_mut(slot ^ OWN_SLOT)?;
        if recalled.born != born || recalled.set != set {
            recalled.born = born;
            recalled.set = set;
            recalled.answers.clear();
            return None;
        }
        let locals = &self.locals;
        recalled
            .answers
            .iter()
            .find(|(read, _)| {
                read.len() == key.len()
                    && read
                        .iter()
                        .zip(key)
                        .all(|(value, slot)| locals.get(*slot) == Some(value))
            })
            .map(|(_, answer)| answer.clone())
    }

    pub(crate) fn remember(&mut self, slot: usize, set: u64, key: &[usize], answer: &Value) {
        if slot & OWN_SLOT == 0 {
            return;
        }
        let at = slot ^ OWN_SLOT;
        if self.recalled.len() <= at {
            self.recalled
                .resize_with(at.saturating_add(1), Recalled::default);
        }
        let born = self.born;
        let read: Box<[Value]> = key
            .iter()
            .map(|slot| self.locals.get(*slot).cloned().unwrap_or(Value::Null))
            .collect();
        let Some(recalled) = self.recalled.get_mut(at) else {
            return;
        };
        if recalled.born != born || recalled.set != set {
            recalled.born = born;
            recalled.set = set;
            recalled.answers.clear();
        }
        if recalled.answers.len() < MOST_ANSWERS_RECALLED {
            recalled.answers.push((read, answer.clone()));
        }
    }

    pub(crate) fn kept(&mut self, unit: u64, slot: usize) -> bool {
        self.enter(unit);
        let kept_in = if slot & OWN_SLOT == 0 {
            self.kept_in.get(slot)
        } else {
            self.own.get(slot ^ OWN_SLOT).map(|place| &place.kept_in)
        };
        kept_in == Some(&self.round)
    }

    pub(crate) fn keep(&mut self, slot: usize) {
        if slot & OWN_SLOT != 0 {
            if let Some(place) = self.own.get_mut(slot ^ OWN_SLOT) {
                place.kept_in = self.round;
            }
            return;
        }
        if slot >= self.locals.len() {
            return;
        }
        if self.kept_in.len() < self.locals.len() {
            self.kept_in.resize(self.locals.len(), NO_ROUND);
        }
        if let Some(round) = self.kept_in.get_mut(slot) {
            *round = self.round;
        }
    }

    fn enter(&mut self, unit: u64) {
        if self.writer != unit {
            self.writer = unit;
            self.round = self.round.wrapping_add(1);
        }
    }

    fn fill(&mut self, slot: usize, value: Value) {
        if let Some(place) = self.locals.get_mut(slot) {
            *place = value;
        }
    }
}

type Evaluated = Result<Value, Fault>;

/// The value of `expression` in the state and locals of `frame`.
///
/// # Errors
///
/// A [`Fault`] when the expression has no value in this state.
pub fn eval(expression: &Expression, frame: &mut Frame<'_>) -> Result<Value, Fault> {
    match expression {
        Expression::Const(value) => Ok(value.clone()),
        Expression::Field(index) => frame.state.get(*index).cloned().ok_or(Fault::WrongKind),
        Expression::Local(slot) => frame.locals.get(*slot).cloned().ok_or(Fault::WrongKind),
        Expression::Apply(operator, arguments) => applied(*operator, arguments, frame, eval),
        Expression::And(left, right) => {
            Ok(Value::Bool(truth(left, frame)? && truth(right, frame)?))
        }
        Expression::Or(left, right) => Ok(Value::Bool(truth(left, frame)? || truth(right, frame)?)),
        Expression::Choose(test, yes, no) => {
            if truth(test, frame)? {
                eval(yes, frame)
            } else {
                eval(no, frame)
            }
        }
        Expression::Bind { slot, value, body } => {
            let bound = eval(value, frame)?;
            frame.put(*slot, bound);
            eval(body, frame)
        }
        Expression::Record(fields) => Ok(Value::record(named(fields, frame, eval)?)),
        Expression::Get(inner, name) => field_of(&eval(inner, frame)?, *name),
        Expression::With(base, changes) => {
            let fields = fields_of(eval(base, frame)?)?;
            Ok(changed(fields, named(changes, frame, eval)?))
        }
        Expression::SetOf(items) => Ok(Value::set(each(items, frame, eval)?.into_iter().collect())),
        Expression::SequenceOf(items) => Ok(Value::sequence(each(items, frame, eval)?)),
        Expression::MapOf(entries) => mapped(entries, frame, eval),
        Expression::Sweep {
            sweep,
            shelf,
            slot,
            source,
            body,
        } => {
            let test = Test {
                sweep: *sweep,
                shelf: *shelf,
                slot: *slot,
                body: &**body,
                unit: NO_UNIT,
            };
            test.over(&eval(source, frame)?, frame, truth)
        }
        Expression::Fold {
            shelf,
            source,
            start,
            total,
            item,
            body,
        } => {
            let collection = eval(source, frame)?;
            let first = eval(start, frame)?;
            let folding = Folding {
                shelf: *shelf,
                total: *total,
                item: *item,
                body: &**body,
                unit: NO_UNIT,
            };
            folding.over(&collection, first, frame, eval)
        }
    }
}

pub(crate) struct Folding<'b, B> {
    pub(crate) shelf: Shelf,
    pub(crate) total: usize,
    pub(crate) item: usize,
    pub(crate) body: &'b B,
    pub(crate) unit: u64,
}

impl<B> Folding<'_, B> {
    pub(crate) fn over(
        &self,
        collection: &Value,
        first: Value,
        frame: &mut Frame<'_>,
        step: impl Fn(&B, &mut Frame<'_>) -> Evaluated,
    ) -> Evaluated {
        match (self.shelf, collection) {
            (Shelf::Set, Value::Set(items)) => self.through(items.iter(), first, frame, step),
            (Shelf::Sequence, Value::Sequence(items)) => {
                self.through(items.iter(), first, frame, step)
            }
            (_, other) => Err(wrong_or_null(other)),
        }
    }

    fn through<'v>(
        &self,
        items: impl Iterator<Item = &'v Value>,
        first: Value,
        frame: &mut Frame<'_>,
        step: impl Fn(&B, &mut Frame<'_>) -> Evaluated,
    ) -> Evaluated {
        let mut so_far = first;
        for item in items {
            if frame.out_of_time() {
                return Err(Fault::Stopped);
            }
            frame.write(self.unit, self.total, so_far);
            frame.write(self.unit, self.item, item.clone());
            so_far = step(self.body, frame)?;
        }
        Ok(so_far)
    }
}

/// Whether `expression` is true in the state and locals of `frame`, for a guard or a rule.
///
/// # Errors
///
/// A [`Fault`] when the expression has no value in this state, and [`Fault::NullRead`] or
/// [`Fault::WrongKind`] when its value is not a boolean.
pub fn truth(expression: &Expression, frame: &mut Frame<'_>) -> Result<bool, Fault> {
    as_bool(&eval(expression, frame)?)
}

pub(crate) fn each<T>(
    items: &[T],
    frame: &mut Frame<'_>,
    evaluate: impl Fn(&T, &mut Frame<'_>) -> Evaluated,
) -> Result<Vec<Value>, Fault> {
    let mut built = Vec::with_capacity(items.len());
    for item in items {
        built.push(evaluate(item, frame)?);
    }
    Ok(built)
}

pub(crate) fn named<T>(
    fields: &[(Symbol, T)],
    frame: &mut Frame<'_>,
    evaluate: impl Fn(&T, &mut Frame<'_>) -> Evaluated,
) -> Result<Vec<(Symbol, Value)>, Fault> {
    let mut built = Vec::with_capacity(fields.len());
    for (name, inner) in fields {
        built.push((*name, evaluate(inner, frame)?));
    }
    Ok(built)
}

pub(crate) fn mapped<T>(
    entries: &[(T, T)],
    frame: &mut Frame<'_>,
    evaluate: impl Fn(&T, &mut Frame<'_>) -> Evaluated,
) -> Evaluated {
    let mut built = BTreeMap::new();
    for (key, value) in entries {
        built.insert(evaluate(key, frame)?, evaluate(value, frame)?);
    }
    Ok(Value::map(built))
}

pub(crate) fn field_of(record: &Value, name: Symbol) -> Evaluated {
    record
        .field(name)
        .cloned()
        .ok_or_else(|| wrong_or_null(record))
}

pub(crate) fn fields_of(record: Value) -> Result<Vec<(Symbol, Value)>, Fault> {
    match record {
        Value::Record(fields) => Ok(Arc::unwrap_or_clone(fields)),
        other => Err(wrong_or_null(&other)),
    }
}

pub(crate) fn changed(mut fields: Vec<(Symbol, Value)>, changes: Vec<(Symbol, Value)>) -> Value {
    for (name, value) in changes {
        match fields.iter_mut().find(|(key, _)| *key == name) {
            Some((_, place)) => *place = value,
            None => fields.push((name, value)),
        }
    }
    Value::record(fields)
}

pub(crate) struct Test<'b, B> {
    pub(crate) sweep: Sweep,
    pub(crate) shelf: Shelf,
    pub(crate) slot: usize,
    pub(crate) body: &'b B,
    pub(crate) unit: u64,
}

impl<B> Test<'_, B> {
    pub(crate) fn over(
        &self,
        collection: &Value,
        frame: &mut Frame<'_>,
        judge: impl Fn(&B, &mut Frame<'_>) -> Result<bool, Fault>,
    ) -> Evaluated {
        match collection {
            Value::Set(items) => self.through(items.iter(), frame, judge),
            Value::Sequence(items) => self.through(items.iter(), frame, judge),
            other => Err(wrong_or_null(other)),
        }
    }

    fn through<'v>(
        &self,
        items: impl Iterator<Item = &'v Value>,
        frame: &mut Frame<'_>,
        judge: impl Fn(&B, &mut Frame<'_>) -> Result<bool, Fault>,
    ) -> Evaluated {
        let mut kept = Vec::new();
        for item in items {
            if frame.out_of_time() {
                return Err(Fault::Stopped);
            }
            frame.write(self.unit, self.slot, item.clone());
            let passed = judge(self.body, frame)?;
            match self.sweep {
                Sweep::Every if !passed => return Ok(Value::Bool(false)),
                Sweep::Some if passed => return Ok(Value::Bool(true)),
                Sweep::Filter if passed => kept.push(item.clone()),
                Sweep::Every | Sweep::Some | Sweep::Filter => {}
            }
        }
        Ok(self.gathered(kept))
    }

    fn gathered(&self, kept: Vec<Value>) -> Value {
        match (self.sweep, self.shelf) {
            (Sweep::Every, _) => Value::Bool(true),
            (Sweep::Some, _) => Value::Bool(false),
            (Sweep::Filter, Shelf::Set) => Value::set(kept.into_iter().collect()),
            (Sweep::Filter, Shelf::Sequence) => Value::sequence(kept),
        }
    }
}

pub(crate) fn applied<T>(
    operator: Operator,
    arguments: &[T],
    frame: &mut Frame<'_>,
    evaluate: impl Fn(&T, &mut Frame<'_>) -> Evaluated,
) -> Evaluated {
    let mut remaining = arguments.iter();
    let first = match remaining.next() {
        Some(argument) => evaluate(argument, frame)?,
        None => return Err(Fault::WrongKind),
    };
    let second = remaining
        .next()
        .map(|argument| evaluate(argument, frame))
        .transpose()?;
    let third = remaining
        .next()
        .map(|argument| evaluate(argument, frame))
        .transpose()?;
    for argument in remaining {
        evaluate(argument, frame)?;
    }
    match operator {
        Operator::Not => Ok(Value::Bool(!as_bool(&first)?)),
        Operator::Negate => as_int(&first)
            .and_then(|number| number.checked_neg().ok_or(Fault::Overflow))
            .map(Value::Int)
            .or_else(|fault| beyond(operator, (&first, None), fault, frame)),
        Operator::Unwrap if first == Value::Null => Err(Fault::NullRead),
        Operator::SomeOf | Operator::Unwrap => Ok(first),
        Operator::Safe | Operator::Fit(_) if matches!(first, Value::Big(_)) => {
            Err(bound_fault(operator))
        }
        Operator::Safe if is_safe(as_int(&first)?) => Ok(first),
        Operator::Safe => Err(Fault::Overflow),
        Operator::Fit(value_type) if value_type.holds(as_int(&first)?) => Ok(first),
        Operator::Fit(value_type) => Err(Fault::Outside(value_type)),
        Operator::Equal => Ok(Value::Bool(first == second.ok_or(Fault::WrongKind)?)),
        Operator::Differ => Ok(Value::Bool(first != second.ok_or(Fault::WrongKind)?)),
        Operator::Order(order) => int_pair(&first, second.as_ref())
            .map(|(left, right)| Value::Bool(compare(order, left, right)))
            .or_else(|fault| beyond(operator, (&first, second.as_ref()), fault, frame)),
        Operator::Math(math) => {
            let answer = int_pair(&first, second.as_ref())
                .and_then(|(left, right)| arithmetic(math, left, right));
            frame.note(&answer);
            answer
                .map(Value::Int)
                .or_else(|fault| beyond(operator, (&first, second.as_ref()), fault, frame))
        }
        Operator::Set(set_operator) => on_set(set_operator, first, second),
        Operator::Map(map_operator) => on_map(map_operator, first, second, third),
        Operator::Sequence(sequence_operator) => {
            on_sequence(sequence_operator, first, second, third)
        }
        Operator::Power => {
            let answer =
                int_pair(&first, second.as_ref()).and_then(|(base, power)| raised(base, power));
            frame.note(&answer);
            answer
                .map(Value::Int)
                .or_else(|fault| beyond(operator, (&first, second.as_ref()), fault, frame))
        }
        Operator::Interval => int_pair(&first, second.as_ref())
            .and_then(|(low, high)| {
                narrow(low, high.saturating_add(1))?;
                Ok(Value::set((low..=high).map(Value::Int).collect()))
            })
            .or_else(|fault| beyond(operator, (&first, second.as_ref()), fault, frame)),
        Operator::Ascending => int_pair(&first, second.as_ref())
            .and_then(|(low, high)| {
                if low > high {
                    return Err(Fault::Undefined);
                }
                narrow(low, high)?;
                Ok(Value::sequence((low..high).map(Value::Int).collect()))
            })
            .or_else(|fault| beyond(operator, (&first, second.as_ref()), fault, frame)),
        Operator::InTlcOrder => {
            let tuple_items: Vec<Symbol> = match &second {
                Some(Value::Sequence(items)) => items
                    .iter()
                    .filter_map(|item| match item {
                        Value::Str(name) => Some(*name),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            Ok(Value::sequence(crate::tlc_order::listed(
                set_in(&first)?,
                &tuple_items,
            )))
        }
        Operator::Assert if as_bool(&first)? => Ok(first),
        Operator::Assert => Err(Fault::Asserted),
    }
}

fn narrow(low: i64, end: i64) -> Result<(), Fault> {
    if low < end && end.abs_diff(low) > MOST_RANGE_VALUES {
        return Err(Fault::TooWide);
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn beyond(
    operator: Operator,
    (first, second): (&Value, Option<&Value>),
    fault: Fault,
    frame: &mut Frame<'_>,
) -> Evaluated {
    if !frame.unbounded || !retried(fault) {
        return Err(fault);
    }
    match operator {
        Operator::Negate => Ok(Value::whole(-whole_of(first)?)),
        Operator::Order(order) => {
            let (left, right) = whole_pair(first, second)?;
            Ok(Value::Bool(ordered(order, left.cmp(&right))))
        }
        Operator::Math(math) => {
            let (left, right) = whole_pair(first, second)?;
            let answer = whole_arithmetic(math, left, right);
            frame.note_whole(&answer);
            answer
        }
        Operator::Power => {
            let (base, power) = whole_pair(first, second)?;
            let answer = whole_power(&base, &power);
            frame.note_whole(&answer);
            answer
        }
        Operator::Interval => {
            let (low, high) = whole_pair(first, second)?;
            let end = &high + 1;
            Ok(Value::set(whole_range(low, &end)?.collect()))
        }
        Operator::Ascending => {
            let (low, high) = whole_pair(first, second)?;
            if low > high {
                return Err(Fault::Undefined);
            }
            Ok(Value::sequence(whole_range(low, &high)?.collect()))
        }
        _ => Err(fault),
    }
}

pub(crate) fn retried(fault: Fault) -> bool {
    matches!(
        fault,
        Fault::Overflow | Fault::WrongKind | Fault::Division | Fault::Remainder
    )
}

fn ordered(order: Order, found: std::cmp::Ordering) -> bool {
    match order {
        Order::Less => found.is_lt(),
        Order::LessOrEqual => found.is_le(),
        Order::Greater => found.is_gt(),
        Order::GreaterOrEqual => found.is_ge(),
    }
}

fn bound_fault(operator: Operator) -> Fault {
    match operator {
        Operator::Fit(value_type) => Fault::Outside(value_type),
        _ => Fault::Overflow,
    }
}

fn whole_range(low: BigInt, end: &BigInt) -> Result<impl Iterator<Item = Value>, Fault> {
    let count = if low < *end {
        u64::try_from(end - &low).map_err(|_| Fault::TooWide)?
    } else {
        0
    };
    if count > MOST_RANGE_VALUES {
        return Err(Fault::TooWide);
    }
    Ok((0..count).map(move |step| Value::whole(&low + step)))
}

fn whole_of(value: &Value) -> Result<BigInt, Fault> {
    value.whole_number().ok_or_else(|| wrong_or_null(value))
}

fn whole_pair(first: &Value, second: Option<&Value>) -> Result<(BigInt, BigInt), Fault> {
    Ok((whole_of(first)?, whole_of(second.ok_or(Fault::WrongKind)?)?))
}

fn whole_arithmetic(math: Math, left: BigInt, right: BigInt) -> Evaluated {
    let answer = match math {
        Math::Add => left + right,
        Math::Subtract => left - right,
        Math::Multiply => left * right,
        Math::Remainder | Math::Divide | Math::TruncatedDivide | Math::TruncatedRemainder(_)
            if right == BigInt::ZERO =>
        {
            return Err(Fault::ByZero);
        }
        Math::Remainder => floored(left, &right).1,
        Math::Divide => floored(left, &right).0,
        Math::TruncatedDivide => left / right,
        Math::TruncatedRemainder(_) => left % right,
    };
    Ok(Value::whole(answer))
}

fn floored(left: BigInt, right: &BigInt) -> (BigInt, BigInt) {
    let quotient = &left / right;
    let remainder = left - right * &quotient;
    if remainder != BigInt::ZERO && (remainder < BigInt::ZERO) != (*right < BigInt::ZERO) {
        (quotient - 1, remainder + right)
    } else {
        (quotient, remainder)
    }
}

fn whole_power(base: &BigInt, power: &BigInt) -> Evaluated {
    if *power < BigInt::ZERO || (*base == BigInt::ZERO && *power == BigInt::ZERO) {
        return Err(Fault::Undefined);
    }
    let power = u32::try_from(power).map_err(|_| Fault::Overflow)?;
    Ok(Value::whole(base.pow(power)))
}

fn raised(base: i64, power: i64) -> Result<i64, Fault> {
    if power < 0 || (base == 0 && power == 0) {
        return Err(Fault::Undefined);
    }
    let power = u32::try_from(power).map_err(|_| Fault::Overflow)?;
    base.checked_pow(power).ok_or(Fault::Overflow)
}

pub(crate) fn wrong_or_null(value: &Value) -> Fault {
    if *value == Value::Null {
        Fault::NullRead
    } else {
        Fault::WrongKind
    }
}

pub(crate) fn as_bool(value: &Value) -> Result<bool, Fault> {
    let Value::Bool(flag) = value else {
        return Err(wrong_or_null(value));
    };
    Ok(*flag)
}

fn as_int(value: &Value) -> Result<i64, Fault> {
    let Value::Int(number) = value else {
        return Err(wrong_or_null(value));
    };
    Ok(*number)
}

fn set_in(value: &Value) -> Result<&BTreeSet<Value>, Fault> {
    let Value::Set(shared) = value else {
        return Err(wrong_or_null(value));
    };
    Ok(shared)
}

fn map_in(value: &Value) -> Result<&BTreeMap<Value, Value>, Fault> {
    let Value::Map(shared) = value else {
        return Err(wrong_or_null(value));
    };
    Ok(shared)
}

fn sequence_in(value: &Value) -> Result<&[Value], Fault> {
    let Value::Sequence(shared) = value else {
        return Err(wrong_or_null(value));
    };
    Ok(shared)
}

fn as_set(value: Value) -> Result<BTreeSet<Value>, Fault> {
    let Value::Set(shared) = value else {
        return Err(wrong_or_null(&value));
    };
    Ok(Arc::unwrap_or_clone(shared))
}

fn as_map(value: Value) -> Result<BTreeMap<Value, Value>, Fault> {
    let Value::Map(shared) = value else {
        return Err(wrong_or_null(&value));
    };
    Ok(Arc::unwrap_or_clone(shared))
}

fn as_sequence(value: Value) -> Result<Vec<Value>, Fault> {
    let Value::Sequence(shared) = value else {
        return Err(wrong_or_null(&value));
    };
    Ok(Arc::unwrap_or_clone(shared))
}

fn int_pair(first: &Value, second: Option<&Value>) -> Result<(i64, i64), Fault> {
    Ok((as_int(first)?, as_int(second.ok_or(Fault::WrongKind)?)?))
}

pub(crate) fn compare(order: Order, left: i64, right: i64) -> bool {
    match order {
        Order::Less => left < right,
        Order::LessOrEqual => left <= right,
        Order::Greater => left > right,
        Order::GreaterOrEqual => left >= right,
    }
}

pub(crate) fn is_safe(number: i64) -> bool {
    number.unsigned_abs() <= MOST_SAFE_INTEGER.unsigned_abs()
}

pub(crate) fn arithmetic(math: Math, left: i64, right: i64) -> Result<i64, Fault> {
    let answer = match math {
        Math::Add => left.checked_add(right),
        Math::Subtract => left.checked_sub(right),
        Math::Multiply => left.checked_mul(right),
        Math::Remainder => {
            if left < 0 || right < 1 {
                return Err(Fault::Remainder);
            }
            left.checked_rem(right)
        }
        Math::Divide => {
            if left < 0 || right < 1 {
                return Err(Fault::Division);
            }
            left.checked_div(right)
        }
        Math::TruncatedDivide | Math::TruncatedRemainder(_) if right == 0 => {
            return Err(Fault::ByZero);
        }
        Math::TruncatedDivide => left.checked_div(right),
        Math::TruncatedRemainder(value_type) => {
            if let Some(value_type) = value_type
                && right == -1
                && left
                    .checked_neg()
                    .is_some_and(|quotient| quotient > value_type.highest())
            {
                return Err(Fault::Outside(value_type));
            }
            left.checked_rem(right)
        }
    };
    answer.ok_or(Fault::Overflow)
}

fn size_of(count: usize) -> Evaluated {
    i64::try_from(count)
        .map(Value::Int)
        .or(Err(Fault::Overflow))
}

fn needed(argument: Option<Value>) -> Evaluated {
    argument.ok_or(Fault::WrongKind)
}

fn on_set(operator: SetOperator, first: Value, second: Option<Value>) -> Evaluated {
    let items = set_in(&first)?;
    match operator {
        SetOperator::Size => size_of(items.len()),
        SetOperator::Has => Ok(Value::Bool(items.contains(&needed(second)?))),
        SetOperator::Add => {
            let item = needed(second)?;
            let mut items = as_set(first)?;
            items.insert(item);
            Ok(Value::set(items))
        }
        SetOperator::Delete => {
            let item = needed(second)?;
            let mut items = as_set(first)?;
            items.remove(&item);
            Ok(Value::set(items))
        }
        SetOperator::Union => {
            let other = needed(second)?;
            Ok(Value::set(items.union(set_in(&other)?).cloned().collect()))
        }
        SetOperator::Intersect => {
            let other = needed(second)?;
            Ok(Value::set(
                items.intersection(set_in(&other)?).cloned().collect(),
            ))
        }
        SetOperator::Subtract => {
            let other = needed(second)?;
            Ok(Value::set(
                items.difference(set_in(&other)?).cloned().collect(),
            ))
        }
        SetOperator::IsSubset => {
            let other = needed(second)?;
            Ok(Value::Bool(items.is_subset(set_in(&other)?)))
        }
    }
}

fn on_map(
    operator: MapOperator,
    first: Value,
    second: Option<Value>,
    third: Option<Value>,
) -> Evaluated {
    let entries = map_in(&first)?;
    match operator {
        MapOperator::Size => size_of(entries.len()),
        MapOperator::Keys => Ok(Value::set(entries.keys().cloned().collect())),
        MapOperator::Has => Ok(Value::Bool(entries.contains_key(&needed(second)?))),
        MapOperator::Get => Ok(entries
            .get(&needed(second)?)
            .cloned()
            .unwrap_or(Value::Null)),
        MapOperator::Delete => {
            let key = needed(second)?;
            let mut entries = as_map(first)?;
            entries.remove(&key);
            Ok(Value::map(entries))
        }
        MapOperator::Set => {
            let key = needed(second)?;
            let value = needed(third)?;
            let mut entries = as_map(first)?;
            entries.insert(key, value);
            Ok(Value::map(entries))
        }
        MapOperator::Once => {
            let key = needed(second)?;
            let value = needed(third)?;
            if entries.get(&key).is_some_and(|kept| *kept != value) {
                return Err(Fault::KeyTwice);
            }
            let mut entries = as_map(first)?;
            entries.insert(key, value);
            Ok(Value::map(entries))
        }
        MapOperator::MustGet => entries.get(&needed(second)?).cloned().ok_or(Fault::Missing),
        MapOperator::Replace => {
            let key = needed(second)?;
            let value = needed(third)?;
            if !entries.contains_key(&key) {
                return Err(Fault::Missing);
            }
            let mut entries = as_map(first)?;
            entries.insert(key, value);
            Ok(Value::map(entries))
        }
    }
}

fn as_position(value: &Value) -> Result<i64, Fault> {
    match value {
        Value::Big(big) if big.number() < &BigInt::ZERO => Ok(i64::MIN),
        Value::Big(_) => Ok(i64::MAX),
        other => as_int(other),
    }
}

fn position_in(items: &[Value], position: &Value) -> Result<usize, Fault> {
    usize::try_from(as_position(position)?)
        .ok()
        .filter(|index| *index < items.len())
        .ok_or(Fault::Missing)
}

fn on_sequence(
    operator: SequenceOperator,
    first: Value,
    second: Option<Value>,
    third: Option<Value>,
) -> Evaluated {
    let items = sequence_in(&first)?;
    match operator {
        SequenceOperator::Size => size_of(items.len()),
        SequenceOperator::First => Ok(items.first().cloned().unwrap_or(Value::Null)),
        SequenceOperator::Last => Ok(items.last().cloned().unwrap_or(Value::Null)),
        SequenceOperator::Pop => {
            let mut items = as_sequence(first)?;
            items.pop();
            Ok(Value::sequence(items))
        }
        SequenceOperator::Get => {
            let position = as_position(&needed(second)?)?;
            let found = usize::try_from(position)
                .ok()
                .and_then(|index| items.get(index));
            Ok(found.cloned().unwrap_or(Value::Null))
        }
        SequenceOperator::Push => {
            let item = needed(second)?;
            let mut items = as_sequence(first)?;
            items.push(item);
            Ok(Value::sequence(items))
        }
        SequenceOperator::Includes => Ok(Value::Bool(items.contains(&needed(second)?))),
        SequenceOperator::Nth => {
            let index = position_in(items, &needed(second)?)?;
            items.get(index).cloned().ok_or(Fault::Missing)
        }
        SequenceOperator::Head => items.first().cloned().ok_or(Fault::Missing),
        SequenceOperator::Tail if items.is_empty() => Err(Fault::Missing),
        SequenceOperator::Shift | SequenceOperator::Tail => {
            Ok(Value::sequence(items.iter().skip(1).cloned().collect()))
        }
        SequenceOperator::Concat => {
            let other = needed(second)?;
            let mut items = as_sequence(first)?;
            items.extend(sequence_in(&other)?.iter().cloned());
            Ok(Value::sequence(items))
        }
        SequenceOperator::Slice => {
            let from = as_position(&needed(second)?)?;
            let to = as_position(&needed(third)?)?;
            let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to)) else {
                return Err(Fault::Missing);
            };
            items
                .get(from..to)
                .map(|part| Value::sequence(part.to_vec()))
                .ok_or(Fault::Missing)
        }
        SequenceOperator::ReplaceAt => {
            let index = position_in(items, &needed(second)?)?;
            let item = needed(third)?;
            let mut items = as_sequence(first)?;
            if let Some(place) = items.get_mut(index) {
                *place = item;
            }
            Ok(Value::sequence(items))
        }
    }
}
