use earnest_ir::{
    Action, Expression, Guess, MapOperator, Math, Operator, Order, Pick, SequenceOperator,
    SetOperator, Shelf, Sweep,
};
use earnest_value::{Domain, Symbol, Value};
use std::collections::HashMap;

const MAX_ONE_OF: usize = 256;
const MAX_SEQUENCE_LEN: usize = 1024;
const MAX_NORM_NODES: usize = 32;
const DIRECT_STEPS: usize = 16;
const WIDEN_STEPS: usize = 16;
const NARROW_STEPS: usize = 8;
const FOLD_STEPS: usize = 6;
const MAX_FOLD_UNROLL: usize = 128;
const MAX_FIELD_THRESHOLDS: usize = 32;
const GUESSED_VALUES: i64 = 1 << 16;
const NAMING_HEADROOM: i64 = 1 << 40;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bounds {
    Proven,
    Guessed,
}

#[derive(Clone, Debug, Default)]
struct Thresholds {
    int: Vec<i64>,
    sequence: Vec<usize>,
}

impl Thresholds {
    fn add_int(&mut self, value: i64) {
        for candidate in [value.checked_sub(1), Some(value), value.checked_add(1)]
            .into_iter()
            .flatten()
        {
            if !self.int.contains(&candidate) && self.int.len() < MAX_FIELD_THRESHOLDS {
                self.int.push(candidate);
            }
        }
    }

    fn add_sequence(&mut self, value: i64) {
        for candidate in [value.checked_sub(1), Some(value), value.checked_add(1)]
            .into_iter()
            .flatten()
        {
            if let Ok(len) = usize::try_from(candidate)
                && len <= MAX_SEQUENCE_LEN
                && !self.sequence.contains(&len)
                && self.sequence.len() < MAX_FIELD_THRESHOLDS
            {
                self.sequence.push(len);
            }
        }
    }

    fn finish(&mut self) {
        self.int.sort_unstable();
        self.int.dedup();
        self.sequence.sort_unstable();
        self.sequence.dedup();
    }

    fn len(&self) -> usize {
        self.int.len().max(self.sequence.len())
    }

    fn next_int_high(&self, value: i64) -> Option<i64> {
        self.int.iter().copied().find(|bound| *bound >= value)
    }

    fn next_int_low(&self, value: i64) -> Option<i64> {
        self.int.iter().rev().copied().find(|bound| *bound <= value)
    }

    fn next_sequence_max(&self, value: usize) -> Option<usize> {
        self.sequence.iter().copied().find(|bound| *bound >= value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Abs {
    Bottom,
    Bool,
    Int { low: Option<i64>, high: Option<i64> },
    OneOf(Vec<Value>),
    Record(Vec<(Symbol, Self)>),
    Set(Box<Self>),
    Map { key: Box<Self>, value: Box<Self> },
    Sequence { item: Box<Self>, max: Option<usize> },
    Top,
}

impl Abs {
    fn cardinality(&self) -> Option<usize> {
        match self {
            Self::Bottom => Some(0),
            Self::Bool => Some(2),
            Self::Int {
                low: Some(low),
                high: Some(high),
            } if low <= high => {
                let count = high.abs_diff(*low).checked_add(1)?;
                usize::try_from(count).ok()
            }
            Self::OneOf(values) => Some(values.len()),
            Self::Record(fields) => {
                let mut total: usize = 1;
                for (_, inner) in fields {
                    total = total.checked_mul(inner.cardinality()?)?;
                }
                Some(total)
            }
            _ => None,
        }
    }

    fn of_value(value: &Value) -> Self {
        match value {
            Value::Bool(_) => Self::Bool,
            Value::Int(number) => Self::Int {
                low: Some(*number),
                high: Some(*number),
            },
            Value::Str(_) | Value::Null => Self::OneOf(vec![value.clone()]),
            Value::Record(fields) => {
                let mut pairs: Vec<(Symbol, Self)> = fields
                    .iter()
                    .map(|(name, inner)| (*name, Self::of_value(inner)))
                    .collect();
                pairs.sort_by_key(|(name, _)| *name);
                Self::Record(pairs)
            }
            Value::Set(items) => {
                let element = items.iter().fold(Self::Bottom, |accumulator, item| {
                    accumulator.join(&Self::of_value(item))
                });
                Self::Set(Box::new(element))
            }
            Value::Map(entries) => {
                let (key, value) = entries.iter().fold(
                    (Self::Bottom, Self::Bottom),
                    |(accumulator_k, accumulator_v), (each_k, each_v)| {
                        (
                            accumulator_k.join(&Self::of_value(each_k)),
                            accumulator_v.join(&Self::of_value(each_v)),
                        )
                    },
                );
                Self::Map {
                    key: Box::new(key),
                    value: Box::new(value),
                }
            }
            Value::Sequence(items) => {
                let item = items.iter().fold(Self::Bottom, |accumulator, each| {
                    accumulator.join(&Self::of_value(each))
                });
                Self::Sequence {
                    item: Box::new(item),
                    max: Some(items.len()),
                }
            }
            _ => Self::Top,
        }
    }

    fn of_domain(domain: &Domain) -> Self {
        match domain {
            Domain::Bool => Self::Bool,
            Domain::Int { low, high } if low <= high => Self::Int {
                low: Some(*low),
                high: Some(*high),
            },
            Domain::Int { .. } => Self::Bottom,
            Domain::OneOf(values) => values.iter().fold(Self::Bottom, |accumulator, value| {
                accumulator.join(&Self::of_value(value))
            }),
            Domain::Record(fields) => {
                let mut pairs: Vec<(Symbol, Self)> = fields
                    .iter()
                    .map(|(name, inner)| (*name, Self::of_domain(inner)))
                    .collect();
                pairs.sort_by_key(|(name, _)| *name);
                Self::Record(pairs)
            }
            Domain::Set(item) => Self::Set(Box::new(Self::of_domain(item))),
            Domain::Map(key, value) => Self::Map {
                key: Box::new(Self::of_domain(key)),
                value: Box::new(Self::of_domain(value)),
            },
            Domain::Sequence { item, max } => Self::Sequence {
                item: Box::new(Self::of_domain(item)),
                max: Some(*max),
            },
            _ => Self::Top,
        }
    }

    fn join(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Bottom, right) => right.clone(),
            (left, Self::Bottom) => left.clone(),
            (Self::Bool, Self::Bool) => Self::Bool,
            (Self::Int { low: l1, high: h1 }, Self::Int { low: l2, high: h2 }) => Self::Int {
                low: min_low(*l1, *l2),
                high: max_high(*h1, *h2),
            },
            (Self::OneOf(left), Self::OneOf(right)) => {
                let mut merged = left.clone();
                merged.extend(right.iter().cloned());
                merged.sort();
                merged.dedup();
                if merged.len() <= MAX_ONE_OF {
                    Self::OneOf(merged)
                } else {
                    Self::Top
                }
            }
            (Self::Record(left), Self::Record(right))
                if left.len() == right.len()
                    && left.iter().zip(right).all(|((k1, _), (k2, _))| k1 == k2) =>
            {
                Self::Record(
                    left.iter()
                        .zip(right)
                        .map(|((name, v1), (_, v2))| (*name, v1.join(v2)))
                        .collect(),
                )
            }
            (Self::Set(left), Self::Set(right)) => Self::Set(Box::new(left.join(right))),
            (Self::Map { key: k1, value: v1 }, Self::Map { key: k2, value: v2 }) => Self::Map {
                key: Box::new(k1.join(k2)),
                value: Box::new(v1.join(v2)),
            },
            (Self::Sequence { item: i1, max: m1 }, Self::Sequence { item: i2, max: m2 }) => {
                Self::Sequence {
                    item: Box::new(i1.join(i2)),
                    max: max_len(*m1, *m2),
                }
            }
            _ => Self::Top,
        }
    }

    fn widen(&self, other: &Self, thresholds: &Thresholds) -> Self {
        match (self, other) {
            (Self::Bottom, right) => right.clone(),
            (left, Self::Bottom) => left.clone(),
            (Self::Bool, Self::Bool) => Self::Bool,
            (Self::Int { low: l1, high: h1 }, Self::Int { low: l2, high: h2 }) => {
                let low = match (*l1, *l2) {
                    (Some(old), Some(new)) if new < old => thresholds.next_int_low(new),
                    (None, _) | (_, None) => None,
                    (Some(old), Some(_)) => Some(old),
                };
                let high = match (*h1, *h2) {
                    (Some(old), Some(new)) if new > old => thresholds.next_int_high(new),
                    (None, _) | (_, None) => None,
                    (Some(old), Some(_)) => Some(old),
                };
                Self::Int { low, high }
            }
            (Self::OneOf(_), Self::OneOf(_)) => self.join(other),
            (Self::Record(left), Self::Record(right))
                if left.len() == right.len()
                    && left.iter().zip(right).all(|((k1, _), (k2, _))| k1 == k2) =>
            {
                Self::Record(
                    left.iter()
                        .zip(right)
                        .map(|((name, v1), (_, v2))| (*name, v1.widen(v2, thresholds)))
                        .collect(),
                )
            }
            (Self::Set(left), Self::Set(right)) => {
                Self::Set(Box::new(left.widen(right, thresholds)))
            }
            (Self::Map { key: k1, value: v1 }, Self::Map { key: k2, value: v2 }) => Self::Map {
                key: Box::new(k1.widen(k2, thresholds)),
                value: Box::new(v1.widen(v2, thresholds)),
            },
            (Self::Sequence { item: i1, max: m1 }, Self::Sequence { item: i2, max: m2 }) => {
                let max = match (*m1, *m2) {
                    (Some(old), Some(new)) if new > old => thresholds.next_sequence_max(new),
                    (None, _) | (_, None) => None,
                    (Some(old), Some(_)) => Some(old),
                };
                Self::Sequence {
                    item: Box::new(i1.widen(i2, thresholds)),
                    max,
                }
            }
            _ => Self::Top,
        }
    }

    fn subset_of(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bottom, _) | (_, Self::Top) | (Self::Bool, Self::Bool) => true,
            (Self::Int { low: l1, high: h1 }, Self::Int { low: l2, high: h2 }) => {
                let low_ok = match (*l1, *l2) {
                    (_, None) => true,
                    (None, Some(_)) => false,
                    (Some(left), Some(right)) => left >= right,
                };
                let high_ok = match (*h1, *h2) {
                    (_, None) => true,
                    (None, Some(_)) => false,
                    (Some(left), Some(right)) => left <= right,
                };
                low_ok && high_ok
            }
            (Self::OneOf(left), Self::OneOf(right)) => {
                left.iter().all(|value| right.binary_search(value).is_ok())
            }
            (Self::Record(left), Self::Record(right)) => {
                left.len() == right.len()
                    && left
                        .iter()
                        .zip(right)
                        .all(|((k1, v1), (k2, v2))| k1 == k2 && v1.subset_of(v2))
            }
            (Self::Set(left), Self::Set(right)) => left.subset_of(right),
            (Self::Map { key: k1, value: v1 }, Self::Map { key: k2, value: v2 }) => {
                k1.subset_of(k2) && v1.subset_of(v2)
            }
            (Self::Sequence { item: i1, max: m1 }, Self::Sequence { item: i2, max: m2 }) => {
                let max_ok = match (*m1, *m2) {
                    (_, None) => true,
                    (None, Some(_)) => false,
                    (Some(left), Some(right)) => left <= right,
                };
                max_ok && i1.subset_of(i2)
            }
            _ => false,
        }
    }

    fn to_domain(&self, bounds: Bounds) -> Option<Domain> {
        match self {
            Self::Bool => Some(Domain::Bool),
            Self::Int {
                low: Some(low),
                high: Some(high),
            } if low <= high => Some(Domain::Int {
                low: *low,
                high: *high,
            }),
            Self::Int { low, high } if bounds == Bounds::Guessed => guessed_range(*low, *high),
            Self::OneOf(values) => Some(Domain::OneOf(values.clone())),
            Self::Record(fields) => {
                let mut out = Vec::with_capacity(fields.len());
                for (name, inner) in fields {
                    out.push((*name, inner.to_inner_domain(bounds)?));
                }
                Some(Domain::Record(out))
            }
            Self::Set(item) => Some(Domain::Set(Box::new(item.to_inner_domain(Bounds::Proven)?))),
            Self::Map { key, value } => Some(Domain::Map(
                Box::new(key.to_inner_domain(Bounds::Proven)?),
                Box::new(value.to_inner_domain(bounds)?),
            )),
            Self::Sequence {
                item,
                max: Some(max),
            } if *max <= MAX_SEQUENCE_LEN => Some(Domain::Sequence {
                item: Box::new(item.to_inner_domain(bounds)?),
                max: *max,
            }),
            Self::Bottom | Self::Top | Self::Int { .. } | Self::Sequence { .. } => None,
        }
    }

    fn to_inner_domain(&self, bounds: Bounds) -> Option<Domain> {
        match self {
            Self::Bottom => Some(Domain::OneOf(Vec::new())),
            other => other.to_domain(bounds),
        }
    }

    fn capped(&self) -> Self {
        match self {
            Self::Int {
                low: Some(low),
                high: None,
            } => Self::Int {
                low: Some(*low),
                high: Some(low.saturating_add(NAMING_HEADROOM)),
            },
            Self::Int {
                low: None,
                high: Some(high),
            } => Self::Int {
                low: Some(high.saturating_sub(NAMING_HEADROOM)),
                high: Some(*high),
            },
            Self::Int {
                low: None,
                high: None,
            } => Self::Int {
                low: Some(-NAMING_HEADROOM),
                high: Some(NAMING_HEADROOM),
            },
            Self::Record(fields) => Self::Record(
                fields
                    .iter()
                    .map(|(name, inner)| (*name, inner.capped()))
                    .collect(),
            ),
            Self::Set(item) => Self::Set(Box::new(item.capped())),
            Self::Map { key, value } => Self::Map {
                key: Box::new(key.capped()),
                value: Box::new(value.capped()),
            },
            Self::Sequence { item, max } => Self::Sequence {
                item: Box::new(item.capped()),
                max: *max,
            },
            other => other.clone(),
        }
    }
}

fn guessed_range(low: Option<i64>, high: Option<i64>) -> Option<Domain> {
    let span = GUESSED_VALUES.checked_sub(1)?;
    let (low, high) = match (low, high) {
        (Some(low), None) => (low, low.checked_add(span)?),
        (None, Some(high)) => (high.checked_sub(span)?, high),
        (None, None) => {
            let below = GUESSED_VALUES.checked_div(2)?;
            (below.checked_neg()?, span.checked_sub(below)?)
        }
        (Some(_), Some(_)) => return None,
    };
    Some(Domain::Int { low, high })
}

fn min_low(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    Some(left?.min(right?))
}

fn max_high(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    Some(left?.max(right?))
}

fn max_len(left: Option<usize>, right: Option<usize>) -> Option<usize> {
    Some(left?.max(right?))
}

fn clamp_int(
    low: Option<i64>,
    high: Option<i64>,
    bound_low: Option<i64>,
    bound_high: Option<i64>,
) -> Abs {
    let low = match (low, bound_low) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (Some(left), None) | (None, Some(left)) => Some(left),
        (None, None) => None,
    };
    let high = match (high, bound_high) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(left), None) | (None, Some(left)) => Some(left),
        (None, None) => None,
    };
    if let (Some(left), Some(right)) = (low, high)
        && left > right
    {
        return Abs::Bottom;
    }
    Abs::Int { low, high }
}

#[derive(Default)]
struct Facts {
    int_bounds: Vec<(Expression, Option<i64>, Option<i64>)>,
    int_ne: Vec<(Expression, i64)>,
    sequence_max: Vec<(Expression, usize)>,
    sequence_ne: Vec<(Expression, usize)>,
    diff_ge: Vec<(Expression, Expression, i64)>,
    in_set: Vec<(Expression, Vec<Value>)>,
}

#[derive(Clone, Copy)]
struct Mark {
    int_bounds: usize,
    int_ne: usize,
    sequence_max: usize,
    sequence_ne: usize,
    diff_ge: usize,
    in_set: usize,
}

impl Facts {
    fn mark(&self) -> Mark {
        Mark {
            int_bounds: self.int_bounds.len(),
            int_ne: self.int_ne.len(),
            sequence_max: self.sequence_max.len(),
            sequence_ne: self.sequence_ne.len(),
            diff_ge: self.diff_ge.len(),
            in_set: self.in_set.len(),
        }
    }

    fn rewind(&mut self, mark: Mark) {
        self.int_bounds.truncate(mark.int_bounds);
        self.int_ne.truncate(mark.int_ne);
        self.sequence_max.truncate(mark.sequence_max);
        self.sequence_ne.truncate(mark.sequence_ne);
        self.diff_ge.truncate(mark.diff_ge);
        self.in_set.truncate(mark.in_set);
    }

    fn is_empty(&self) -> bool {
        self.int_bounds.is_empty()
            && self.int_ne.is_empty()
            && self.sequence_max.is_empty()
            && self.sequence_ne.is_empty()
            && self.diff_ge.is_empty()
            && self.in_set.is_empty()
    }

    fn add_int_bound(&mut self, expression: Expression, low: Option<i64>, high: Option<i64>) {
        if let Expression::Apply(Operator::Sequence(SequenceOperator::Size), arguments) =
            &expression
            && let [sequence_expression] = arguments.as_slice()
            && let Some(max) = high.and_then(|bound| usize::try_from(bound).ok())
        {
            self.sequence_max.push((sequence_expression.clone(), max));
        }
        self.int_bounds.push((expression, low, high));
    }

    fn add_int_ne(&mut self, expression: Expression, value: i64) {
        if let Expression::Apply(Operator::Sequence(SequenceOperator::Size), arguments) =
            &expression
            && let [sequence_expression] = arguments.as_slice()
            && let Ok(len) = usize::try_from(value)
        {
            self.sequence_ne.push((sequence_expression.clone(), len));
        }
        self.int_ne.push((expression, value));
    }

    fn int_bound(&self, target: &Expression) -> (Option<i64>, Option<i64>) {
        let mut low: Option<i64> = None;
        let mut high: Option<i64> = None;
        for (expression, bound_low, bound_high) in &self.int_bounds {
            if expression == target {
                if let Some(bound) = bound_low {
                    low = Some(low.map_or(*bound, |have| have.max(*bound)));
                }
                if let Some(bound) = bound_high {
                    high = Some(high.map_or(*bound, |have| have.min(*bound)));
                }
            }
        }
        (low, high)
    }

    fn tighten_int(&self, target: &Expression, mut low: Option<i64>, mut high: Option<i64>) -> Abs {
        let mut changed = true;
        while changed {
            changed = false;
            for (expression, excluded) in &self.int_ne {
                if expression != target {
                    continue;
                }
                if low == Some(*excluded) {
                    low = excluded.checked_add(1);
                    changed = true;
                }
                if high == Some(*excluded) {
                    high = excluded.checked_sub(1);
                    changed = true;
                }
            }
            if let (Some(left), Some(right)) = (low, high)
                && left > right
            {
                return Abs::Bottom;
            }
        }
        Abs::Int { low, high }
    }

    fn tighten_sequence(&self, target: &Expression, item: Box<Abs>, mut max: Option<usize>) -> Abs {
        let mut changed = true;
        while changed {
            changed = false;
            for (expression, excluded) in &self.sequence_ne {
                if expression != target {
                    continue;
                }
                if max == Some(*excluded) {
                    if *excluded == 0 {
                        return Abs::Bottom;
                    }
                    max = Some(excluded - 1);
                    changed = true;
                }
            }
        }
        Abs::Sequence { item, max }
    }

    fn sequence_limit(&self, target: &Expression) -> Option<usize> {
        self.sequence_max
            .iter()
            .filter(|(expression, _)| expression == target)
            .map(|(_, limit)| *limit)
            .min()
    }

    fn diff_lower(&self, left: &Expression, right: &Expression) -> Option<i64> {
        self.diff_ge
            .iter()
            .filter(|(fact_left, fact_right, _)| fact_left == left && fact_right == right)
            .map(|(_, _, min_diff)| *min_diff)
            .max()
    }

    fn set_values(&self, target: &Expression) -> Option<&[Value]> {
        self.in_set
            .iter()
            .rev()
            .find(|(expression, _)| expression == target)
            .map(|(_, values)| values.as_slice())
    }
}

fn normalize(
    expression: &Expression,
    binds: &[(usize, Option<&Expression>)],
    budget: &mut usize,
) -> Option<Expression> {
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    match expression {
        Expression::Const(value) => Some(Expression::Const(value.clone())),
        Expression::Field(position) => Some(Expression::Field(*position)),
        Expression::Local(slot) => match binds.iter().rev().find(|(bound, _)| bound == slot) {
            Some((_, Some(value))) => normalize(value, binds, budget),
            Some((_, None)) => None,
            None => Some(Expression::Local(*slot)),
        },
        Expression::Apply(operator, arguments) => {
            let mut out = Vec::with_capacity(arguments.len());
            for argument in arguments {
                out.push(normalize(argument, binds, budget)?);
            }
            Some(Expression::Apply(*operator, out))
        }
        Expression::Get(inner, name) => Some(Expression::Get(
            Box::new(normalize(inner, binds, budget)?),
            *name,
        )),
        Expression::Record(fields) => {
            let mut out = Vec::with_capacity(fields.len());
            for (name, inner) in fields {
                out.push((*name, normalize(inner, binds, budget)?));
            }
            Some(Expression::Record(out))
        }
        Expression::SetOf(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(normalize(item, binds, budget)?);
            }
            Some(Expression::SetOf(out))
        }
        Expression::SequenceOf(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(normalize(item, binds, budget)?);
            }
            Some(Expression::SequenceOf(out))
        }
        _ => None,
    }
}

fn norm(expression: &Expression, binds: &[(usize, Option<&Expression>)]) -> Option<Expression> {
    let mut budget = MAX_NORM_NODES;
    normalize(expression, binds, &mut budget)
}

fn const_int(expression: &Expression, binds: &[(usize, Option<&Expression>)]) -> Option<i64> {
    match expression {
        Expression::Const(Value::Int(number)) => Some(*number),
        Expression::Apply(Operator::Negate, arguments) => {
            let [inner] = arguments.as_slice() else {
                return None;
            };
            const_int(inner, binds)?.checked_neg()
        }
        Expression::Apply(Operator::Math(math), arguments) => {
            let [left, right] = arguments.as_slice() else {
                return None;
            };
            let left_value = const_int(left, binds)?;
            let right_value = const_int(right, binds)?;
            match math {
                Math::Add => left_value.checked_add(right_value),
                Math::Subtract => left_value.checked_sub(right_value),
                Math::Multiply => left_value.checked_mul(right_value),
                _ => None,
            }
        }
        Expression::Local(slot) => {
            let (_, Some(value)) = binds.iter().rev().find(|(bound, _)| bound == slot)? else {
                return None;
            };
            const_int(value, binds)
        }
        _ => None,
    }
}

fn flip_order(order: Order) -> Option<Order> {
    match order {
        Order::Less => Some(Order::GreaterOrEqual),
        Order::LessOrEqual => Some(Order::Greater),
        Order::Greater => Some(Order::LessOrEqual),
        Order::GreaterOrEqual => Some(Order::Less),
        _ => None,
    }
}

fn swap_order(order: Order) -> Option<Order> {
    match order {
        Order::Less => Some(Order::Greater),
        Order::LessOrEqual => Some(Order::GreaterOrEqual),
        Order::Greater => Some(Order::Less),
        Order::GreaterOrEqual => Some(Order::LessOrEqual),
        _ => None,
    }
}

fn record_order_const(facts: &mut Facts, expression: Expression, order: Order, constant: i64) {
    match order {
        Order::Less => {
            if let Some(high) = constant.checked_sub(1) {
                facts.add_int_bound(expression, None, Some(high));
            }
        }
        Order::LessOrEqual => facts.add_int_bound(expression, None, Some(constant)),
        Order::Greater => {
            if let Some(low) = constant.checked_add(1) {
                facts.add_int_bound(expression, Some(low), None);
            }
        }
        Order::GreaterOrEqual => facts.add_int_bound(expression, Some(constant), None),
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Polarity {
    Positive,
    Negative,
}

impl Polarity {
    fn flip(self) -> Self {
        match self {
            Self::Positive => Self::Negative,
            Self::Negative => Self::Positive,
        }
    }
}

fn extract_facts<'e>(
    expression: &'e Expression,
    polarity: Polarity,
    binds: &mut Vec<(usize, Option<&'e Expression>)>,
    facts: &mut Facts,
) {
    match expression {
        Expression::And(left, right) if polarity == Polarity::Positive => {
            extract_facts(left, Polarity::Positive, binds, facts);
            extract_facts(right, Polarity::Positive, binds, facts);
        }
        Expression::Or(left, right) if polarity == Polarity::Negative => {
            extract_facts(left, Polarity::Negative, binds, facts);
            extract_facts(right, Polarity::Negative, binds, facts);
        }
        Expression::Bind { slot, value, body } if polarity == Polarity::Positive => {
            binds.push((*slot, Some(value)));
            extract_facts(body, Polarity::Positive, binds, facts);
            binds.pop();
        }
        Expression::Apply(Operator::Not, arguments) => {
            if let [inner] = arguments.as_slice() {
                extract_facts(inner, polarity.flip(), binds, facts);
            }
        }
        Expression::Apply(Operator::Assert, arguments) if polarity == Polarity::Positive => {
            if let [inner] = arguments.as_slice() {
                extract_facts(inner, Polarity::Positive, binds, facts);
            }
        }
        Expression::Apply(Operator::Order(order), arguments) => {
            let [left, right] = arguments.as_slice() else {
                return;
            };
            let Some(order) = (if polarity == Polarity::Negative {
                flip_order(*order)
            } else {
                Some(*order)
            }) else {
                return;
            };
            if let Some(constant) = const_int(right, binds)
                && let Some(normalized_left) = norm(left, binds)
            {
                record_order_const(facts, normalized_left, order, constant);
            } else if let Some(constant) = const_int(left, binds)
                && let Some(normalized_right) = norm(right, binds)
                && let Some(swapped) = swap_order(order)
            {
                record_order_const(facts, normalized_right, swapped, constant);
            }
            if let (Some(normalized_left), Some(normalized_right)) =
                (norm(left, binds), norm(right, binds))
            {
                match order {
                    Order::GreaterOrEqual => {
                        facts.diff_ge.push((normalized_left, normalized_right, 0));
                    }
                    Order::Greater => facts.diff_ge.push((normalized_left, normalized_right, 1)),
                    Order::LessOrEqual => {
                        facts.diff_ge.push((normalized_right, normalized_left, 0));
                    }
                    Order::Less => facts.diff_ge.push((normalized_right, normalized_left, 1)),
                    _ => {}
                }
            }
        }
        Expression::Apply(Operator::Equal, arguments) if polarity == Polarity::Positive => {
            record_equal(arguments, binds, facts);
        }
        Expression::Apply(Operator::Differ, arguments) if polarity == Polarity::Negative => {
            record_equal(arguments, binds, facts);
        }
        Expression::Apply(Operator::Differ, arguments) if polarity == Polarity::Positive => {
            record_differ(arguments, binds, facts);
        }
        Expression::Apply(Operator::Equal, arguments) if polarity == Polarity::Negative => {
            record_differ(arguments, binds, facts);
        }
        Expression::Apply(Operator::Set(SetOperator::Has), arguments)
            if polarity == Polarity::Positive =>
        {
            record_set_has(arguments, binds, facts);
        }
        _ => {}
    }
}

fn record_differ(
    arguments: &[Expression],
    binds: &[(usize, Option<&Expression>)],
    facts: &mut Facts,
) {
    let [left, right] = arguments else {
        return;
    };
    if let Some(constant) = const_int(right, binds)
        && let Some(normalized_left) = norm(left, binds)
    {
        facts.add_int_ne(normalized_left, constant);
    } else if let Some(constant) = const_int(left, binds)
        && let Some(normalized_right) = norm(right, binds)
    {
        facts.add_int_ne(normalized_right, constant);
    }
}

fn record_set_has(
    arguments: &[Expression],
    binds: &[(usize, Option<&Expression>)],
    facts: &mut Facts,
) {
    let [set_expression, element_expression] = arguments else {
        return;
    };
    let Some(element) = norm(element_expression, binds) else {
        return;
    };
    match set_expression {
        Expression::Apply(Operator::Interval, bounds) => {
            if let [low_expression, high_expression] = bounds.as_slice() {
                let low = const_int(low_expression, binds);
                let high = const_int(high_expression, binds);
                if low.is_some() || high.is_some() {
                    facts.add_int_bound(element, low, high);
                }
            }
        }
        Expression::Const(Value::Set(items)) if !items.is_empty() && items.len() <= MAX_ONE_OF => {
            let all_ints: Option<Vec<i64>> = items
                .iter()
                .map(|item| match item {
                    Value::Int(number) => Some(*number),
                    _ => None,
                })
                .collect();
            if let Some(numbers) = all_ints {
                if let (Some(&low), Some(&high)) = (numbers.iter().min(), numbers.iter().max()) {
                    facts.add_int_bound(element, Some(low), Some(high));
                }
            } else {
                facts
                    .in_set
                    .push((element, items.iter().cloned().collect()));
            }
        }
        _ => {}
    }
}

fn record_equal(
    arguments: &[Expression],
    binds: &[(usize, Option<&Expression>)],
    facts: &mut Facts,
) {
    let [left, right] = arguments else {
        return;
    };
    if let Some(constant) = const_int(right, binds)
        && let Some(normalized_left) = norm(left, binds)
    {
        facts.add_int_bound(normalized_left, Some(constant), Some(constant));
    } else if let Some(constant) = const_int(left, binds)
        && let Some(normalized_right) = norm(right, binds)
    {
        facts.add_int_bound(normalized_right, Some(constant), Some(constant));
    } else if let Expression::Const(value) = right
        && let Some(normalized_left) = norm(left, binds)
    {
        facts.in_set.push((normalized_left, vec![value.clone()]));
    } else if let Expression::Const(value) = left
        && let Some(normalized_right) = norm(right, binds)
    {
        facts.in_set.push((normalized_right, vec![value.clone()]));
    }
    if let (Some(normalized_left), Some(normalized_right)) = (norm(left, binds), norm(right, binds))
    {
        facts
            .diff_ge
            .push((normalized_left.clone(), normalized_right.clone(), 0));
        facts.diff_ge.push((normalized_right, normalized_left, 0));
    }
}

struct Environment<'e> {
    fields: &'e [Abs],
    locals: Vec<(usize, Abs)>,
    binds: Vec<(usize, Option<&'e Expression>)>,
    facts: Facts,
}

impl<'e> Environment<'e> {
    fn refine(&self, expression: &Expression, value: Abs) -> Abs {
        if self.facts.is_empty() || matches!(value, Abs::Bottom) {
            return value;
        }
        let Some(key) = norm(expression, &self.binds) else {
            return value;
        };
        match value {
            Abs::Int { low, high } => {
                let (bound_low, bound_high) = self.facts.int_bound(&key);
                let clamped = if bound_low.is_some() || bound_high.is_some() {
                    clamp_int(low, high, bound_low, bound_high)
                } else {
                    Abs::Int { low, high }
                };
                match clamped {
                    Abs::Int { low, high } => self.facts.tighten_int(&key, low, high),
                    other => other,
                }
            }
            Abs::Sequence { item, max } => {
                let max = match (max, self.facts.sequence_limit(&key)) {
                    (Some(have), Some(limit)) => Some(have.min(limit)),
                    (None, Some(limit)) => Some(limit),
                    (have, None) => have,
                };
                self.facts.tighten_sequence(&key, item, max)
            }
            Abs::Top => {
                let (bound_low, bound_high) = self.facts.int_bound(&key);
                if bound_low.is_some() || bound_high.is_some() {
                    return match clamp_int(None, None, bound_low, bound_high) {
                        Abs::Int { low, high } => self.facts.tighten_int(&key, low, high),
                        other => other,
                    };
                }
                if let Some(values) = self.facts.set_values(&key) {
                    return values.iter().fold(Abs::Bottom, |accumulator, each| {
                        accumulator.join(&Abs::of_value(each))
                    });
                }
                Abs::Top
            }
            other => other,
        }
    }

    fn eval(&mut self, expression: &'e Expression) -> Abs {
        let raw = match expression {
            Expression::Const(value) => Abs::of_value(value),
            Expression::Field(position) => self.fields.get(*position).cloned().unwrap_or(Abs::Top),
            Expression::Local(slot) => self
                .locals
                .iter()
                .rev()
                .find(|(bound, _)| bound == slot)
                .map_or(Abs::Top, |(_, value)| value.clone()),
            Expression::And(_, _) | Expression::Or(_, _) => Abs::Bool,
            Expression::Choose(test, yes, no) => {
                let mark = self.facts.mark();
                extract_facts(test, Polarity::Positive, &mut self.binds, &mut self.facts);
                let first = self.eval(yes);
                self.facts.rewind(mark);
                if **no == Expression::SetOf(Vec::new())
                    && !matches!(first, Abs::Set(_) | Abs::Bottom)
                {
                    first
                } else {
                    let mark = self.facts.mark();
                    extract_facts(test, Polarity::Negative, &mut self.binds, &mut self.facts);
                    let second = self.eval(no);
                    self.facts.rewind(mark);
                    first.join(&second)
                }
            }
            Expression::Bind { slot, value, body } => {
                let bound = self.eval(value);
                self.locals.push((*slot, bound));
                self.binds.push((*slot, Some(value)));
                let result = self.eval(body);
                self.binds.pop();
                self.locals.pop();
                result
            }
            Expression::Record(fields) => self.eval_record(fields),
            Expression::Get(inner, name) => self.eval_get(inner, *name),
            Expression::With(base, changes) => self.eval_with(base, changes),
            Expression::SetOf(items) => self
                .eval_items(items)
                .map_or(Abs::Bottom, |element| Abs::Set(Box::new(element))),
            Expression::SequenceOf(items) => {
                self.eval_items(items)
                    .map_or(Abs::Bottom, |element| Abs::Sequence {
                        item: Box::new(element),
                        max: Some(items.len()),
                    })
            }
            Expression::MapOf(entries) => self.eval_map_of(entries),
            Expression::Sweep {
                sweep,
                shelf,
                source,
                ..
            } => match sweep {
                Sweep::Every | Sweep::Some => Abs::Bool,
                Sweep::Filter => match (shelf, self.eval(source)) {
                    (_, Abs::Bottom) => Abs::Bottom,
                    (Shelf::Set, set @ Abs::Set(_)) => set,
                    (Shelf::Sequence, sequence @ Abs::Sequence { .. }) => sequence,
                    _ => Abs::Top,
                },
                _ => Abs::Top,
            },
            Expression::Fold {
                shelf,
                source,
                start,
                total,
                item,
                body,
            } => self.eval_fold(*shelf, source, start, (*total, *item), body),
            Expression::Apply(operator, arguments) => self.eval_apply(*operator, arguments),
            _ => Abs::Top,
        };
        self.refine(expression, raw)
    }

    fn eval_record(&mut self, fields: &'e [(Symbol, Expression)]) -> Abs {
        let mut pairs = Vec::with_capacity(fields.len());
        for (name, inner) in fields {
            let value = self.eval(inner);
            if matches!(value, Abs::Bottom) {
                return Abs::Bottom;
            }
            pairs.push((*name, value));
        }
        pairs.sort_by_key(|(name, _)| *name);
        Abs::Record(pairs)
    }

    fn held(&self, expression: &Expression) -> Option<&Abs> {
        match expression {
            Expression::Field(position) => self.fields.get(*position),
            Expression::Local(slot) => self
                .locals
                .iter()
                .rev()
                .find(|(bound, _)| bound == slot)
                .map(|(_, value)| value),
            Expression::Get(inner, name) => match self.held(inner)? {
                Abs::Record(fields) => fields
                    .iter()
                    .find(|(field, _)| field == name)
                    .map(|(_, value)| value),
                _ => None,
            },
            _ => None,
        }
    }

    fn eval_get(&mut self, inner: &'e Expression, name: Symbol) -> Abs {
        if let Some(Abs::Record(fields)) = self.held(inner) {
            return fields
                .iter()
                .find(|(field, _)| *field == name)
                .map_or(Abs::Bottom, |(_, value)| value.clone());
        }
        match self.eval(inner) {
            Abs::Bottom => Abs::Bottom,
            Abs::Record(fields) => fields
                .into_iter()
                .find(|(field, _)| *field == name)
                .map_or(Abs::Bottom, |(_, value)| value),
            Abs::OneOf(values) => values.into_iter().fold(Abs::Bottom, |accumulator, value| {
                if let Value::Record(fields) = value
                    && let Some((_, found)) = fields.iter().find(|(field, _)| *field == name)
                {
                    accumulator.join(&Abs::of_value(found))
                } else {
                    accumulator
                }
            }),
            _ => Abs::Top,
        }
    }

    fn eval_with(&mut self, base: &'e Expression, changes: &'e [(Symbol, Expression)]) -> Abs {
        let base_value = self.eval(base);
        let mut updates = Vec::with_capacity(changes.len());
        for (name, inner) in changes {
            let value = self.eval(inner);
            if matches!(value, Abs::Bottom) {
                return Abs::Bottom;
            }
            updates.push((*name, value));
        }
        match base_value {
            Abs::Bottom => Abs::Bottom,
            Abs::Record(mut fields) => {
                for (name, value) in updates {
                    if let Some((_, existing)) = fields.iter_mut().find(|(field, _)| *field == name)
                    {
                        *existing = value;
                    } else {
                        fields.push((name, value));
                    }
                }
                fields.sort_by_key(|(name, _)| *name);
                Abs::Record(fields)
            }
            _ => Abs::Top,
        }
    }

    fn eval_items(&mut self, items: &'e [Expression]) -> Option<Abs> {
        let mut element = Abs::Bottom;
        for item in items {
            let value = self.eval(item);
            if matches!(value, Abs::Bottom) {
                return None;
            }
            element = element.join(&value);
        }
        Some(element)
    }

    fn eval_map_of(&mut self, entries: &'e [(Expression, Expression)]) -> Abs {
        let mut key = Abs::Bottom;
        let mut joined = Abs::Bottom;
        for (each_k, each_v) in entries {
            let k = self.eval(each_k);
            let value = self.eval(each_v);
            if matches!(k, Abs::Bottom) || matches!(value, Abs::Bottom) {
                return Abs::Bottom;
            }
            key = key.join(&k);
            joined = joined.join(&value);
        }
        Abs::Map {
            key: Box::new(key),
            value: Box::new(joined),
        }
    }

    fn eval_fold_step(
        &mut self,
        (total_slot, item_slot): (usize, usize),
        accumulator: &Abs,
        element: &Abs,
        body: &'e Expression,
    ) -> Abs {
        self.locals.push((total_slot, accumulator.clone()));
        self.locals.push((item_slot, element.clone()));
        self.binds.push((total_slot, None));
        self.binds.push((item_slot, None));
        let next = self.eval(body);
        self.binds.pop();
        self.binds.pop();
        self.locals.pop();
        self.locals.pop();
        next
    }

    fn eval_fold(
        &mut self,
        kind: Shelf,
        source: &'e Expression,
        start: &'e Expression,
        slots: (usize, usize),
        body: &'e Expression,
    ) -> Abs {
        let source_value = self.eval(source);
        let init = self.eval(start);
        if matches!(source_value, Abs::Bottom) || matches!(init, Abs::Bottom) {
            return Abs::Bottom;
        }
        let (element, max_steps) = match (kind, source_value) {
            (Shelf::Set, Abs::Set(element)) => {
                let bound = element.cardinality();
                (*element, bound)
            }
            (Shelf::Sequence, Abs::Sequence { item, max }) => (*item, max),
            _ => return Abs::Top,
        };
        if matches!(element, Abs::Bottom) || max_steps == Some(0) {
            return init;
        }
        if let Some(limit) = max_steps
            && limit <= MAX_FOLD_UNROLL
        {
            let mut accumulator = init;
            for _ in 0..limit {
                let next = self.eval_fold_step(slots, &accumulator, &element, body);
                let joined = accumulator.join(&next);
                if joined == accumulator {
                    break;
                }
                accumulator = joined;
            }
            return accumulator;
        }
        let empty = Thresholds::default();
        let mut accumulator = init;
        for step in 0..FOLD_STEPS {
            let next = self.eval_fold_step(slots, &accumulator, &element, body);
            let joined = accumulator.join(&next);
            if joined == accumulator {
                return accumulator;
            }
            accumulator = if step + 2 < FOLD_STEPS {
                joined
            } else {
                accumulator.widen(&joined, &empty)
            };
        }
        let check = self.eval_fold_step(slots, &accumulator, &element, body);
        if check.subset_of(&accumulator) {
            accumulator
        } else {
            Abs::Top
        }
    }

    fn eval_apply(&mut self, operator: Operator, arguments: &'e [Expression]) -> Abs {
        match operator {
            Operator::Not
            | Operator::Equal
            | Operator::Differ
            | Operator::Order(_)
            | Operator::Assert => Abs::Bool,
            Operator::SomeOf | Operator::Unwrap | Operator::Safe | Operator::Fit(_) => {
                arguments.first().map_or(Abs::Top, |inner| self.eval(inner))
            }
            Operator::Negate => match arguments.first().map(|inner| self.eval(inner)) {
                Some(Abs::Bottom) => Abs::Bottom,
                Some(Abs::Int { low, high }) => Abs::Int {
                    low: high.and_then(i64::checked_neg),
                    high: low.and_then(i64::checked_neg),
                },
                _ => Abs::Top,
            },
            Operator::Math(math) => self.eval_math(math, arguments),
            Operator::Power => Abs::Int {
                low: None,
                high: None,
            },
            Operator::Interval => {
                let [left, right] = arguments else {
                    return Abs::Top;
                };
                match (self.eval(left), self.eval(right)) {
                    (Abs::Bottom, _) | (_, Abs::Bottom) => Abs::Bottom,
                    (Abs::Int { low, .. }, Abs::Int { high, .. }) => {
                        Abs::Set(Box::new(Abs::Int { low, high }))
                    }
                    _ => Abs::Set(Box::new(Abs::Top)),
                }
            }
            Operator::Ascending => {
                let [left, right] = arguments else {
                    return Abs::Top;
                };
                match (self.eval(left), self.eval(right)) {
                    (Abs::Bottom, _) | (_, Abs::Bottom) => Abs::Bottom,
                    (Abs::Int { low: Some(l1), .. }, Abs::Int { high: Some(h2), .. }) => {
                        let max = h2
                            .checked_sub(l1)
                            .map(|diff| diff.max(0))
                            .and_then(|diff| usize::try_from(diff).ok());
                        Abs::Sequence {
                            item: Box::new(Abs::Int {
                                low: Some(l1),
                                high: h2.checked_sub(1),
                            }),
                            max,
                        }
                    }
                    _ => Abs::Top,
                }
            }
            Operator::InTlcOrder => match arguments.first().map(|inner| self.eval(inner)) {
                Some(Abs::Bottom) => Abs::Bottom,
                Some(Abs::Set(element)) => {
                    let max = element.cardinality();
                    Abs::Sequence { item: element, max }
                }
                _ => Abs::Top,
            },
            Operator::Set(set_operator) => self.eval_set(set_operator, arguments),
            Operator::Map(map_operator) => self.eval_map(map_operator, arguments),
            Operator::Sequence(sequence_operator) => {
                self.eval_sequence(sequence_operator, arguments)
            }
            _ => Abs::Top,
        }
    }

    fn eval_math(&mut self, math: Math, arguments: &'e [Expression]) -> Abs {
        let [left_expression, right_expression] = arguments else {
            return Abs::Top;
        };
        let left = self.eval(left_expression);
        let right = self.eval(right_expression);
        if matches!(left, Abs::Bottom) || matches!(right, Abs::Bottom) {
            return Abs::Bottom;
        }
        let (Abs::Int { low: l1, high: h1 }, Abs::Int { low: l2, high: h2 }) = (left, right) else {
            return Abs::Top;
        };
        match math {
            Math::Add => Abs::Int {
                low: l1
                    .zip(l2)
                    .and_then(|(left_bound, right_bound)| left_bound.checked_add(right_bound)),
                high: h1
                    .zip(h2)
                    .and_then(|(left_bound, right_bound)| left_bound.checked_add(right_bound)),
            },
            Math::Subtract => {
                let low = l1
                    .zip(h2)
                    .and_then(|(left_bound, right_bound)| left_bound.checked_sub(right_bound));
                let high = h1
                    .zip(l2)
                    .and_then(|(left_bound, right_bound)| left_bound.checked_sub(right_bound));
                let guard_low = if self.facts.diff_ge.is_empty() {
                    None
                } else {
                    norm(left_expression, &self.binds)
                        .zip(norm(right_expression, &self.binds))
                        .and_then(|(left_normal, right_normal)| {
                            self.facts.diff_lower(&left_normal, &right_normal)
                        })
                };
                clamp_int(low, high, guard_low, None)
            }
            Math::Multiply => {
                if let (Some(left_low), Some(left_high), Some(right_low), Some(right_high)) =
                    (l1, h1, l2, h2)
                {
                    let products = [
                        left_low.checked_mul(right_low),
                        left_low.checked_mul(right_high),
                        left_high.checked_mul(right_low),
                        left_high.checked_mul(right_high),
                    ];
                    if products.iter().all(Option::is_some) {
                        let low = products.into_iter().flatten().min();
                        let high = products.into_iter().flatten().max();
                        return Abs::Int { low, high };
                    }
                }
                Abs::Int {
                    low: None,
                    high: None,
                }
            }
            Math::Remainder => {
                if let (Some(lb), Some(hb)) = (l2, h2)
                    && lb >= 1
                {
                    Abs::Int {
                        low: Some(0),
                        high: hb.checked_sub(1),
                    }
                } else {
                    Abs::Int {
                        low: None,
                        high: None,
                    }
                }
            }
            Math::Divide => {
                if let (Some(la), Some(lb)) = (l1, l2)
                    && la >= 0
                    && lb >= 1
                {
                    let low = h2.map(|hb| la / hb);
                    let high = h1.map(|ha| ha / lb);
                    Abs::Int { low, high }
                } else {
                    Abs::Int {
                        low: None,
                        high: None,
                    }
                }
            }
            _ => Abs::Int {
                low: None,
                high: None,
            },
        }
    }

    fn eval_set(&mut self, operator: SetOperator, arguments: &'e [Expression]) -> Abs {
        match (operator, arguments) {
            (SetOperator::Has | SetOperator::IsSubset, _) => Abs::Bool,
            (SetOperator::Size, [set_expression]) => match self.eval(set_expression) {
                Abs::Bottom => Abs::Bottom,
                Abs::Set(element) => Abs::Int {
                    low: Some(0),
                    high: element
                        .cardinality()
                        .and_then(|limit| i64::try_from(limit).ok()),
                },
                _ => Abs::Int {
                    low: Some(0),
                    high: None,
                },
            },
            (SetOperator::Size, _) => Abs::Int {
                low: Some(0),
                high: None,
            },
            (SetOperator::Add, [set_expression, item_expression]) => {
                let set = self.eval(set_expression);
                let item = self.eval(item_expression);
                if matches!(set, Abs::Bottom) || matches!(item, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match set {
                    Abs::Set(element) => Abs::Set(Box::new(element.join(&item))),
                    _ => Abs::Top,
                }
            }
            (SetOperator::Delete | SetOperator::Subtract, [set_expression, ..]) => {
                self.eval(set_expression)
            }
            (SetOperator::Union, [left, right]) => {
                let first = self.eval(left);
                let second = self.eval(right);
                if matches!(first, Abs::Bottom) || matches!(second, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match (first, second) {
                    (Abs::Set(left_elements), Abs::Set(right_elements)) => {
                        Abs::Set(Box::new(left_elements.join(&right_elements)))
                    }
                    _ => Abs::Top,
                }
            }
            (SetOperator::Intersect, [left, right]) => {
                let first = self.eval(left);
                let second = self.eval(right);
                if matches!(first, Abs::Bottom) || matches!(second, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match (first, second) {
                    (Abs::Set(left_elements), Abs::Set(_)) => Abs::Set(left_elements),
                    _ => Abs::Top,
                }
            }
            _ => Abs::Top,
        }
    }

    fn eval_map(&mut self, operator: MapOperator, arguments: &'e [Expression]) -> Abs {
        match (operator, arguments) {
            (MapOperator::Has, _) => Abs::Bool,
            (MapOperator::Size, [map_expression]) => match self.eval(map_expression) {
                Abs::Bottom => Abs::Bottom,
                Abs::Map { key, .. } => Abs::Int {
                    low: Some(0),
                    high: key
                        .cardinality()
                        .and_then(|limit| i64::try_from(limit).ok()),
                },
                _ => Abs::Int {
                    low: Some(0),
                    high: None,
                },
            },
            (MapOperator::Size, _) => Abs::Int {
                low: Some(0),
                high: None,
            },
            (MapOperator::Keys, [map_expression]) => match self.eval(map_expression) {
                Abs::Bottom => Abs::Bottom,
                Abs::Map { key, .. } => Abs::Set(key),
                _ => Abs::Top,
            },
            (MapOperator::MustGet, [map_expression, key_expression]) => {
                let map = self.eval(map_expression);
                let key = self.eval(key_expression);
                if matches!(map, Abs::Bottom) || matches!(key, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match map {
                    Abs::Map { value, .. } => *value,
                    _ => Abs::Top,
                }
            }
            (
                MapOperator::Set | MapOperator::Replace | MapOperator::Once,
                [map_expression, key_expression, value_expression],
            ) => {
                let map = self.eval(map_expression);
                let key = self.eval(key_expression);
                let value = self.eval(value_expression);
                if matches!(map, Abs::Bottom)
                    || matches!(key, Abs::Bottom)
                    || matches!(value, Abs::Bottom)
                {
                    return Abs::Bottom;
                }
                match map {
                    Abs::Map {
                        key: keys,
                        value: values,
                    } => Abs::Map {
                        key: Box::new(keys.join(&key)),
                        value: Box::new(values.join(&value)),
                    },
                    _ => Abs::Top,
                }
            }
            (MapOperator::Delete, [map_expression, key_expression]) => {
                let map = self.eval(map_expression);
                let key = self.eval(key_expression);
                if matches!(map, Abs::Bottom) || matches!(key, Abs::Bottom) {
                    return Abs::Bottom;
                }
                map
            }
            _ => Abs::Top,
        }
    }

    fn eval_sequence(&mut self, operator: SequenceOperator, arguments: &'e [Expression]) -> Abs {
        match (operator, arguments) {
            (SequenceOperator::Includes, _) => Abs::Bool,
            (SequenceOperator::Size, [sequence_expression]) => match self.eval(sequence_expression)
            {
                Abs::Bottom => Abs::Bottom,
                Abs::Sequence { max, .. } => Abs::Int {
                    low: Some(0),
                    high: max.and_then(|limit| i64::try_from(limit).ok()),
                },
                _ => Abs::Int {
                    low: Some(0),
                    high: None,
                },
            },
            (SequenceOperator::Head, [sequence_expression]) => match self.eval(sequence_expression)
            {
                Abs::Bottom => Abs::Bottom,
                Abs::Sequence { item, .. } => *item,
                _ => Abs::Top,
            },
            (SequenceOperator::Nth, [sequence_expression, index_expression]) => {
                let sequence = self.eval(sequence_expression);
                let index = self.eval(index_expression);
                if matches!(sequence, Abs::Bottom) || matches!(index, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match sequence {
                    Abs::Sequence { item, .. } => *item,
                    _ => Abs::Top,
                }
            }
            (SequenceOperator::Push, [sequence_expression, item_expression]) => {
                let sequence = self.eval(sequence_expression);
                let item = self.eval(item_expression);
                if matches!(sequence, Abs::Bottom) || matches!(item, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match sequence {
                    Abs::Sequence { item: items, max } => Abs::Sequence {
                        item: Box::new(items.join(&item)),
                        max: max.and_then(|limit| limit.checked_add(1)),
                    },
                    _ => Abs::Top,
                }
            }
            (
                SequenceOperator::Tail | SequenceOperator::Shift | SequenceOperator::Pop,
                [sequence_expression],
            ) => match self.eval(sequence_expression) {
                Abs::Bottom => Abs::Bottom,
                Abs::Sequence { item, max } => Abs::Sequence {
                    item,
                    max: max.map(|limit| limit.saturating_sub(1)),
                },
                _ => Abs::Top,
            },
            (SequenceOperator::Slice, [sequence_expression, ..]) => self.eval(sequence_expression),
            (
                SequenceOperator::ReplaceAt,
                [sequence_expression, index_expression, value_expression],
            ) => {
                let sequence = self.eval(sequence_expression);
                let index = self.eval(index_expression);
                let value = self.eval(value_expression);
                if matches!(sequence, Abs::Bottom)
                    || matches!(index, Abs::Bottom)
                    || matches!(value, Abs::Bottom)
                {
                    return Abs::Bottom;
                }
                match sequence {
                    Abs::Sequence { item, max } => Abs::Sequence {
                        item: Box::new(item.join(&value)),
                        max,
                    },
                    _ => Abs::Top,
                }
            }
            (SequenceOperator::Concat, [left, right]) => {
                let first = self.eval(left);
                let second = self.eval(right);
                if matches!(first, Abs::Bottom) || matches!(second, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match (first, second) {
                    (Abs::Sequence { item: i1, max: m1 }, Abs::Sequence { item: i2, max: m2 }) => {
                        Abs::Sequence {
                            item: Box::new(i1.join(&i2)),
                            max: m1
                                .zip(m2)
                                .and_then(|(left_max, right_max)| left_max.checked_add(right_max)),
                        }
                    }
                    _ => Abs::Top,
                }
            }
            _ => Abs::Top,
        }
    }
}

fn step_all(
    current: &[Abs],
    seed: &[Abs],
    actions: &[Action],
    picks: &HashMap<(usize, usize), &Expression>,
) -> Vec<Abs> {
    let mut produced = seed.to_vec();
    for (action_idx, action) in actions.iter().enumerate() {
        step_one(current, (action_idx, action), picks, &mut produced);
    }
    produced
}

fn step_one(
    current: &[Abs],
    (action_idx, action): (usize, &Action),
    picks: &HashMap<(usize, usize), &Expression>,
    produced: &mut [Abs],
) {
    let mut environment = Environment {
        fields: current,
        locals: Vec::with_capacity(action.inputs.len()),
        binds: Vec::new(),
        facts: Facts::default(),
    };
    for (input_idx, input) in action.inputs.iter().enumerate() {
        let value = if let Some(from) = picks.get(&(action_idx, input_idx)) {
            match environment.eval(from) {
                Abs::Bottom => Abs::Bottom,
                Abs::Set(element) => *element,
                _ => Abs::Top,
            }
        } else if !input.values.is_empty() {
            input.values.iter().fold(Abs::Bottom, |accumulator, each| {
                accumulator.join(&Abs::of_value(each))
            })
        } else {
            Abs::of_domain(&input.domain)
        };
        environment.locals.push((input.slot, value));
    }
    extract_facts(
        action.guard.expression(),
        Polarity::Positive,
        &mut environment.binds,
        &mut environment.facts,
    );
    for (field_idx, update) in action.updates.iter().enumerate() {
        let Some(code) = update else {
            continue;
        };
        let value = environment.eval(code.expression());
        if let Some(slot) = produced.get_mut(field_idx) {
            *slot = slot.join(&value);
        }
    }
}

fn unbounded_in(
    current: &[Abs],
    position: usize,
    actions: &[Action],
    picks: &HashMap<(usize, usize), &Expression>,
) -> Option<usize> {
    let capped: Vec<Abs> = current.iter().map(Abs::capped).collect();
    let within = capped.get(position)?;
    actions.iter().enumerate().position(|(action_idx, action)| {
        let mut produced = vec![Abs::Bottom; capped.len()];
        step_one(&capped, (action_idx, action), picks, &mut produced);
        produced
            .get(position)
            .is_some_and(|value| !value.subset_of(within))
    })
}

fn field_root(expression: &Expression) -> Option<usize> {
    match expression {
        Expression::Field(position) => Some(*position),
        Expression::Get(inner, _) => field_root(inner),
        Expression::Apply(
            Operator::Sequence(SequenceOperator::Size) | Operator::Map(MapOperator::MustGet),
            arguments,
        ) => arguments.first().and_then(field_root),
        _ => None,
    }
}

fn record_threshold(
    target: &Expression,
    constant: i64,
    binds: &[(usize, Option<&Expression>)],
    out: &mut [Thresholds],
) {
    let Some(normed) = norm(target, binds) else {
        return;
    };
    let Some(pos) = field_root(&normed) else {
        return;
    };
    let Some(bucket) = out.get_mut(pos) else {
        return;
    };
    if matches!(
        normed,
        Expression::Apply(Operator::Sequence(SequenceOperator::Size), _)
    ) {
        bucket.add_sequence(constant);
    } else {
        bucket.add_int(constant);
    }
}

fn collect_thresholds_expression<'e>(
    expression: &'e Expression,
    binds: &mut Vec<(usize, Option<&'e Expression>)>,
    out: &mut [Thresholds],
) {
    match expression {
        Expression::And(left, right) | Expression::Or(left, right) => {
            collect_thresholds_expression(left, binds, out);
            collect_thresholds_expression(right, binds, out);
        }
        Expression::Bind { slot, value, body } => {
            collect_thresholds_expression(value, binds, out);
            binds.push((*slot, Some(value)));
            collect_thresholds_expression(body, binds, out);
            binds.pop();
        }
        Expression::Choose(test, yes, no) => {
            collect_thresholds_expression(test, binds, out);
            collect_thresholds_expression(yes, binds, out);
            collect_thresholds_expression(no, binds, out);
        }
        Expression::Apply(Operator::Differ | Operator::Equal | Operator::Order(_), arguments) => {
            if let [left, right] = arguments.as_slice() {
                if let Some(constant) = const_int(right, binds) {
                    record_threshold(left, constant, binds, out);
                } else if let Some(constant) = const_int(left, binds) {
                    record_threshold(right, constant, binds, out);
                }
            }
            for argument in arguments {
                collect_thresholds_expression(argument, binds, out);
            }
        }
        Expression::Apply(_, arguments) => {
            for argument in arguments {
                collect_thresholds_expression(argument, binds, out);
            }
        }
        Expression::Record(fields) => {
            for (_, inner) in fields {
                collect_thresholds_expression(inner, binds, out);
            }
        }
        Expression::With(base, changes) => {
            collect_thresholds_expression(base, binds, out);
            for (_, inner) in changes {
                collect_thresholds_expression(inner, binds, out);
            }
        }
        Expression::Get(inner, _) => collect_thresholds_expression(inner, binds, out),
        Expression::SetOf(items) | Expression::SequenceOf(items) => {
            for item in items {
                collect_thresholds_expression(item, binds, out);
            }
        }
        Expression::MapOf(entries) => {
            for (k, value) in entries {
                collect_thresholds_expression(k, binds, out);
                collect_thresholds_expression(value, binds, out);
            }
        }
        Expression::Fold {
            source,
            start,
            body,
            ..
        } => {
            collect_thresholds_expression(source, binds, out);
            collect_thresholds_expression(start, binds, out);
            collect_thresholds_expression(body, binds, out);
        }
        Expression::Sweep { source, body, .. } => {
            collect_thresholds_expression(source, binds, out);
            collect_thresholds_expression(body, binds, out);
        }
        _ => {}
    }
}

fn collect_thresholds(field_count: usize, actions: &[Action]) -> Vec<Thresholds> {
    let mut out = vec![Thresholds::default(); field_count];
    let mut binds = Vec::new();
    for action in actions {
        binds.clear();
        collect_thresholds_expression(action.guard.expression(), &mut binds, &mut out);
        for update in action.updates.iter().flatten() {
            binds.clear();
            collect_thresholds_expression(update.expression(), &mut binds, &mut out);
        }
    }
    for bucket in &mut out {
        bucket.finish();
    }
    out
}

fn is_post_fixpoint(produced: &[Abs], candidate: &[Abs]) -> bool {
    produced
        .iter()
        .zip(candidate)
        .all(|(next, bound)| next.subset_of(bound))
}

pub(crate) struct Inferred {
    pub(crate) domains: Vec<Domain>,
    pub(crate) guesses: Vec<Option<Guess>>,
}

impl Inferred {
    pub(crate) fn unchanged(initial: &[Domain]) -> Self {
        Self {
            domains: initial.to_vec(),
            guesses: vec![None; initial.len()],
        }
    }
}

pub(crate) fn infer(
    initial: &[Domain],
    starts: &[Vec<Value>],
    actions: &[Action],
    picks: &[Pick],
) -> Inferred {
    if initial.is_empty() || starts.is_empty() {
        return Inferred::unchanged(initial);
    }
    let pick_map: HashMap<(usize, usize), &Expression> = picks
        .iter()
        .filter(|pick| pick.script.is_none())
        .map(|pick| ((pick.action, pick.input), pick.from.expression()))
        .collect();
    let thresholds = collect_thresholds(initial.len(), actions);
    let max_thresholds = thresholds.iter().map(Thresholds::len).max().unwrap_or(0);
    let widen_steps = WIDEN_STEPS.saturating_add(max_thresholds.saturating_mul(2));
    let mut seed = vec![Abs::Bottom; initial.len()];
    for state in starts {
        for (slot, value) in seed.iter_mut().zip(state) {
            *slot = slot.join(&Abs::of_value(value));
        }
    }
    let mut current = seed.clone();
    let mut converged = false;
    for step in 0..DIRECT_STEPS.saturating_add(widen_steps) {
        let produced = step_all(&current, &seed, actions, &pick_map);
        let joined: Vec<Abs> = current
            .iter()
            .zip(&produced)
            .map(|(old, new)| old.join(new))
            .collect();
        if joined == current {
            converged = true;
            break;
        }
        current = if step < DIRECT_STEPS {
            joined
        } else {
            current
                .iter()
                .zip(&joined)
                .zip(&thresholds)
                .map(|((old, new), field_thresholds)| old.widen(new, field_thresholds))
                .collect()
        };
    }
    if !converged {
        return Inferred::unchanged(initial);
    }
    for _ in 0..NARROW_STEPS {
        let candidate = step_all(&current, &seed, actions, &pick_map);
        if candidate == current || !is_post_fixpoint(&candidate, &current) {
            break;
        }
        let check = step_all(&candidate, &seed, actions, &pick_map);
        if is_post_fixpoint(&check, &candidate) {
            current = candidate;
        } else {
            break;
        }
    }
    let verified = step_all(&current, &seed, actions, &pick_map);
    if !is_post_fixpoint(&seed, &current) || !is_post_fixpoint(&verified, &current) {
        return Inferred::unchanged(initial);
    }
    let holds_starts = |position: usize, domain: &Domain| {
        starts.iter().all(|state| {
            state
                .get(position)
                .is_some_and(|value| domain.contains(value))
        })
    };
    let domains: Vec<Domain> = initial
        .iter()
        .zip(&current)
        .enumerate()
        .map(|(position, (base, inferred))| {
            if *base != Domain::Any {
                return base.clone();
            }
            match inferred.to_domain(Bounds::Proven) {
                Some(domain) if holds_starts(position, &domain) => domain,
                _ => Domain::Any,
            }
        })
        .collect();
    let guesses = domains
        .iter()
        .zip(&current)
        .enumerate()
        .map(|(position, (proven, inferred))| {
            if *proven != Domain::Any {
                return None;
            }
            let domain = inferred
                .to_domain(Bounds::Guessed)
                .filter(|domain| holds_starts(position, domain))?;
            Some(Guess {
                domain,
                unbounded_in: unbounded_in(&current, position, actions, &pick_map),
            })
        })
        .collect();
    Inferred { domains, guesses }
}

#[cfg(test)]
mod tests {
    use crate::code;
    use earnest_ir::{
        Action, Expression, Guess, Input, Layout, MapOperator, Math, Operator, Order, Pick,
        SequenceOperator, SetOperator,
    };
    use earnest_value::{Domain, Symbols, Value};
    use std::collections::{BTreeMap, BTreeSet};

    fn infer(
        initial: &[Domain],
        starts: &[Vec<Value>],
        actions: &[Action],
        picks: &[Pick],
    ) -> Vec<Domain> {
        super::infer(initial, starts, actions, picks).domains
    }

    fn action(inputs: Vec<Input>, guard: Expression, updates: Vec<Option<Expression>>) -> Action {
        Action {
            id: "act".to_owned(),
            label: "act".to_owned(),
            line: 1,
            inputs,
            guard: code(guard),
            updates: updates
                .into_iter()
                .map(|expression| expression.map(code))
                .collect(),
            slots: 8,
        }
    }

    fn shelves_order(
        items: &[Value],
        item_symbol: earnest_value::Symbol,
        qty_symbol: earnest_value::Symbol,
    ) -> Action {
        action(
            vec![
                Input {
                    name: "i".to_owned(),
                    slot: 0,
                    domain: Domain::OneOf(items.to_vec()),
                    values: items.to_vec(),
                },
                Input {
                    name: "q".to_owned(),
                    slot: 1,
                    domain: Domain::Int { low: 1, high: 2 },
                    values: vec![Value::Int(1), Value::Int(2)],
                },
            ],
            Expression::Apply(
                Operator::Order(Order::Less),
                vec![
                    Expression::Apply(
                        Operator::Sequence(SequenceOperator::Size),
                        vec![Expression::Field(1)],
                    ),
                    Expression::Const(Value::Int(3)),
                ],
            ),
            vec![
                None,
                Some(Expression::Apply(
                    Operator::Sequence(SequenceOperator::Push),
                    vec![
                        Expression::Field(1),
                        Expression::Record(vec![
                            (item_symbol, Expression::Local(0)),
                            (qty_symbol, Expression::Local(1)),
                        ]),
                    ],
                )),
                None,
                None,
            ],
        )
    }

    fn shelves_ship(
        item_symbol: earnest_value::Symbol,
        qty_symbol: earnest_value::Symbol,
    ) -> Action {
        let head = Expression::Apply(
            Operator::Sequence(SequenceOperator::Head),
            vec![Expression::Field(1)],
        );
        let stock_of_o = Expression::Apply(
            Operator::Map(MapOperator::MustGet),
            vec![
                Expression::Field(0),
                Expression::Get(Box::new(Expression::Local(2)), item_symbol),
            ],
        );
        let qty_of_o = Expression::Get(Box::new(Expression::Local(2)), qty_symbol);
        action(
            Vec::new(),
            Expression::And(
                Box::new(Expression::Apply(
                    Operator::Order(Order::Greater),
                    vec![
                        Expression::Apply(
                            Operator::Sequence(SequenceOperator::Size),
                            vec![Expression::Field(1)],
                        ),
                        Expression::Const(Value::Int(0)),
                    ],
                )),
                Box::new(Expression::Bind {
                    slot: 2,
                    value: Box::new(head.clone()),
                    body: Box::new(Expression::Apply(
                        Operator::Order(Order::GreaterOrEqual),
                        vec![stock_of_o.clone(), qty_of_o.clone()],
                    )),
                }),
            ),
            vec![
                Some(Expression::Bind {
                    slot: 2,
                    value: Box::new(head),
                    body: Box::new(Expression::Apply(
                        Operator::Map(MapOperator::Set),
                        vec![
                            Expression::Field(0),
                            Expression::Get(Box::new(Expression::Local(2)), item_symbol),
                            Expression::Apply(
                                Operator::Math(Math::Subtract),
                                vec![stock_of_o, qty_of_o],
                            ),
                        ],
                    )),
                }),
                Some(Expression::Apply(
                    Operator::Sequence(SequenceOperator::Tail),
                    vec![Expression::Field(1)],
                )),
                Some(Expression::Apply(
                    Operator::Set(SetOperator::Union),
                    vec![
                        Expression::Field(2),
                        Expression::SetOf(vec![Expression::Apply(
                            Operator::Math(Math::Remainder),
                            vec![Expression::Field(3), Expression::Const(Value::Int(8))],
                        )]),
                    ],
                )),
                Some(Expression::Apply(
                    Operator::Math(Math::Remainder),
                    vec![
                        Expression::Apply(
                            Operator::Math(Math::Add),
                            vec![Expression::Field(3), Expression::Const(Value::Int(1))],
                        ),
                        Expression::Const(Value::Int(8)),
                    ],
                )),
            ],
        )
    }

    fn shelves_restock(items: &[Value]) -> Action {
        let stock_of_i = Expression::Apply(
            Operator::Map(MapOperator::MustGet),
            vec![Expression::Field(0), Expression::Local(0)],
        );
        action(
            vec![Input {
                name: "i".to_owned(),
                slot: 0,
                domain: Domain::OneOf(items.to_vec()),
                values: items.to_vec(),
            }],
            Expression::Apply(
                Operator::Order(Order::Less),
                vec![stock_of_i.clone(), Expression::Const(Value::Int(6))],
            ),
            vec![
                Some(Expression::Apply(
                    Operator::Map(MapOperator::Set),
                    vec![
                        Expression::Field(0),
                        Expression::Local(0),
                        Expression::Apply(
                            Operator::Math(Math::Add),
                            vec![stock_of_i, Expression::Const(Value::Int(1))],
                        ),
                    ],
                )),
                None,
                None,
                None,
            ],
        )
    }

    #[test]
    fn shelves_infers_finite_domains_that_all_have_flat_layouts() {
        let mut symbols = Symbols::default();
        let text_a = Value::Str(symbols.intern("a"));
        let text_b = Value::Str(symbols.intern("b"));
        let text_c = Value::Str(symbols.intern("c"));
        let item_symbol = symbols.intern("item");
        let qty_symbol = symbols.intern("qty");

        let mut init_stock = BTreeMap::new();
        init_stock.insert(text_a.clone(), Value::Int(6));
        init_stock.insert(text_b.clone(), Value::Int(6));
        init_stock.insert(text_c.clone(), Value::Int(6));
        let starts = vec![vec![
            Value::map(init_stock),
            Value::sequence(Vec::new()),
            Value::set(BTreeSet::new()),
            Value::Int(0),
        ]];
        let items = vec![text_a, text_b, text_c];
        let domains = infer(
            &[Domain::Any, Domain::Any, Domain::Any, Domain::Any],
            &starts,
            &[
                shelves_order(&items, item_symbol, qty_symbol),
                shelves_ship(item_symbol, qty_symbol),
                shelves_restock(&items),
            ],
            &[],
        );
        assert_eq!(
            domains[0],
            Domain::Map(
                Box::new(Domain::OneOf(items.clone())),
                Box::new(Domain::Int { low: 0, high: 6 }),
            ),
            "stock is a map from a, b, c to 0..=6"
        );
        assert_eq!(
            domains[1],
            Domain::Sequence {
                item: Box::new(Domain::Record(vec![
                    (item_symbol, Domain::OneOf(items)),
                    (qty_symbol, Domain::Int { low: 1, high: 2 }),
                ])),
                max: 3,
            },
            "queue holds up to 3 orders"
        );
        assert_eq!(
            domains[2],
            Domain::Set(Box::new(Domain::Int { low: 0, high: 7 })),
            "shipped holds ticks 0..=7"
        );
        assert_eq!(domains[3], Domain::Int { low: 0, high: 7 }, "tick is 0..=7");
        for domain in &domains {
            assert!(
                Layout::of(domain).is_some(),
                "every inferred domain fits a flat layout: {domain:?}"
            );
        }
    }

    #[test]
    fn widening_and_narrowing_recover_a_wide_guarded_range() {
        let starts = vec![vec![Value::Int(0)]];
        let step = action(
            Vec::new(),
            Expression::Apply(
                Operator::Order(Order::Less),
                vec![Expression::Field(0), Expression::Const(Value::Int(100))],
            ),
            vec![Some(Expression::Apply(
                Operator::Math(Math::Add),
                vec![Expression::Field(0), Expression::Const(Value::Int(1))],
            ))],
        );
        let domains = infer(&[Domain::Any], &starts, &[step], &[]);
        assert_eq!(
            domains,
            [Domain::Int { low: 0, high: 100 }],
            "narrowing recovers 0..=100 after widening"
        );
    }

    #[test]
    fn a_value_bound_only_when_a_test_holds_keeps_the_range_of_the_value() {
        let below_five = Expression::Apply(
            Operator::Order(Order::Less),
            vec![Expression::Field(0), Expression::Const(Value::Int(5))],
        );
        let one_more = Expression::Apply(
            Operator::Math(Math::Add),
            vec![Expression::Field(0), Expression::Const(Value::Int(1))],
        );
        let step = action(
            Vec::new(),
            Expression::Const(Value::Bool(true)),
            vec![Some(Expression::Bind {
                slot: 0,
                value: Box::new(Expression::Choose(
                    Box::new(below_five.clone()),
                    Box::new(one_more),
                    Box::new(Expression::SetOf(Vec::new())),
                )),
                body: Box::new(Expression::Choose(
                    Box::new(below_five),
                    Box::new(Expression::Local(0)),
                    Box::new(Expression::Const(Value::Int(0))),
                )),
            })],
        );
        let domains = infer(&[Domain::Any], &[vec![Value::Int(0)]], &[step], &[]);
        assert_eq!(domains, [Domain::Int { low: 0, high: 5 }]);
    }

    #[test]
    fn an_unguarded_counter_and_overflow_stay_any() {
        let starts = vec![vec![Value::Int(0), Value::Int(i64::MAX)]];
        let step = action(
            Vec::new(),
            Expression::Const(Value::Bool(true)),
            vec![
                Some(Expression::Apply(
                    Operator::Math(Math::Add),
                    vec![Expression::Field(0), Expression::Const(Value::Int(1))],
                )),
                Some(Expression::Apply(
                    Operator::Math(Math::Add),
                    vec![Expression::Field(1), Expression::Const(Value::Int(1))],
                )),
            ],
        );
        let domains = infer(&[Domain::Any, Domain::Any], &starts, &[step], &[]);
        assert_eq!(
            domains,
            [Domain::Any, Domain::Any],
            "unbounded growth and i64 overflow fall back to Any"
        );
    }

    #[test]
    fn an_unguarded_counter_is_guessed_and_names_its_update_but_overflow_is_not() {
        let starts = vec![vec![Value::Int(0), Value::Int(i64::MAX)]];
        let hold = action(
            Vec::new(),
            Expression::Const(Value::Bool(true)),
            vec![None, None],
        );
        let step = action(
            Vec::new(),
            Expression::Const(Value::Bool(true)),
            vec![
                Some(Expression::Apply(
                    Operator::Math(Math::Add),
                    vec![Expression::Field(0), Expression::Const(Value::Int(1))],
                )),
                Some(Expression::Apply(
                    Operator::Math(Math::Add),
                    vec![Expression::Field(1), Expression::Const(Value::Int(1))],
                )),
            ],
        );
        let inferred = super::infer(&[Domain::Any, Domain::Any], &starts, &[hold, step], &[]);
        assert_eq!(inferred.domains, [Domain::Any, Domain::Any]);
        assert_eq!(
            inferred.guesses,
            [
                Some(Guess {
                    domain: Domain::Int {
                        low: 0,
                        high: 65_535
                    },
                    unbounded_in: Some(1),
                }),
                None,
            ],
            "the counter is stored in 16 bits from its start; a range past i64 is not guessed"
        );
    }

    #[test]
    fn a_dynamic_pick_from_a_bounded_set_infers_the_target_range() {
        let starts = vec![vec![
            Value::set(BTreeSet::from([Value::Int(1), Value::Int(3)])),
            Value::Int(0),
        ]];
        let step = action(
            vec![Input {
                name: "x".to_owned(),
                slot: 0,
                domain: Domain::Any,
                values: Vec::new(),
            }],
            Expression::Const(Value::Bool(true)),
            vec![None, Some(Expression::Local(0))],
        );
        let picks = vec![Pick {
            script: None,
            action: 0,
            input: 0,
            from: code(Expression::Field(0)),
        }];
        let domains = infer(&[Domain::Any, Domain::Any], &starts, &[step], &picks);
        assert_eq!(
            domains[1],
            Domain::Int { low: 0, high: 3 },
            "picking from a set of 1..=3 bounds the written field to 0..=3"
        );
    }

    #[test]
    fn a_differ_guard_with_unit_step_infers_a_finite_int_domain() {
        let up = action(
            Vec::new(),
            Expression::Apply(
                Operator::Differ,
                vec![Expression::Field(0), Expression::Const(Value::Int(999_999))],
            ),
            vec![Some(Expression::Apply(
                Operator::Math(Math::Add),
                vec![Expression::Field(0), Expression::Const(Value::Int(1))],
            ))],
        );
        assert_eq!(
            infer(&[Domain::Any], &[vec![Value::Int(0)]], &[up], &[]),
            [Domain::Int {
                low: 0,
                high: 999_999
            }],
            "x != 999999 with x' = x + 1 from 0 closes at 0..=999999"
        );

        let down = action(
            Vec::new(),
            Expression::Apply(
                Operator::Differ,
                vec![Expression::Field(0), Expression::Const(Value::Int(0))],
            ),
            vec![Some(Expression::Apply(
                Operator::Math(Math::Subtract),
                vec![Expression::Field(0), Expression::Const(Value::Int(1))],
            ))],
        );
        assert_eq!(
            infer(&[Domain::Any], &[vec![Value::Int(999_999)]], &[down], &[]),
            [Domain::Int {
                low: 0,
                high: 999_999
            }],
            "x != 0 with x' = x - 1 from 999999 closes at 0..=999999"
        );
    }

    #[test]
    fn a_differ_guard_that_steps_over_the_excluded_value_stays_any() {
        let skip = action(
            Vec::new(),
            Expression::Apply(
                Operator::Differ,
                vec![Expression::Field(0), Expression::Const(Value::Int(999_999))],
            ),
            vec![Some(Expression::Apply(
                Operator::Math(Math::Add),
                vec![Expression::Field(0), Expression::Const(Value::Int(2))],
            ))],
        );
        assert_eq!(
            infer(&[Domain::Any], &[vec![Value::Int(0)]], &[skip], &[]),
            [Domain::Any],
            "x != 999999 with x' = x + 2 from 0 skips 999999 and must stay Any"
        );
    }

    #[test]
    fn a_differ_guard_on_sequence_length_bounds_the_sequence() {
        let grow = action(
            Vec::new(),
            Expression::Apply(
                Operator::Differ,
                vec![
                    Expression::Apply(
                        Operator::Sequence(SequenceOperator::Size),
                        vec![Expression::Field(0)],
                    ),
                    Expression::Const(Value::Int(20)),
                ],
            ),
            vec![Some(Expression::Apply(
                Operator::Sequence(SequenceOperator::Push),
                vec![Expression::Field(0), Expression::Const(Value::Int(1))],
            ))],
        );
        assert_eq!(
            infer(
                &[Domain::Any],
                &[vec![Value::sequence(Vec::new())]],
                &[grow],
                &[]
            ),
            [Domain::Sequence {
                item: Box::new(Domain::Int { low: 1, high: 1 }),
                max: 20,
            }],
            "xs.length() != 20 with append closes at max length 20"
        );
    }

    #[test]
    fn foldl_over_a_bounded_list_preserves_length_and_bounds_accumulators() {
        let starts = vec![vec![
            Value::sequence(vec![
                Value::Int(0),
                Value::Int(1),
                Value::Int(2),
                Value::Int(3),
            ]),
            Value::Int(0),
        ]];
        let rebuild = action(
            Vec::new(),
            Expression::Const(Value::Bool(true)),
            vec![
                Some(Expression::Fold {
                    shelf: earnest_ir::Shelf::Sequence,
                    source: Box::new(Expression::Field(0)),
                    start: Box::new(Expression::SequenceOf(Vec::new())),
                    total: 0,
                    item: 1,
                    body: Box::new(Expression::Apply(
                        Operator::Sequence(SequenceOperator::Push),
                        vec![Expression::Local(0), Expression::Local(1)],
                    )),
                }),
                Some(Expression::Fold {
                    shelf: earnest_ir::Shelf::Sequence,
                    source: Box::new(Expression::Field(0)),
                    start: Box::new(Expression::Const(Value::Int(0))),
                    total: 2,
                    item: 3,
                    body: Box::new(Expression::Apply(
                        Operator::Math(Math::Add),
                        vec![Expression::Local(2), Expression::Const(Value::Int(1))],
                    )),
                }),
            ],
        );
        let domains = infer(&[Domain::Any, Domain::Any], &starts, &[rebuild], &[]);
        assert_eq!(
            domains[0],
            Domain::Sequence {
                item: Box::new(Domain::Int { low: 0, high: 3 }),
                max: 4,
            },
            "foldl rebuilding a 4-element list keeps max length 4"
        );
        assert_eq!(
            domains[1],
            Domain::Int { low: 0, high: 4 },
            "foldl counting a 4-element list closes at 0..=4"
        );
    }

    #[test]
    fn fold_over_a_finite_set_and_in_tlc_order_preserve_length() {
        let starts = vec![vec![
            Value::set(BTreeSet::from([
                Value::Int(1),
                Value::Int(2),
                Value::Int(3),
            ])),
            Value::sequence(Vec::new()),
            Value::sequence(Vec::new()),
        ]];
        let step = action(
            Vec::new(),
            Expression::Const(Value::Bool(true)),
            vec![
                None,
                Some(Expression::Fold {
                    shelf: earnest_ir::Shelf::Set,
                    source: Box::new(Expression::Field(0)),
                    start: Box::new(Expression::SequenceOf(Vec::new())),
                    total: 0,
                    item: 1,
                    body: Box::new(Expression::Apply(
                        Operator::Sequence(SequenceOperator::Push),
                        vec![Expression::Local(0), Expression::Local(1)],
                    )),
                }),
                Some(Expression::Apply(
                    Operator::InTlcOrder,
                    vec![Expression::Field(0)],
                )),
            ],
        );
        let domains = infer(
            &[Domain::Any, Domain::Any, Domain::Any],
            &starts,
            &[step],
            &[],
        );
        assert_eq!(
            domains[1],
            Domain::Sequence {
                item: Box::new(Domain::Int { low: 1, high: 3 }),
                max: 3,
            },
            "folding a set of 1..=3 into a list keeps max length 3"
        );
        assert_eq!(
            domains[2],
            Domain::Sequence {
                item: Box::new(Domain::Int { low: 1, high: 3 }),
                max: 3,
            },
            "inTlcOrder on a set of 1..=3 keeps max length 3"
        );
    }
}
