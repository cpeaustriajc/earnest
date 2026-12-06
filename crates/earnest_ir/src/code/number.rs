use super::chain::Chain;
use super::prepared_value::PreparedValue;
use super::shared::Shared;
use crate::eval::{OWN_SLOT, arithmetic, is_safe, wrong_or_null};
use crate::{Expression, Fault, Frame, Math, Operator};
use earnest_value::{IntType, Value};

#[derive(Clone, Copy, Debug)]
pub(super) enum Stop {
    Fault(Fault),
    Kind(Fault),
}

impl Stop {
    pub(super) fn fault(self) -> Fault {
        match self {
            Self::Fault(fault) | Self::Kind(fault) => fault,
        }
    }
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Bound {
    Any,
    Safe,
    Fit(IntType),
}

impl Bound {
    pub(super) fn check(self, number: i64) -> Result<i64, Fault> {
        match self {
            Self::Any => Ok(number),
            Self::Safe if is_safe(number) => Ok(number),
            Self::Safe => Err(Fault::Overflow),
            Self::Fit(value_type) if value_type.holds(number) => Ok(number),
            Self::Fit(value_type) => Err(Fault::Outside(value_type)),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Operand {
    Int(i64),
    Field(usize),
    Local(usize),
    Number(Box<Number>),
}

#[derive(Clone, Debug)]
pub(super) enum Number {
    Math {
        math: Math,
        bound: Bound,
        left: Operand,
        right: Operand,
    },
    FieldMath {
        math: Math,
        bound: Bound,
        field: usize,
        number: i64,
    },
    Bounded(Bound, Operand),
    Negate(Operand),
    Value(Box<PreparedValue>),
    Chain(Box<(Chain, Self)>),
}

impl Operand {
    pub(super) fn of(expression: &Expression, shared: &Shared) -> Self {
        match expression {
            Expression::Const(Value::Int(number)) => Self::Int(*number),
            Expression::Field(index) => Self::Field(*index),
            Expression::Local(slot) if slot & OWN_SLOT != 0 => {
                Self::Number(Box::new(Number::of(expression, shared)))
            }
            Expression::Local(slot) => Self::Local(*slot),
            _ => Self::Number(Box::new(Number::of(expression, shared))),
        }
    }

    #[inline]
    pub(super) fn get(&self, frame: &mut Frame<'_>) -> Result<i64, Stop> {
        match self {
            Self::Int(number) => Ok(*number),
            Self::Field(index) => int_at(frame.state, *index),
            Self::Local(slot) => int_at(&frame.locals, *slot),
            Self::Number(number) => number.eval(frame),
        }
    }
}

pub(super) fn int_at(values: &[Value], at: usize) -> Result<i64, Stop> {
    match values.get(at) {
        Some(Value::Int(number)) => Ok(*number),
        Some(other) => Err(Stop::Kind(wrong_or_null(other))),
        None => Err(Stop::Fault(Fault::WrongKind)),
    }
}

pub(super) fn pair(
    left: &Operand,
    right: &Operand,
    frame: &mut Frame<'_>,
) -> Result<(i64, i64), Fault> {
    let first = left.get(frame);
    if let Err(Stop::Fault(fault)) = first {
        return Err(fault);
    }
    let second = right.get(frame);
    match (first, second) {
        (Ok(first), Ok(second)) => Ok((first, second)),
        (_, Err(Stop::Fault(fault))) => Err(fault),
        (Err(stop), _) | (_, Err(stop)) => Err(stop.fault()),
    }
}

impl Number {
    fn of(expression: &Expression, shared: &Shared) -> Self {
        Self::shaped(expression, shared)
            .unwrap_or_else(|| Self::Value(Box::new(PreparedValue::of(expression, shared))))
    }

    pub(super) fn shaped(expression: &Expression, shared: &Shared) -> Option<Self> {
        let tree = Self::tree(expression, shared)?;
        if matches!(tree, Self::FieldMath { .. }) {
            return Some(tree);
        }
        Some(match Chain::of(expression) {
            Some(chain) => Self::Chain(Box::new((chain, tree))),
            None => tree,
        })
    }

    fn tree(expression: &Expression, shared: &Shared) -> Option<Self> {
        let Expression::Apply(operator, arguments) = expression else {
            return None;
        };
        Some(match (operator, arguments.as_slice()) {
            (
                Operator::Math(math),
                [
                    Expression::Field(field),
                    Expression::Const(Value::Int(number)),
                ],
            ) => Self::FieldMath {
                math: *math,
                bound: Bound::Any,
                field: *field,
                number: *number,
            },
            (Operator::Math(math), [left, right]) => Self::Math {
                math: *math,
                bound: Bound::Any,
                left: Operand::of(left, shared),
                right: Operand::of(right, shared),
            },
            (Operator::Safe, [inner]) => Self::bounded(Bound::Safe, inner, shared),
            (Operator::Fit(value_type), [inner]) => {
                Self::bounded(Bound::Fit(*value_type), inner, shared)
            }
            (Operator::Negate, [inner]) => Self::Negate(Operand::of(inner, shared)),
            _ => return None,
        })
    }

    fn bounded(bound: Bound, inner: &Expression, shared: &Shared) -> Self {
        match Self::tree(inner, shared) {
            Some(Self::Math {
                math,
                bound: Bound::Any,
                left,
                right,
            }) => Self::Math {
                math,
                bound,
                left,
                right,
            },
            Some(Self::FieldMath {
                math,
                bound: Bound::Any,
                field,
                number,
            }) => Self::FieldMath {
                math,
                bound,
                field,
                number,
            },
            Some(other) => Self::Bounded(bound, Operand::Number(Box::new(other))),
            None => Self::Bounded(bound, Operand::of(inner, shared)),
        }
    }

    #[inline]
    pub(super) fn eval(&self, frame: &mut Frame<'_>) -> Result<i64, Stop> {
        match self {
            Self::FieldMath {
                math,
                bound,
                field,
                number,
            } => {
                let first = int_at(frame.state, *field).map_err(Stop::fault)?;
                let answer = arithmetic(*math, first, *number);
                frame.note(&answer);
                Ok(bound.check(answer?)?)
            }
            _ => self.rest(frame),
        }
    }

    #[inline(never)]
    pub(super) fn rest(&self, frame: &mut Frame<'_>) -> Result<i64, Stop> {
        match self {
            Self::Math {
                math,
                bound,
                left,
                right,
            } => {
                let (first, second) = pair(left, right, frame)?;
                let answer = arithmetic(*math, first, second);
                frame.note(&answer);
                Ok(bound.check(answer?)?)
            }
            Self::FieldMath { .. } => self.eval(frame),
            Self::Chain(chained) => match chained.0.run(frame) {
                Some(number) => Ok(number),
                None => chained.1.rest(frame),
            },
            Self::Bounded(bound, inner) => {
                let number = inner.get(frame).map_err(Stop::fault)?;
                Ok(bound.check(number)?)
            }
            Self::Negate(inner) => {
                let number = inner.get(frame).map_err(Stop::fault)?;
                number.checked_neg().ok_or(Stop::Fault(Fault::Overflow))
            }
            Self::Value(inner) => match inner.eval(frame)? {
                Value::Int(number) => Ok(number),
                other => Err(Stop::Kind(wrong_or_null(&other))),
            },
        }
    }
}
