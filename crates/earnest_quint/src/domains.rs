use earnest_ir::{Action, Expr, MapOp, Math, Op, Order, Pick, SeqOp, SetOp, Shelf, Sweep};
use earnest_value::{Domain, Sym, Value};
use std::collections::HashMap;

const MAX_ONE_OF: usize = 256;
const MAX_SEQ_LEN: usize = 1024;
const MAX_NORM_NODES: usize = 32;
const DIRECT_STEPS: usize = 16;
const WIDEN_STEPS: usize = 16;
const NARROW_STEPS: usize = 8;
const FOLD_STEPS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Abs {
    Bottom,
    Bool,
    Int { lo: Option<i64>, hi: Option<i64> },
    OneOf(Vec<Value>),
    Record(Vec<(Sym, Self)>),
    Set(Box<Self>),
    Map { key: Box<Self>, value: Box<Self> },
    Seq { item: Box<Self>, max: Option<usize> },
    Top,
}

impl Abs {
    fn of_value(value: &Value) -> Self {
        match value {
            Value::Bool(_) => Self::Bool,
            Value::Int(number) => Self::Int {
                lo: Some(*number),
                hi: Some(*number),
            },
            Value::Str(_) | Value::Null => Self::OneOf(vec![value.clone()]),
            Value::Record(fields) => {
                let mut pairs: Vec<(Sym, Self)> = fields
                    .iter()
                    .map(|(name, inner)| (*name, Self::of_value(inner)))
                    .collect();
                pairs.sort_by_key(|(name, _)| *name);
                Self::Record(pairs)
            }
            Value::Set(items) => {
                let elem = items
                    .iter()
                    .fold(Self::Bottom, |acc, item| acc.join(&Self::of_value(item)));
                Self::Set(Box::new(elem))
            }
            Value::Map(entries) => {
                let (key, val) = entries.iter().fold(
                    (Self::Bottom, Self::Bottom),
                    |(acc_k, acc_v), (each_k, each_v)| {
                        (
                            acc_k.join(&Self::of_value(each_k)),
                            acc_v.join(&Self::of_value(each_v)),
                        )
                    },
                );
                Self::Map {
                    key: Box::new(key),
                    value: Box::new(val),
                }
            }
            Value::Seq(items) => {
                let item = items
                    .iter()
                    .fold(Self::Bottom, |acc, each| acc.join(&Self::of_value(each)));
                Self::Seq {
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
            Domain::Int { lo, hi } if lo <= hi => Self::Int {
                lo: Some(*lo),
                hi: Some(*hi),
            },
            Domain::Int { .. } => Self::Bottom,
            Domain::OneOf(values) => values
                .iter()
                .fold(Self::Bottom, |acc, value| acc.join(&Self::of_value(value))),
            Domain::Record(fields) => {
                let mut pairs: Vec<(Sym, Self)> = fields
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
            Domain::Seq { item, max } => Self::Seq {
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
            (Self::Int { lo: l1, hi: h1 }, Self::Int { lo: l2, hi: h2 }) => Self::Int {
                lo: min_lo(*l1, *l2),
                hi: max_hi(*h1, *h2),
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
            (Self::Seq { item: i1, max: m1 }, Self::Seq { item: i2, max: m2 }) => Self::Seq {
                item: Box::new(i1.join(i2)),
                max: max_len(*m1, *m2),
            },
            _ => Self::Top,
        }
    }

    fn widen(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Bottom, right) => right.clone(),
            (left, Self::Bottom) => left.clone(),
            (Self::Bool, Self::Bool) => Self::Bool,
            (Self::Int { lo: l1, hi: h1 }, Self::Int { lo: l2, hi: h2 }) => {
                let lo = match (*l1, *l2) {
                    (Some(old), Some(new)) if new < old => None,
                    (None, _) | (_, None) => None,
                    (Some(old), Some(_)) => Some(old),
                };
                let hi = match (*h1, *h2) {
                    (Some(old), Some(new)) if new > old => None,
                    (None, _) | (_, None) => None,
                    (Some(old), Some(_)) => Some(old),
                };
                Self::Int { lo, hi }
            }
            (Self::OneOf(_), Self::OneOf(_)) => self.join(other),
            (Self::Record(left), Self::Record(right))
                if left.len() == right.len()
                    && left.iter().zip(right).all(|((k1, _), (k2, _))| k1 == k2) =>
            {
                Self::Record(
                    left.iter()
                        .zip(right)
                        .map(|((name, v1), (_, v2))| (*name, v1.widen(v2)))
                        .collect(),
                )
            }
            (Self::Set(left), Self::Set(right)) => Self::Set(Box::new(left.widen(right))),
            (Self::Map { key: k1, value: v1 }, Self::Map { key: k2, value: v2 }) => Self::Map {
                key: Box::new(k1.widen(k2)),
                value: Box::new(v1.widen(v2)),
            },
            (Self::Seq { item: i1, max: m1 }, Self::Seq { item: i2, max: m2 }) => {
                let max = match (*m1, *m2) {
                    (Some(old), Some(new)) if new > old => None,
                    (None, _) | (_, None) => None,
                    (Some(old), Some(_)) => Some(old),
                };
                Self::Seq {
                    item: Box::new(i1.widen(i2)),
                    max,
                }
            }
            _ => Self::Top,
        }
    }

    fn subset_of(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bottom, _) | (_, Self::Top) | (Self::Bool, Self::Bool) => true,
            (Self::Int { lo: l1, hi: h1 }, Self::Int { lo: l2, hi: h2 }) => {
                let lo_ok = match (*l1, *l2) {
                    (_, None) => true,
                    (None, Some(_)) => false,
                    (Some(a), Some(b)) => a >= b,
                };
                let hi_ok = match (*h1, *h2) {
                    (_, None) => true,
                    (None, Some(_)) => false,
                    (Some(a), Some(b)) => a <= b,
                };
                lo_ok && hi_ok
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
            (Self::Seq { item: i1, max: m1 }, Self::Seq { item: i2, max: m2 }) => {
                let max_ok = match (*m1, *m2) {
                    (_, None) => true,
                    (None, Some(_)) => false,
                    (Some(a), Some(b)) => a <= b,
                };
                max_ok && i1.subset_of(i2)
            }
            _ => false,
        }
    }

    fn to_domain(&self) -> Option<Domain> {
        match self {
            Self::Bool => Some(Domain::Bool),
            Self::Int {
                lo: Some(lo),
                hi: Some(hi),
            } if lo <= hi => Some(Domain::Int { lo: *lo, hi: *hi }),
            Self::OneOf(values) => Some(Domain::OneOf(values.clone())),
            Self::Record(fields) => {
                let mut out = Vec::with_capacity(fields.len());
                for (name, inner) in fields {
                    out.push((*name, inner.to_inner_domain()?));
                }
                Some(Domain::Record(out))
            }
            Self::Set(item) => Some(Domain::Set(Box::new(item.to_inner_domain()?))),
            Self::Map { key, value } => Some(Domain::Map(
                Box::new(key.to_inner_domain()?),
                Box::new(value.to_inner_domain()?),
            )),
            Self::Seq {
                item,
                max: Some(max),
            } if *max <= MAX_SEQ_LEN => Some(Domain::Seq {
                item: Box::new(item.to_inner_domain()?),
                max: *max,
            }),
            Self::Bottom | Self::Top | Self::Int { .. } | Self::Seq { .. } => None,
        }
    }

    fn to_inner_domain(&self) -> Option<Domain> {
        match self {
            Self::Bottom => Some(Domain::OneOf(Vec::new())),
            other => other.to_domain(),
        }
    }
}

fn min_lo(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    Some(left?.min(right?))
}

fn max_hi(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    Some(left?.max(right?))
}

fn max_len(left: Option<usize>, right: Option<usize>) -> Option<usize> {
    Some(left?.max(right?))
}

fn clamp_int(
    lo: Option<i64>,
    hi: Option<i64>,
    bound_lo: Option<i64>,
    bound_hi: Option<i64>,
) -> Abs {
    let lo = match (lo, bound_lo) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    };
    let hi = match (hi, bound_hi) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    };
    if let (Some(a), Some(b)) = (lo, hi)
        && a > b
    {
        return Abs::Bottom;
    }
    Abs::Int { lo, hi }
}

#[derive(Default)]
struct Facts {
    int_bounds: Vec<(Expr, Option<i64>, Option<i64>)>,
    seq_max: Vec<(Expr, usize)>,
    diff_ge: Vec<(Expr, Expr, i64)>,
    in_set: Vec<(Expr, Vec<Value>)>,
}

#[derive(Clone, Copy)]
struct Mark {
    int_bounds: usize,
    seq_max: usize,
    diff_ge: usize,
    in_set: usize,
}

impl Facts {
    fn mark(&self) -> Mark {
        Mark {
            int_bounds: self.int_bounds.len(),
            seq_max: self.seq_max.len(),
            diff_ge: self.diff_ge.len(),
            in_set: self.in_set.len(),
        }
    }

    fn rewind(&mut self, mark: Mark) {
        self.int_bounds.truncate(mark.int_bounds);
        self.seq_max.truncate(mark.seq_max);
        self.diff_ge.truncate(mark.diff_ge);
        self.in_set.truncate(mark.in_set);
    }

    fn is_empty(&self) -> bool {
        self.int_bounds.is_empty()
            && self.seq_max.is_empty()
            && self.diff_ge.is_empty()
            && self.in_set.is_empty()
    }

    fn add_int_bound(&mut self, expr: Expr, lo: Option<i64>, hi: Option<i64>) {
        if let Expr::Apply(Op::Seq(SeqOp::Size), args) = &expr
            && let [seq_expr] = args.as_slice()
            && let Some(max) = hi.and_then(|bound| usize::try_from(bound).ok())
        {
            self.seq_max.push((seq_expr.clone(), max));
        }
        self.int_bounds.push((expr, lo, hi));
    }

    fn int_bound(&self, target: &Expr) -> (Option<i64>, Option<i64>) {
        let mut lo: Option<i64> = None;
        let mut hi: Option<i64> = None;
        for (expr, bound_lo, bound_hi) in &self.int_bounds {
            if expr == target {
                if let Some(bound) = bound_lo {
                    lo = Some(lo.map_or(*bound, |have| have.max(*bound)));
                }
                if let Some(bound) = bound_hi {
                    hi = Some(hi.map_or(*bound, |have| have.min(*bound)));
                }
            }
        }
        (lo, hi)
    }

    fn seq_limit(&self, target: &Expr) -> Option<usize> {
        self.seq_max
            .iter()
            .filter(|(expr, _)| expr == target)
            .map(|(_, limit)| *limit)
            .min()
    }

    fn diff_lower(&self, left: &Expr, right: &Expr) -> Option<i64> {
        self.diff_ge
            .iter()
            .filter(|(a, b, _)| a == left && b == right)
            .map(|(_, _, min_diff)| *min_diff)
            .max()
    }

    fn set_values(&self, target: &Expr) -> Option<&[Value]> {
        self.in_set
            .iter()
            .rev()
            .find(|(expr, _)| expr == target)
            .map(|(_, values)| values.as_slice())
    }
}

fn normalize(expr: &Expr, binds: &[(usize, Option<&Expr>)], budget: &mut usize) -> Option<Expr> {
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    match expr {
        Expr::Const(value) => Some(Expr::Const(value.clone())),
        Expr::Field(position) => Some(Expr::Field(*position)),
        Expr::Local(slot) => match binds.iter().rev().find(|(bound, _)| bound == slot) {
            Some((_, Some(value))) => normalize(value, binds, budget),
            Some((_, None)) => None,
            None => Some(Expr::Local(*slot)),
        },
        Expr::Apply(op, args) => {
            let mut out = Vec::with_capacity(args.len());
            for arg in args {
                out.push(normalize(arg, binds, budget)?);
            }
            Some(Expr::Apply(*op, out))
        }
        Expr::Get(inner, name) => {
            Some(Expr::Get(Box::new(normalize(inner, binds, budget)?), *name))
        }
        Expr::Record(fields) => {
            let mut out = Vec::with_capacity(fields.len());
            for (name, inner) in fields {
                out.push((*name, normalize(inner, binds, budget)?));
            }
            Some(Expr::Record(out))
        }
        Expr::SetOf(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(normalize(item, binds, budget)?);
            }
            Some(Expr::SetOf(out))
        }
        Expr::SeqOf(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(normalize(item, binds, budget)?);
            }
            Some(Expr::SeqOf(out))
        }
        _ => None,
    }
}

fn norm(expr: &Expr, binds: &[(usize, Option<&Expr>)]) -> Option<Expr> {
    let mut budget = MAX_NORM_NODES;
    normalize(expr, binds, &mut budget)
}

fn const_int(expr: &Expr, binds: &[(usize, Option<&Expr>)]) -> Option<i64> {
    match expr {
        Expr::Const(Value::Int(number)) => Some(*number),
        Expr::Apply(Op::Negate, args) => {
            let [inner] = args.as_slice() else {
                return None;
            };
            const_int(inner, binds)?.checked_neg()
        }
        Expr::Local(slot) => {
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

fn record_order_const(facts: &mut Facts, expr: Expr, order: Order, constant: i64) {
    match order {
        Order::Less => {
            if let Some(hi) = constant.checked_sub(1) {
                facts.add_int_bound(expr, None, Some(hi));
            }
        }
        Order::LessOrEqual => facts.add_int_bound(expr, None, Some(constant)),
        Order::Greater => {
            if let Some(lo) = constant.checked_add(1) {
                facts.add_int_bound(expr, Some(lo), None);
            }
        }
        Order::GreaterOrEqual => facts.add_int_bound(expr, Some(constant), None),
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
    expr: &'e Expr,
    polarity: Polarity,
    binds: &mut Vec<(usize, Option<&'e Expr>)>,
    facts: &mut Facts,
) {
    match expr {
        Expr::And(left, right) if polarity == Polarity::Positive => {
            extract_facts(left, Polarity::Positive, binds, facts);
            extract_facts(right, Polarity::Positive, binds, facts);
        }
        Expr::Or(left, right) if polarity == Polarity::Negative => {
            extract_facts(left, Polarity::Negative, binds, facts);
            extract_facts(right, Polarity::Negative, binds, facts);
        }
        Expr::Bind { slot, value, body } if polarity == Polarity::Positive => {
            binds.push((*slot, Some(value)));
            extract_facts(body, Polarity::Positive, binds, facts);
            binds.pop();
        }
        Expr::Apply(Op::Not, args) => {
            if let [inner] = args.as_slice() {
                extract_facts(inner, polarity.flip(), binds, facts);
            }
        }
        Expr::Apply(Op::Assert, args) if polarity == Polarity::Positive => {
            if let [inner] = args.as_slice() {
                extract_facts(inner, Polarity::Positive, binds, facts);
            }
        }
        Expr::Apply(Op::Order(order), args) => {
            let [left, right] = args.as_slice() else {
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
                && let Some(lhs) = norm(left, binds)
            {
                record_order_const(facts, lhs, order, constant);
            } else if let Some(constant) = const_int(left, binds)
                && let Some(rhs) = norm(right, binds)
                && let Some(swapped) = swap_order(order)
            {
                record_order_const(facts, rhs, swapped, constant);
            }
            if let (Some(lhs), Some(rhs)) = (norm(left, binds), norm(right, binds)) {
                match order {
                    Order::GreaterOrEqual => facts.diff_ge.push((lhs, rhs, 0)),
                    Order::Greater => facts.diff_ge.push((lhs, rhs, 1)),
                    Order::LessOrEqual => facts.diff_ge.push((rhs, lhs, 0)),
                    Order::Less => facts.diff_ge.push((rhs, lhs, 1)),
                    _ => {}
                }
            }
        }
        Expr::Apply(Op::Equal, args) if polarity == Polarity::Positive => {
            record_equal(args, binds, facts);
        }
        Expr::Apply(Op::Differ, args) if polarity == Polarity::Negative => {
            record_equal(args, binds, facts);
        }
        Expr::Apply(Op::Set(SetOp::Has), args) if polarity == Polarity::Positive => {
            record_set_has(args, binds, facts);
        }
        _ => {}
    }
}

fn record_set_has(args: &[Expr], binds: &[(usize, Option<&Expr>)], facts: &mut Facts) {
    let [set_expr, elem_expr] = args else {
        return;
    };
    let Some(elem) = norm(elem_expr, binds) else {
        return;
    };
    match set_expr {
        Expr::Apply(Op::Interval, bounds) => {
            if let [lo_expr, hi_expr] = bounds.as_slice() {
                let lo = const_int(lo_expr, binds);
                let hi = const_int(hi_expr, binds);
                if lo.is_some() || hi.is_some() {
                    facts.add_int_bound(elem, lo, hi);
                }
            }
        }
        Expr::Const(Value::Set(items)) if !items.is_empty() && items.len() <= MAX_ONE_OF => {
            let all_ints: Option<Vec<i64>> = items
                .iter()
                .map(|item| match item {
                    Value::Int(number) => Some(*number),
                    _ => None,
                })
                .collect();
            if let Some(numbers) = all_ints {
                if let (Some(&lo), Some(&hi)) = (numbers.iter().min(), numbers.iter().max()) {
                    facts.add_int_bound(elem, Some(lo), Some(hi));
                }
            } else {
                facts.in_set.push((elem, items.iter().cloned().collect()));
            }
        }
        _ => {}
    }
}

fn record_equal(args: &[Expr], binds: &[(usize, Option<&Expr>)], facts: &mut Facts) {
    let [left, right] = args else {
        return;
    };
    if let Some(constant) = const_int(right, binds)
        && let Some(lhs) = norm(left, binds)
    {
        facts.add_int_bound(lhs, Some(constant), Some(constant));
    } else if let Some(constant) = const_int(left, binds)
        && let Some(rhs) = norm(right, binds)
    {
        facts.add_int_bound(rhs, Some(constant), Some(constant));
    } else if let Expr::Const(value) = right
        && let Some(lhs) = norm(left, binds)
    {
        facts.in_set.push((lhs, vec![value.clone()]));
    } else if let Expr::Const(value) = left
        && let Some(rhs) = norm(right, binds)
    {
        facts.in_set.push((rhs, vec![value.clone()]));
    }
    if let (Some(lhs), Some(rhs)) = (norm(left, binds), norm(right, binds)) {
        facts.diff_ge.push((lhs.clone(), rhs.clone(), 0));
        facts.diff_ge.push((rhs, lhs, 0));
    }
}

struct Env<'e> {
    fields: &'e [Abs],
    locals: Vec<(usize, Abs)>,
    binds: Vec<(usize, Option<&'e Expr>)>,
    facts: Facts,
}

impl<'e> Env<'e> {
    fn refine(&self, expr: &Expr, value: Abs) -> Abs {
        if self.facts.is_empty() || matches!(value, Abs::Bottom) {
            return value;
        }
        let Some(key) = norm(expr, &self.binds) else {
            return value;
        };
        match value {
            Abs::Int { lo, hi } => {
                let (bound_lo, bound_hi) = self.facts.int_bound(&key);
                if bound_lo.is_some() || bound_hi.is_some() {
                    clamp_int(lo, hi, bound_lo, bound_hi)
                } else {
                    Abs::Int { lo, hi }
                }
            }
            Abs::Seq { item, max } => {
                let max = match (max, self.facts.seq_limit(&key)) {
                    (Some(have), Some(limit)) => Some(have.min(limit)),
                    (None, Some(limit)) => Some(limit),
                    (have, None) => have,
                };
                Abs::Seq { item, max }
            }
            Abs::Top => {
                let (bound_lo, bound_hi) = self.facts.int_bound(&key);
                if bound_lo.is_some() || bound_hi.is_some() {
                    return clamp_int(None, None, bound_lo, bound_hi);
                }
                if let Some(values) = self.facts.set_values(&key) {
                    return values
                        .iter()
                        .fold(Abs::Bottom, |acc, each| acc.join(&Abs::of_value(each)));
                }
                Abs::Top
            }
            other => other,
        }
    }

    fn eval(&mut self, expr: &'e Expr) -> Abs {
        let raw = match expr {
            Expr::Const(value) => Abs::of_value(value),
            Expr::Field(position) => self.fields.get(*position).cloned().unwrap_or(Abs::Top),
            Expr::Local(slot) => self
                .locals
                .iter()
                .rev()
                .find(|(bound, _)| bound == slot)
                .map_or(Abs::Top, |(_, value)| value.clone()),
            Expr::And(_, _) | Expr::Or(_, _) => Abs::Bool,
            Expr::Choose(test, yes, no) => {
                let mark = self.facts.mark();
                extract_facts(test, Polarity::Positive, &mut self.binds, &mut self.facts);
                let first = self.eval(yes);
                self.facts.rewind(mark);
                let mark = self.facts.mark();
                extract_facts(test, Polarity::Negative, &mut self.binds, &mut self.facts);
                let second = self.eval(no);
                self.facts.rewind(mark);
                first.join(&second)
            }
            Expr::Bind { slot, value, body } => {
                let bound = self.eval(value);
                self.locals.push((*slot, bound));
                self.binds.push((*slot, Some(value)));
                let result = self.eval(body);
                self.binds.pop();
                self.locals.pop();
                result
            }
            Expr::Record(fields) => self.eval_record(fields),
            Expr::Get(inner, name) => self.eval_get(inner, *name),
            Expr::With(base, changes) => self.eval_with(base, changes),
            Expr::SetOf(items) => self
                .eval_items(items)
                .map_or(Abs::Bottom, |e| Abs::Set(Box::new(e))),
            Expr::SeqOf(items) => self.eval_items(items).map_or(Abs::Bottom, |e| Abs::Seq {
                item: Box::new(e),
                max: Some(items.len()),
            }),
            Expr::MapOf(entries) => self.eval_map_of(entries),
            Expr::Sweep {
                sweep,
                shelf,
                source,
                ..
            } => match sweep {
                Sweep::Every | Sweep::Some => Abs::Bool,
                Sweep::Filter => match (shelf, self.eval(source)) {
                    (_, Abs::Bottom) => Abs::Bottom,
                    (Shelf::Set, set @ Abs::Set(_)) => set,
                    (Shelf::Seq, seq @ Abs::Seq { .. }) => seq,
                    _ => Abs::Top,
                },
                _ => Abs::Top,
            },
            Expr::Fold {
                shelf,
                source,
                start,
                total,
                item,
                body,
            } => self.eval_fold(*shelf, source, start, (*total, *item), body),
            Expr::Apply(op, args) => self.eval_apply(*op, args),
            _ => Abs::Top,
        };
        self.refine(expr, raw)
    }

    fn eval_record(&mut self, fields: &'e [(Sym, Expr)]) -> Abs {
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

    fn eval_get(&mut self, inner: &'e Expr, name: Sym) -> Abs {
        match self.eval(inner) {
            Abs::Bottom => Abs::Bottom,
            Abs::Record(fields) => fields
                .into_iter()
                .find(|(field, _)| *field == name)
                .map_or(Abs::Bottom, |(_, value)| value),
            Abs::OneOf(values) => values.into_iter().fold(Abs::Bottom, |acc, value| {
                if let Value::Record(fields) = value
                    && let Some((_, found)) = fields.iter().find(|(field, _)| *field == name)
                {
                    acc.join(&Abs::of_value(found))
                } else {
                    acc
                }
            }),
            _ => Abs::Top,
        }
    }

    fn eval_with(&mut self, base: &'e Expr, changes: &'e [(Sym, Expr)]) -> Abs {
        let base_val = self.eval(base);
        let mut updates = Vec::with_capacity(changes.len());
        for (name, inner) in changes {
            let value = self.eval(inner);
            if matches!(value, Abs::Bottom) {
                return Abs::Bottom;
            }
            updates.push((*name, value));
        }
        match base_val {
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

    fn eval_items(&mut self, items: &'e [Expr]) -> Option<Abs> {
        let mut elem = Abs::Bottom;
        for item in items {
            let value = self.eval(item);
            if matches!(value, Abs::Bottom) {
                return None;
            }
            elem = elem.join(&value);
        }
        Some(elem)
    }

    fn eval_map_of(&mut self, entries: &'e [(Expr, Expr)]) -> Abs {
        let mut key = Abs::Bottom;
        let mut val = Abs::Bottom;
        for (each_k, each_v) in entries {
            let k = self.eval(each_k);
            let v = self.eval(each_v);
            if matches!(k, Abs::Bottom) || matches!(v, Abs::Bottom) {
                return Abs::Bottom;
            }
            key = key.join(&k);
            val = val.join(&v);
        }
        Abs::Map {
            key: Box::new(key),
            value: Box::new(val),
        }
    }

    fn eval_fold(
        &mut self,
        kind: Shelf,
        source: &'e Expr,
        start: &'e Expr,
        (total_slot, item_slot): (usize, usize),
        body: &'e Expr,
    ) -> Abs {
        let src = self.eval(source);
        let init = self.eval(start);
        if matches!(src, Abs::Bottom) || matches!(init, Abs::Bottom) {
            return Abs::Bottom;
        }
        let elem = match (kind, src) {
            (Shelf::Set, Abs::Set(elem)) | (Shelf::Seq, Abs::Seq { item: elem, .. }) => *elem,
            _ => return Abs::Top,
        };
        if matches!(elem, Abs::Bottom) {
            return init;
        }
        let mut acc = init;
        for step in 0..FOLD_STEPS {
            self.locals.push((total_slot, acc.clone()));
            self.locals.push((item_slot, elem.clone()));
            self.binds.push((total_slot, None));
            self.binds.push((item_slot, None));
            let next = self.eval(body);
            self.binds.pop();
            self.binds.pop();
            self.locals.pop();
            self.locals.pop();
            let joined = acc.join(&next);
            if joined == acc {
                return acc;
            }
            acc = if step + 2 < FOLD_STEPS {
                joined
            } else {
                acc.widen(&joined)
            };
        }
        self.locals.push((total_slot, acc.clone()));
        self.locals.push((item_slot, elem));
        self.binds.push((total_slot, None));
        self.binds.push((item_slot, None));
        let check = self.eval(body);
        self.binds.pop();
        self.binds.pop();
        self.locals.pop();
        self.locals.pop();
        if check.subset_of(&acc) { acc } else { Abs::Top }
    }

    fn eval_apply(&mut self, op: Op, args: &'e [Expr]) -> Abs {
        match op {
            Op::Not | Op::Equal | Op::Differ | Op::Order(_) | Op::Assert => Abs::Bool,
            Op::SomeOf | Op::Unwrap | Op::Safe | Op::Fit(_) => {
                args.first().map_or(Abs::Top, |inner| self.eval(inner))
            }
            Op::Negate => match args.first().map(|inner| self.eval(inner)) {
                Some(Abs::Bottom) => Abs::Bottom,
                Some(Abs::Int { lo, hi }) => Abs::Int {
                    lo: hi.and_then(i64::checked_neg),
                    hi: lo.and_then(i64::checked_neg),
                },
                _ => Abs::Top,
            },
            Op::Math(math) => self.eval_math(math, args),
            Op::Power => Abs::Int { lo: None, hi: None },
            Op::Interval => {
                let [left, right] = args else {
                    return Abs::Top;
                };
                match (self.eval(left), self.eval(right)) {
                    (Abs::Bottom, _) | (_, Abs::Bottom) => Abs::Bottom,
                    (Abs::Int { lo, .. }, Abs::Int { hi, .. }) => {
                        Abs::Set(Box::new(Abs::Int { lo, hi }))
                    }
                    _ => Abs::Set(Box::new(Abs::Top)),
                }
            }
            Op::Ascending => {
                let [left, right] = args else {
                    return Abs::Top;
                };
                match (self.eval(left), self.eval(right)) {
                    (Abs::Bottom, _) | (_, Abs::Bottom) => Abs::Bottom,
                    (Abs::Int { lo: Some(l1), .. }, Abs::Int { hi: Some(h2), .. }) => {
                        let max = h2
                            .checked_sub(l1)
                            .map(|diff| diff.max(0))
                            .and_then(|diff| usize::try_from(diff).ok());
                        Abs::Seq {
                            item: Box::new(Abs::Int {
                                lo: Some(l1),
                                hi: h2.checked_sub(1),
                            }),
                            max,
                        }
                    }
                    _ => Abs::Top,
                }
            }
            Op::InTlcOrder => match args.first().map(|inner| self.eval(inner)) {
                Some(Abs::Bottom) => Abs::Bottom,
                Some(Abs::Set(elem)) => Abs::Seq {
                    item: elem,
                    max: None,
                },
                _ => Abs::Top,
            },
            Op::Set(set_op) => self.eval_set(set_op, args),
            Op::Map(map_op) => self.eval_map(map_op, args),
            Op::Seq(seq_op) => self.eval_seq(seq_op, args),
            _ => Abs::Top,
        }
    }

    fn eval_math(&mut self, math: Math, args: &'e [Expr]) -> Abs {
        let [left_expr, right_expr] = args else {
            return Abs::Top;
        };
        let left = self.eval(left_expr);
        let right = self.eval(right_expr);
        if matches!(left, Abs::Bottom) || matches!(right, Abs::Bottom) {
            return Abs::Bottom;
        }
        let (Abs::Int { lo: l1, hi: h1 }, Abs::Int { lo: l2, hi: h2 }) = (left, right) else {
            return Abs::Top;
        };
        match math {
            Math::Add => Abs::Int {
                lo: l1.zip(l2).and_then(|(a, b)| a.checked_add(b)),
                hi: h1.zip(h2).and_then(|(a, b)| a.checked_add(b)),
            },
            Math::Subtract => {
                let lo = l1.zip(h2).and_then(|(a, b)| a.checked_sub(b));
                let hi = h1.zip(l2).and_then(|(a, b)| a.checked_sub(b));
                let guard_lo = if self.facts.diff_ge.is_empty() {
                    None
                } else {
                    norm(left_expr, &self.binds)
                        .zip(norm(right_expr, &self.binds))
                        .and_then(|(a, b)| self.facts.diff_lower(&a, &b))
                };
                clamp_int(lo, hi, guard_lo, None)
            }
            Math::Multiply => {
                if let (Some(a), Some(b), Some(c), Some(d)) = (l1, h1, l2, h2) {
                    let products = [
                        a.checked_mul(c),
                        a.checked_mul(d),
                        b.checked_mul(c),
                        b.checked_mul(d),
                    ];
                    if products.iter().all(Option::is_some) {
                        let lo = products.into_iter().flatten().min();
                        let hi = products.into_iter().flatten().max();
                        return Abs::Int { lo, hi };
                    }
                }
                Abs::Int { lo: None, hi: None }
            }
            Math::Remainder => {
                if let (Some(lb), Some(hb)) = (l2, h2)
                    && lb >= 1
                {
                    Abs::Int {
                        lo: Some(0),
                        hi: hb.checked_sub(1),
                    }
                } else {
                    Abs::Int { lo: None, hi: None }
                }
            }
            Math::Divide => {
                if let (Some(la), Some(lb)) = (l1, l2)
                    && la >= 0
                    && lb >= 1
                {
                    let lo = h2.map(|hb| la / hb);
                    let hi = h1.map(|ha| ha / lb);
                    Abs::Int { lo, hi }
                } else {
                    Abs::Int { lo: None, hi: None }
                }
            }
            _ => Abs::Int { lo: None, hi: None },
        }
    }

    fn eval_set(&mut self, op: SetOp, args: &'e [Expr]) -> Abs {
        match (op, args) {
            (SetOp::Has | SetOp::IsSubset, _) => Abs::Bool,
            (SetOp::Size, _) => Abs::Int {
                lo: Some(0),
                hi: None,
            },
            (SetOp::Add, [set_expr, item_expr]) => {
                let set = self.eval(set_expr);
                let item = self.eval(item_expr);
                if matches!(set, Abs::Bottom) || matches!(item, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match set {
                    Abs::Set(elem) => Abs::Set(Box::new(elem.join(&item))),
                    _ => Abs::Top,
                }
            }
            (SetOp::Delete | SetOp::Subtract, [set_expr, ..]) => self.eval(set_expr),
            (SetOp::Union, [left, right]) => {
                let first = self.eval(left);
                let second = self.eval(right);
                if matches!(first, Abs::Bottom) || matches!(second, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match (first, second) {
                    (Abs::Set(a), Abs::Set(b)) => Abs::Set(Box::new(a.join(&b))),
                    _ => Abs::Top,
                }
            }
            (SetOp::Intersect, [left, right]) => {
                let first = self.eval(left);
                let second = self.eval(right);
                if matches!(first, Abs::Bottom) || matches!(second, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match (first, second) {
                    (Abs::Set(a), Abs::Set(_)) => Abs::Set(a),
                    _ => Abs::Top,
                }
            }
            _ => Abs::Top,
        }
    }

    fn eval_map(&mut self, op: MapOp, args: &'e [Expr]) -> Abs {
        match (op, args) {
            (MapOp::Has, _) => Abs::Bool,
            (MapOp::Size, _) => Abs::Int {
                lo: Some(0),
                hi: None,
            },
            (MapOp::Keys, [map_expr]) => match self.eval(map_expr) {
                Abs::Bottom => Abs::Bottom,
                Abs::Map { key, .. } => Abs::Set(key),
                _ => Abs::Top,
            },
            (MapOp::MustGet, [map_expr, key_expr]) => {
                let map = self.eval(map_expr);
                let key = self.eval(key_expr);
                if matches!(map, Abs::Bottom) || matches!(key, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match map {
                    Abs::Map { value, .. } => *value,
                    _ => Abs::Top,
                }
            }
            (MapOp::Set | MapOp::Replace | MapOp::Once, [map_expr, key_expr, val_expr]) => {
                let map = self.eval(map_expr);
                let key = self.eval(key_expr);
                let val = self.eval(val_expr);
                if matches!(map, Abs::Bottom)
                    || matches!(key, Abs::Bottom)
                    || matches!(val, Abs::Bottom)
                {
                    return Abs::Bottom;
                }
                match map {
                    Abs::Map {
                        key: keys,
                        value: values,
                    } => Abs::Map {
                        key: Box::new(keys.join(&key)),
                        value: Box::new(values.join(&val)),
                    },
                    _ => Abs::Top,
                }
            }
            (MapOp::Delete, [map_expr, key_expr]) => {
                let map = self.eval(map_expr);
                let key = self.eval(key_expr);
                if matches!(map, Abs::Bottom) || matches!(key, Abs::Bottom) {
                    return Abs::Bottom;
                }
                map
            }
            _ => Abs::Top,
        }
    }

    fn eval_seq(&mut self, op: SeqOp, args: &'e [Expr]) -> Abs {
        match (op, args) {
            (SeqOp::Includes, _) => Abs::Bool,
            (SeqOp::Size, [seq_expr]) => match self.eval(seq_expr) {
                Abs::Bottom => Abs::Bottom,
                Abs::Seq { max, .. } => Abs::Int {
                    lo: Some(0),
                    hi: max.and_then(|limit| i64::try_from(limit).ok()),
                },
                _ => Abs::Int {
                    lo: Some(0),
                    hi: None,
                },
            },
            (SeqOp::Head, [seq_expr]) => match self.eval(seq_expr) {
                Abs::Bottom => Abs::Bottom,
                Abs::Seq { item, .. } => *item,
                _ => Abs::Top,
            },
            (SeqOp::Nth, [seq_expr, index_expr]) => {
                let seq = self.eval(seq_expr);
                let index = self.eval(index_expr);
                if matches!(seq, Abs::Bottom) || matches!(index, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match seq {
                    Abs::Seq { item, .. } => *item,
                    _ => Abs::Top,
                }
            }
            (SeqOp::Push, [seq_expr, item_expr]) => {
                let seq = self.eval(seq_expr);
                let item = self.eval(item_expr);
                if matches!(seq, Abs::Bottom) || matches!(item, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match seq {
                    Abs::Seq { item: items, max } => Abs::Seq {
                        item: Box::new(items.join(&item)),
                        max: max.and_then(|limit| limit.checked_add(1)),
                    },
                    _ => Abs::Top,
                }
            }
            (SeqOp::Tail | SeqOp::Shift | SeqOp::Pop, [seq_expr]) => match self.eval(seq_expr) {
                Abs::Bottom => Abs::Bottom,
                Abs::Seq { item, max } => Abs::Seq {
                    item,
                    max: max.map(|limit| limit.saturating_sub(1)),
                },
                _ => Abs::Top,
            },
            (SeqOp::Slice, [seq_expr, ..]) => self.eval(seq_expr),
            (SeqOp::ReplaceAt, [seq_expr, index_expr, val_expr]) => {
                let seq = self.eval(seq_expr);
                let index = self.eval(index_expr);
                let val = self.eval(val_expr);
                if matches!(seq, Abs::Bottom)
                    || matches!(index, Abs::Bottom)
                    || matches!(val, Abs::Bottom)
                {
                    return Abs::Bottom;
                }
                match seq {
                    Abs::Seq { item, max } => Abs::Seq {
                        item: Box::new(item.join(&val)),
                        max,
                    },
                    _ => Abs::Top,
                }
            }
            (SeqOp::Concat, [left, right]) => {
                let first = self.eval(left);
                let second = self.eval(right);
                if matches!(first, Abs::Bottom) || matches!(second, Abs::Bottom) {
                    return Abs::Bottom;
                }
                match (first, second) {
                    (Abs::Seq { item: i1, max: m1 }, Abs::Seq { item: i2, max: m2 }) => Abs::Seq {
                        item: Box::new(i1.join(&i2)),
                        max: m1.zip(m2).and_then(|(a, b)| a.checked_add(b)),
                    },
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
    picks: &HashMap<(usize, usize), &Expr>,
) -> Vec<Abs> {
    let mut produced = seed.to_vec();
    for (action_idx, action) in actions.iter().enumerate() {
        let mut env = Env {
            fields: current,
            locals: Vec::with_capacity(action.inputs.len()),
            binds: Vec::new(),
            facts: Facts::default(),
        };
        for (input_idx, input) in action.inputs.iter().enumerate() {
            let value = if let Some(from) = picks.get(&(action_idx, input_idx)) {
                match env.eval(from) {
                    Abs::Bottom => Abs::Bottom,
                    Abs::Set(elem) => *elem,
                    _ => Abs::Top,
                }
            } else if !input.values.is_empty() {
                input
                    .values
                    .iter()
                    .fold(Abs::Bottom, |acc, each| acc.join(&Abs::of_value(each)))
            } else {
                Abs::of_domain(&input.domain)
            };
            env.locals.push((input.slot, value));
        }
        extract_facts(
            action.guard.expr(),
            Polarity::Positive,
            &mut env.binds,
            &mut env.facts,
        );
        for (field_idx, update) in action.updates.iter().enumerate() {
            let Some(code) = update else {
                continue;
            };
            let value = env.eval(code.expr());
            if let Some(slot) = produced.get_mut(field_idx) {
                *slot = slot.join(&value);
            }
        }
    }
    produced
}

fn is_post_fixpoint(produced: &[Abs], candidate: &[Abs]) -> bool {
    produced
        .iter()
        .zip(candidate)
        .all(|(next, bound)| next.subset_of(bound))
}

pub(crate) fn infer(
    initial: &[Domain],
    starts: &[Vec<Value>],
    actions: &[Action],
    picks: &[Pick],
) -> Vec<Domain> {
    if initial.is_empty() || starts.is_empty() {
        return initial.to_vec();
    }
    let pick_map: HashMap<(usize, usize), &Expr> = picks
        .iter()
        .filter(|pick| pick.script.is_none())
        .map(|pick| ((pick.action, pick.input), pick.from.expr()))
        .collect();
    let mut seed = vec![Abs::Bottom; initial.len()];
    for state in starts {
        for (slot, value) in seed.iter_mut().zip(state) {
            *slot = slot.join(&Abs::of_value(value));
        }
    }
    let mut current = seed.clone();
    let mut converged = false;
    for step in 0..(DIRECT_STEPS + WIDEN_STEPS) {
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
                .map(|(old, new)| old.widen(new))
                .collect()
        };
    }
    if !converged {
        return initial.to_vec();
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
        return initial.to_vec();
    }
    initial
        .iter()
        .zip(&current)
        .enumerate()
        .map(|(position, (base, inferred))| {
            if *base != Domain::Any {
                return base.clone();
            }
            let Some(domain) = inferred.to_domain() else {
                return Domain::Any;
            };
            if starts
                .iter()
                .all(|state| state.get(position).is_some_and(|v| domain.contains(v)))
            {
                domain
            } else {
                Domain::Any
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::infer;
    use crate::code;
    use earnest_ir::{Action, Expr, Input, Layout, MapOp, Math, Op, Order, Pick, SeqOp, SetOp};
    use earnest_value::{Domain, Symbols, Value};
    use std::collections::{BTreeMap, BTreeSet};

    fn action(inputs: Vec<Input>, guard: Expr, updates: Vec<Option<Expr>>) -> Action {
        Action {
            id: "act".to_owned(),
            label: "act".to_owned(),
            line: 1,
            inputs,
            guard: code(guard),
            updates: updates.into_iter().map(|expr| expr.map(code)).collect(),
            slots: 8,
        }
    }

    fn shelves_order(
        items: &[Value],
        item_sym: earnest_value::Sym,
        qty_sym: earnest_value::Sym,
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
                    domain: Domain::Int { lo: 1, hi: 2 },
                    values: vec![Value::Int(1), Value::Int(2)],
                },
            ],
            Expr::Apply(
                Op::Order(Order::Less),
                vec![
                    Expr::Apply(Op::Seq(SeqOp::Size), vec![Expr::Field(1)]),
                    Expr::Const(Value::Int(3)),
                ],
            ),
            vec![
                None,
                Some(Expr::Apply(
                    Op::Seq(SeqOp::Push),
                    vec![
                        Expr::Field(1),
                        Expr::Record(vec![(item_sym, Expr::Local(0)), (qty_sym, Expr::Local(1))]),
                    ],
                )),
                None,
                None,
            ],
        )
    }

    fn shelves_ship(item_sym: earnest_value::Sym, qty_sym: earnest_value::Sym) -> Action {
        let head = Expr::Apply(Op::Seq(SeqOp::Head), vec![Expr::Field(1)]);
        let stock_of_o = Expr::Apply(
            Op::Map(MapOp::MustGet),
            vec![
                Expr::Field(0),
                Expr::Get(Box::new(Expr::Local(2)), item_sym),
            ],
        );
        let qty_of_o = Expr::Get(Box::new(Expr::Local(2)), qty_sym);
        action(
            Vec::new(),
            Expr::And(
                Box::new(Expr::Apply(
                    Op::Order(Order::Greater),
                    vec![
                        Expr::Apply(Op::Seq(SeqOp::Size), vec![Expr::Field(1)]),
                        Expr::Const(Value::Int(0)),
                    ],
                )),
                Box::new(Expr::Bind {
                    slot: 2,
                    value: Box::new(head.clone()),
                    body: Box::new(Expr::Apply(
                        Op::Order(Order::GreaterOrEqual),
                        vec![stock_of_o.clone(), qty_of_o.clone()],
                    )),
                }),
            ),
            vec![
                Some(Expr::Bind {
                    slot: 2,
                    value: Box::new(head),
                    body: Box::new(Expr::Apply(
                        Op::Map(MapOp::Set),
                        vec![
                            Expr::Field(0),
                            Expr::Get(Box::new(Expr::Local(2)), item_sym),
                            Expr::Apply(Op::Math(Math::Subtract), vec![stock_of_o, qty_of_o]),
                        ],
                    )),
                }),
                Some(Expr::Apply(Op::Seq(SeqOp::Tail), vec![Expr::Field(1)])),
                Some(Expr::Apply(
                    Op::Set(SetOp::Union),
                    vec![
                        Expr::Field(2),
                        Expr::SetOf(vec![Expr::Apply(
                            Op::Math(Math::Remainder),
                            vec![Expr::Field(3), Expr::Const(Value::Int(8))],
                        )]),
                    ],
                )),
                Some(Expr::Apply(
                    Op::Math(Math::Remainder),
                    vec![
                        Expr::Apply(
                            Op::Math(Math::Add),
                            vec![Expr::Field(3), Expr::Const(Value::Int(1))],
                        ),
                        Expr::Const(Value::Int(8)),
                    ],
                )),
            ],
        )
    }

    fn shelves_restock(items: &[Value]) -> Action {
        let stock_of_i = Expr::Apply(
            Op::Map(MapOp::MustGet),
            vec![Expr::Field(0), Expr::Local(0)],
        );
        action(
            vec![Input {
                name: "i".to_owned(),
                slot: 0,
                domain: Domain::OneOf(items.to_vec()),
                values: items.to_vec(),
            }],
            Expr::Apply(
                Op::Order(Order::Less),
                vec![stock_of_i.clone(), Expr::Const(Value::Int(6))],
            ),
            vec![
                Some(Expr::Apply(
                    Op::Map(MapOp::Set),
                    vec![
                        Expr::Field(0),
                        Expr::Local(0),
                        Expr::Apply(
                            Op::Math(Math::Add),
                            vec![stock_of_i, Expr::Const(Value::Int(1))],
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
        let a = Value::Str(symbols.intern("a"));
        let b = Value::Str(symbols.intern("b"));
        let c = Value::Str(symbols.intern("c"));
        let item_sym = symbols.intern("item");
        let qty_sym = symbols.intern("qty");

        let mut init_stock = BTreeMap::new();
        init_stock.insert(a.clone(), Value::Int(6));
        init_stock.insert(b.clone(), Value::Int(6));
        init_stock.insert(c.clone(), Value::Int(6));
        let starts = vec![vec![
            Value::map(init_stock),
            Value::seq(Vec::new()),
            Value::set(BTreeSet::new()),
            Value::Int(0),
        ]];
        let items = vec![a, b, c];
        let domains = infer(
            &[Domain::Any, Domain::Any, Domain::Any, Domain::Any],
            &starts,
            &[
                shelves_order(&items, item_sym, qty_sym),
                shelves_ship(item_sym, qty_sym),
                shelves_restock(&items),
            ],
            &[],
        );
        assert_eq!(
            domains[0],
            Domain::Map(
                Box::new(Domain::OneOf(items.clone())),
                Box::new(Domain::Int { lo: 0, hi: 6 }),
            ),
            "stock is a map from a, b, c to 0..=6"
        );
        assert_eq!(
            domains[1],
            Domain::Seq {
                item: Box::new(Domain::Record(vec![
                    (item_sym, Domain::OneOf(items)),
                    (qty_sym, Domain::Int { lo: 1, hi: 2 }),
                ])),
                max: 3,
            },
            "queue holds up to 3 orders"
        );
        assert_eq!(
            domains[2],
            Domain::Set(Box::new(Domain::Int { lo: 0, hi: 7 })),
            "shipped holds ticks 0..=7"
        );
        assert_eq!(domains[3], Domain::Int { lo: 0, hi: 7 }, "tick is 0..=7");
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
            Expr::Apply(
                Op::Order(Order::Less),
                vec![Expr::Field(0), Expr::Const(Value::Int(100))],
            ),
            vec![Some(Expr::Apply(
                Op::Math(Math::Add),
                vec![Expr::Field(0), Expr::Const(Value::Int(1))],
            ))],
        );
        let domains = infer(&[Domain::Any], &starts, &[step], &[]);
        assert_eq!(
            domains,
            [Domain::Int { lo: 0, hi: 100 }],
            "narrowing recovers 0..=100 after widening"
        );
    }

    #[test]
    fn an_unguarded_counter_and_overflow_stay_any() {
        let starts = vec![vec![Value::Int(0), Value::Int(i64::MAX)]];
        let step = action(
            Vec::new(),
            Expr::Const(Value::Bool(true)),
            vec![
                Some(Expr::Apply(
                    Op::Math(Math::Add),
                    vec![Expr::Field(0), Expr::Const(Value::Int(1))],
                )),
                Some(Expr::Apply(
                    Op::Math(Math::Add),
                    vec![Expr::Field(1), Expr::Const(Value::Int(1))],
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
            Expr::Const(Value::Bool(true)),
            vec![None, Some(Expr::Local(0))],
        );
        let picks = vec![Pick {
            script: None,
            action: 0,
            input: 0,
            from: code(Expr::Field(0)),
        }];
        let domains = infer(&[Domain::Any, Domain::Any], &starts, &[step], &picks);
        assert_eq!(
            domains[1],
            Domain::Int { lo: 0, hi: 3 },
            "picking from a set of 1..=3 bounds the written field to 0..=3"
        );
    }
}
