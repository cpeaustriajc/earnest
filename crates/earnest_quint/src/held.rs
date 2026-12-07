use earnest_ir::{Expression, MapOperator, Math, Operator, SequenceOperator};
use earnest_value::Value;

pub(crate) const MOST_NODES_COPIED: usize = 64;
const MOST_NODES_COPIED_WHILE_READ: usize = 8;
const MOST_NODES_IN_A_CONDITION: usize = 16;

#[derive(Clone, PartialEq, Eq)]
enum Reached {
    First,
    Clean,
    When(Expression),
    Unsure,
}

impl Reached {
    fn condition(self) -> Option<Expression> {
        match self {
            Self::First => Some(ALWAYS),
            Self::Clean => Some(NEVER),
            Self::When(condition) => Some(condition),
            Self::Unsure => None,
        }
    }
}

pub(crate) trait Holds {
    fn place(&mut self, slot: usize, value: &Expression, faulting: &[usize]);
}

impl Holds for Expression {
    fn place(&mut self, slot: usize, value: &Expression, faulting: &[usize]) {
        let body = std::mem::replace(self, Expression::Const(Value::Null));
        *self = placed(body, slot, value, faulting);
    }
}

pub(crate) fn can_fault(value: &Expression, slot: usize, faulting: &[usize]) -> bool {
    reached(value, slot, faulting) != Reached::Clean
}

pub(crate) fn copied_while_read(value: &Expression) -> bool {
    nodes(value, MOST_NODES_COPIED_WHILE_READ) <= MOST_NODES_COPIED_WHILE_READ
}

pub(crate) fn placed(
    mut body: Expression,
    slot: usize,
    value: &Expression,
    faulting: &[usize],
) -> Expression {
    let reads = reads(&body, slot, MOST_NODES_COPIED + 2);
    if reads == 0 {
        return body;
    }
    let copies = reads.saturating_sub(1);
    let size = nodes(value, MOST_NODES_COPIED);
    if size.saturating_mul(copies) <= MOST_NODES_COPIED {
        substitute(&mut body, slot, value);
        return body;
    }
    let mut free = Vec::new();
    free_slots(value, &mut Vec::new(), &mut free);
    descend(body, slot, value, &free, faulting)
}

fn descend(
    mut expression: Expression,
    slot: usize,
    value: &Expression,
    free: &[usize],
    faulting: &[usize],
) -> Expression {
    match reads(&expression, slot, 2) {
        0 => return expression,
        1 => {
            substitute(&mut expression, slot, value);
            return expression;
        }
        _ => {}
    }
    if !binds_any(&expression, free) {
        let held = match reached(&expression, slot, faulting) {
            Reached::First => Some(value.clone()),
            Reached::When(condition) if holds_at_entry(&condition, &expression) => {
                Some(Expression::Choose(
                    Box::new(condition),
                    Box::new(value.clone()),
                    Box::new(Expression::SetOf(Vec::new())),
                ))
            }
            _ => None,
        };
        if let Some(held) = held {
            return Expression::Bind {
                slot,
                value: Box::new(held),
                body: Box::new(expression),
            };
        }
    }
    each_part_mut(&mut expression, &mut |part| {
        let taken = std::mem::replace(part, Expression::Const(Value::Null));
        *part = descend(taken, slot, value, free, faulting);
    });
    expression
}

fn holds_at_entry(condition: &Expression, within: &Expression) -> bool {
    if nodes(condition, MOST_NODES_IN_A_CONDITION) > MOST_NODES_IN_A_CONDITION {
        return false;
    }
    let mut read = Vec::new();
    free_slots(condition, &mut Vec::new(), &mut read);
    !binds_any(within, &read)
}

fn binds_any(expression: &Expression, slots: &[usize]) -> bool {
    let binds = match expression {
        Expression::Bind { slot, .. } | Expression::Sweep { slot, .. } => slots.contains(slot),
        Expression::Fold { total, item, .. } => slots.contains(total) || slots.contains(item),
        _ => false,
    };
    if binds || slots.is_empty() {
        return binds;
    }
    let mut found = false;
    expression.each_part(&mut |part| found = found || binds_any(part, slots));
    found
}

const ALWAYS: Expression = Expression::Const(Value::Bool(true));
const NEVER: Expression = Expression::Const(Value::Bool(false));

fn either(first: Expression, second: Expression) -> Expression {
    if first == ALWAYS || second == NEVER {
        return first;
    }
    if first == NEVER || second == ALWAYS {
        return second;
    }
    Expression::Or(Box::new(first), Box::new(second))
}

fn both(first: Expression, second: Expression) -> Expression {
    if first == NEVER || second == ALWAYS {
        return first;
    }
    if first == ALWAYS || second == NEVER {
        return second;
    }
    Expression::And(Box::new(first), Box::new(second))
}

fn negated(expression: Expression) -> Expression {
    Expression::Apply(Operator::Not, vec![expression])
}

fn chosen(test: &Expression, then: Expression, otherwise: Expression) -> Expression {
    match (&then, &otherwise) {
        _ if then == otherwise => then,
        (Expression::Const(Value::Bool(true)), Expression::Const(Value::Bool(false))) => {
            test.clone()
        }
        (Expression::Const(Value::Bool(false)), Expression::Const(Value::Bool(true))) => {
            negated(test.clone())
        }
        _ => Expression::Choose(Box::new(test.clone()), Box::new(then), Box::new(otherwise)),
    }
}

fn when(condition: Expression) -> Reached {
    if condition == NEVER {
        Reached::Clean
    } else if condition == ALWAYS {
        Reached::First
    } else {
        Reached::When(condition)
    }
}

fn in_order<'e>(
    parts: impl IntoIterator<Item = &'e Expression>,
    slot: usize,
    faulting: &[usize],
) -> Reached {
    let mut condition = NEVER;
    for part in parts {
        match reached(part, slot, faulting) {
            Reached::Clean => {}
            Reached::When(each) => condition = either(condition, each),
            other => return other,
        }
    }
    when(condition)
}

fn then_faults(reached: &Reached) -> Reached {
    if *reached == Reached::First {
        Reached::First
    } else {
        Reached::Unsure
    }
}

fn never_faults(operator: Operator) -> bool {
    matches!(
        operator,
        Operator::Not
            | Operator::Negate
            | Operator::SomeOf
            | Operator::Equal
            | Operator::Differ
            | Operator::Order(_)
            | Operator::Math(Math::Add | Math::Subtract | Math::Multiply)
            | Operator::Set(_)
            | Operator::Map(
                MapOperator::Has
                    | MapOperator::Get
                    | MapOperator::Set
                    | MapOperator::Delete
                    | MapOperator::Size
                    | MapOperator::Keys
            )
            | Operator::Sequence(
                SequenceOperator::Size
                    | SequenceOperator::Get
                    | SequenceOperator::First
                    | SequenceOperator::Last
                    | SequenceOperator::Push
                    | SequenceOperator::Shift
                    | SequenceOperator::Pop
                    | SequenceOperator::Includes
                    | SequenceOperator::Concat
            )
    )
}

fn reached(expression: &Expression, slot: usize, faulting: &[usize]) -> Reached {
    match expression {
        Expression::Local(read) if *read == slot => Reached::First,
        Expression::Local(read) if faulting.contains(read) => Reached::Unsure,
        Expression::Const(_) | Expression::Field(_) | Expression::Local(_) => Reached::Clean,
        Expression::Apply(operator, arguments) if never_faults(*operator) => {
            in_order(arguments, slot, faulting)
        }
        Expression::Apply(_, arguments) => then_faults(&in_order(arguments, slot, faulting)),
        Expression::And(first, second) => match (
            reached(first, slot, faulting),
            reached(second, slot, faulting),
        ) {
            (Reached::First, _) => Reached::First,
            (Reached::Clean, second) => match second.condition() {
                Some(condition) => when(both((**first).clone(), condition)),
                None => Reached::Unsure,
            },
            (Reached::When(condition), Reached::Clean) => Reached::When(condition),
            _ => Reached::Unsure,
        },
        Expression::Or(first, second) => match (
            reached(first, slot, faulting),
            reached(second, slot, faulting),
        ) {
            (Reached::First, _) => Reached::First,
            (Reached::Clean, second) => match second.condition() {
                Some(condition) => when(both(negated((**first).clone()), condition)),
                None => Reached::Unsure,
            },
            (Reached::When(condition), Reached::Clean) => Reached::When(condition),
            _ => Reached::Unsure,
        },
        Expression::Choose(test, then, otherwise) => match reached(test, slot, faulting) {
            Reached::Clean => {
                match (
                    reached(then, slot, faulting).condition(),
                    reached(otherwise, slot, faulting).condition(),
                ) {
                    (Some(then), Some(otherwise)) => when(chosen(test, then, otherwise)),
                    _ => Reached::Unsure,
                }
            }
            Reached::First => Reached::First,
            _ => Reached::Unsure,
        },
        Expression::Bind { value, body, .. } => in_order([&**value, &**body], slot, faulting),
        Expression::Record(fields) => in_order(fields.iter().map(|(_, each)| each), slot, faulting),
        Expression::SetOf(items) | Expression::SequenceOf(items) => in_order(items, slot, faulting),
        Expression::MapOf(entries) => in_order(
            entries.iter().flat_map(|(key, each)| [key, each]),
            slot,
            faulting,
        ),
        Expression::Get(inner, _) => then_faults(&reached(inner, slot, faulting)),
        Expression::With(base, _) => then_faults(&reached(base, slot, faulting)),
        Expression::Sweep { source, body, .. } => match reached(source, slot, faulting) {
            Reached::Clean if reached(body, slot, faulting) == Reached::Clean => Reached::Clean,
            source => then_faults(&source),
        },
        Expression::Fold {
            source,
            start,
            body,
            ..
        } => match in_order([&**source, &**start], slot, faulting) {
            Reached::Clean if reached(body, slot, faulting) == Reached::Clean => Reached::Clean,
            before => then_faults(&before),
        },
        _ => Reached::Unsure,
    }
}

fn reads(expression: &Expression, slot: usize, most: usize) -> usize {
    if let Expression::Local(read) = expression {
        return usize::from(*read == slot);
    }
    let mut count = 0_usize;
    expression.each_part(&mut |part| {
        if count < most {
            count = count.saturating_add(reads(part, slot, most - count));
        }
    });
    count
}

fn nodes(expression: &Expression, most: usize) -> usize {
    let mut count = 1_usize;
    expression.each_part(&mut |part| {
        if count <= most {
            count = count.saturating_add(nodes(part, most.saturating_sub(count)));
        }
    });
    count
}

fn substitute(expression: &mut Expression, slot: usize, value: &Expression) {
    match expression {
        Expression::Local(read) if *read == slot => value.clone_into(expression),
        _ => each_part_mut(expression, &mut |part| substitute(part, slot, value)),
    }
}

pub(crate) fn reads_no_outer_slot(expression: &Expression) -> bool {
    let mut free = Vec::new();
    free_slots(expression, &mut Vec::new(), &mut free);
    free.is_empty()
}

fn free_slots(expression: &Expression, open: &mut Vec<usize>, free: &mut Vec<usize>) {
    match expression {
        Expression::Local(slot) => {
            if !open.contains(slot) && !free.contains(slot) {
                free.push(*slot);
            }
        }
        Expression::Bind { slot, value, body } => {
            free_slots(value, open, free);
            open.push(*slot);
            free_slots(body, open, free);
            open.pop();
        }
        Expression::Sweep {
            slot, source, body, ..
        } => {
            free_slots(source, open, free);
            open.push(*slot);
            free_slots(body, open, free);
            open.pop();
        }
        Expression::Fold {
            source,
            start,
            total,
            item,
            body,
            ..
        } => {
            free_slots(source, open, free);
            free_slots(start, open, free);
            open.push(*total);
            open.push(*item);
            free_slots(body, open, free);
            open.pop();
            open.pop();
        }
        _ => expression.each_part(&mut |part| free_slots(part, open, free)),
    }
}

fn each_part_mut(expression: &mut Expression, visit: &mut impl FnMut(&mut Expression)) {
    match expression {
        Expression::Apply(_, items) | Expression::SetOf(items) | Expression::SequenceOf(items) => {
            items.iter_mut().for_each(visit);
        }
        Expression::And(first, second) | Expression::Or(first, second) => {
            visit(first);
            visit(second);
        }
        Expression::Choose(test, then, otherwise) => {
            visit(test);
            visit(then);
            visit(otherwise);
        }
        Expression::Bind { value, body, .. } => {
            visit(value);
            visit(body);
        }
        Expression::Record(fields) => {
            for (_, each) in fields {
                visit(each);
            }
        }
        Expression::Get(inner, _) => visit(inner),
        Expression::With(base, changes) => {
            visit(base);
            for (_, each) in changes {
                visit(each);
            }
        }
        Expression::MapOf(entries) => entries.iter_mut().for_each(|(key, each)| {
            visit(key);
            visit(each);
        }),
        Expression::Sweep { source, body, .. } => {
            visit(source);
            visit(body);
        }
        Expression::Fold {
            source,
            start,
            body,
            ..
        } => {
            visit(source);
            visit(start);
            visit(body);
        }
        _ => {}
    }
}
