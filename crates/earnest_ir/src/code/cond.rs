use super::number::{Operand, Stop, int_at, pair};
use super::prepared_value::{Binding, Place, PreparedValue};
use super::shared::Shared;
use crate::eval::{as_bool, compare};
use crate::{Expression, Fault, Frame, Operator, Order};
use earnest_value::Value;
use std::mem::{Discriminant, discriminant};

#[derive(Clone, Copy, Debug)]
pub(super) enum Wanted {
    Equal,
    Different,
}

impl Wanted {
    fn judge<T: PartialEq + ?Sized>(self, first: &T, second: &T) -> bool {
        match self {
            Self::Equal => first == second,
            Self::Different => first != second,
        }
    }

    fn compares(self, found: &Value, constant: &Value) -> bool {
        match self {
            Self::Equal => is(found, constant),
            Self::Different => !is(found, constant),
        }
    }

    fn of_other_kinds(self) -> bool {
        matches!(self, Self::Different)
    }
}

#[derive(Clone, Debug)]
pub(super) enum Cond {
    Const(bool),
    Order {
        order: Order,
        left: Operand,
        right: Operand,
    },
    FieldOrder {
        order: Order,
        field: usize,
        number: i64,
    },
    Is {
        operand: Operand,
        number: i64,
        wanted: Wanted,
    },
    Matches {
        place: Place,
        value: Value,
        wanted: Wanted,
    },
    Alike(Box<(Place, Place)>, Wanted),
    Same(Box<(PreparedValue, PreparedValue)>, Wanted),
    Read(Place),
    Not(Box<Self>),
    All(Box<[Self]>),
    Any(Box<[Self]>),
    Choose(Box<(Self, Self, Self)>),
    Bind(Box<Binding<Self>>),
    Value(Box<PreparedValue>),
}

impl Cond {
    pub(super) fn of(expression: &Expression, shared: &Shared) -> Self {
        if let Some(cond) = Self::shaped(expression, shared) {
            return cond;
        }
        match expression {
            Expression::Const(Value::Bool(flag)) => Self::Const(*flag),
            Expression::Choose(test, yes, no) => Self::Choose(Box::new((
                Self::of(test, shared),
                Self::of(yes, shared),
                Self::of(no, shared),
            ))),
            _ => match Place::of(expression) {
                Some(place) => Self::Read(place),
                None => Self::Value(Box::new(PreparedValue::of(expression, shared))),
            },
        }
    }

    pub(super) fn shaped(expression: &Expression, shared: &Shared) -> Option<Self> {
        match expression {
            Expression::And(..) => Some(Self::All(joined_parts(expression, shared))),
            Expression::Or(..) => Some(Self::Any(joined_parts(expression, shared))),
            Expression::Bind { slot, value, body } => {
                let binding = Binding::of(*slot, value, Self::of(body, shared), shared);
                Some(Self::Bind(Box::new(binding)))
            }
            Expression::Apply(operator, arguments) => match (operator, arguments.as_slice()) {
                (
                    Operator::Order(order),
                    [
                        Expression::Field(field),
                        Expression::Const(Value::Int(number)),
                    ],
                ) => Some(Self::FieldOrder {
                    order: *order,
                    field: *field,
                    number: *number,
                }),
                (Operator::Order(order), [left, right]) => Some(Self::Order {
                    order: *order,
                    left: Operand::of(left, shared),
                    right: Operand::of(right, shared),
                }),
                (Operator::Equal, [left, right]) => {
                    Some(Self::equality(left, right, Wanted::Equal, shared))
                }
                (Operator::Differ, [left, right]) => {
                    Some(Self::equality(left, right, Wanted::Different, shared))
                }
                (Operator::Not, [inner]) => Some(Self::Not(Box::new(Self::of(inner, shared)))),
                _ => None,
            },
            _ => None,
        }
    }

    fn equality(left: &Expression, right: &Expression, wanted: Wanted, shared: &Shared) -> Self {
        if let (other, Expression::Const(Value::Int(number)))
        | (Expression::Const(Value::Int(number)), other) = (left, right)
        {
            return Self::Is {
                operand: Operand::of(other, shared),
                number: *number,
                wanted,
            };
        }
        match (
            Place::of(left),
            Place::of(right),
            left.plain(),
            right.plain(),
        ) {
            (Some(place), None, _, Expression::Const(value))
            | (None, Some(place), Expression::Const(value), _) => Self::Matches {
                place,
                value: value.clone(),
                wanted,
            },
            (Some(first), Some(second), _, _) => Self::Alike(Box::new((first, second)), wanted),
            _ => Self::Same(
                Box::new((
                    PreparedValue::of(left, shared),
                    PreparedValue::of(right, shared),
                )),
                wanted,
            ),
        }
    }

    #[inline]
    pub(super) fn eval(&self, frame: &mut Frame<'_>) -> Result<bool, Fault> {
        match self {
            Self::FieldOrder {
                order,
                field,
                number,
            } => Ok(compare(
                *order,
                int_at(frame.state, *field).map_err(Stop::fault)?,
                *number,
            )),
            Self::All(parts) => {
                for part in parts {
                    if !part.leaf(frame)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => self.leaf(frame),
        }
    }

    #[inline]
    fn leaf(&self, frame: &mut Frame<'_>) -> Result<bool, Fault> {
        match self {
            Self::FieldOrder {
                order,
                field,
                number,
            } => Ok(compare(
                *order,
                int_at(frame.state, *field).map_err(Stop::fault)?,
                *number,
            )),
            Self::Const(flag) => Ok(*flag),
            Self::Matches {
                place,
                value,
                wanted,
            } => Ok(wanted.compares(place.find(frame)?, value)),
            _ => self.rest(frame),
        }
    }

    #[inline(never)]
    fn rest(&self, frame: &mut Frame<'_>) -> Result<bool, Fault> {
        match self {
            Self::Order { order, left, right } => {
                let (first, second) = pair(left, right, frame)?;
                Ok(compare(*order, first, second))
            }
            Self::Is {
                operand,
                number,
                wanted,
            } => match operand.get(frame) {
                Ok(found) => Ok(wanted.judge(&found, number)),
                Err(Stop::Kind(_)) => Ok(wanted.of_other_kinds()),
                Err(Stop::Fault(fault)) => Err(fault),
            },
            Self::Alike(places, wanted) => {
                let first = places.0.find(frame)?;
                let second = places.1.find(frame)?;
                Ok(wanted.judge(first, second))
            }
            Self::Same(sides, wanted) => {
                let first = sides.0.eval(frame)?;
                let second = sides.1.eval(frame)?;
                Ok(wanted.judge(&first, &second))
            }
            Self::Read(place) => as_bool(place.find(frame)?),
            Self::Not(inner) => Ok(!inner.eval(frame)?),
            Self::FieldOrder { .. } | Self::Matches { .. } | Self::All(_) | Self::Const(_) => {
                self.eval(frame)
            }
            Self::Any(parts) => {
                for part in parts {
                    if part.eval(frame)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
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
            Self::Value(inner) => as_bool(&inner.eval(frame)?),
        }
    }
}

fn is(found: &Value, constant: &Value) -> bool {
    match constant {
        Value::Null => matches!(found, Value::Null),
        Value::Str(name) => matches!(found, Value::Str(other) if other == name),
        Value::Bool(flag) => matches!(found, Value::Bool(other) if other == flag),
        _ => found == constant,
    }
}

fn joined_parts(expression: &Expression, shared: &Shared) -> Box<[Cond]> {
    let mut parts = Vec::new();
    gather_joined(expression, discriminant(expression), &mut parts, shared);
    parts.into_boxed_slice()
}

fn gather_joined(
    expression: &Expression,
    join: Discriminant<Expression>,
    parts: &mut Vec<Cond>,
    shared: &Shared,
) {
    match expression {
        Expression::And(left, right) | Expression::Or(left, right)
            if discriminant(expression) == join =>
        {
            gather_joined(left, join, parts, shared);
            gather_joined(right, join, parts, shared);
        }
        _ => parts.push(Cond::of(expression, shared)),
    }
}
