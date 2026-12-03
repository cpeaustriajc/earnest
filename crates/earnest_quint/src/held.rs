use earnest_ir::{Expr, MapOp, Math, Op, SeqOp};
use earnest_value::Value;

pub(crate) const MOST_NODES_COPIED: usize = 64;
const MOST_NODES_COPIED_WHILE_READ: usize = 8;
const MOST_NODES_IN_A_CONDITION: usize = 16;

#[derive(Clone, PartialEq, Eq)]
enum Reached {
    First,
    Clean,
    When(Expr),
    Unsure,
}

impl Reached {
    fn condition(self) -> Option<Expr> {
        match self {
            Self::First => Some(ALWAYS),
            Self::Clean => Some(NEVER),
            Self::When(condition) => Some(condition),
            Self::Unsure => None,
        }
    }
}

pub(crate) trait Holds {
    fn place(&mut self, slot: usize, value: &Expr, faulting: &[usize]);
}

impl Holds for Expr {
    fn place(&mut self, slot: usize, value: &Expr, faulting: &[usize]) {
        let body = std::mem::replace(self, Expr::Const(Value::Null));
        *self = placed(body, slot, value, faulting);
    }
}

pub(crate) fn can_fault(value: &Expr, slot: usize, faulting: &[usize]) -> bool {
    reached(value, slot, faulting) != Reached::Clean
}

pub(crate) fn copied_while_read(value: &Expr) -> bool {
    nodes(value, MOST_NODES_COPIED_WHILE_READ) <= MOST_NODES_COPIED_WHILE_READ
}

pub(crate) fn placed(mut body: Expr, slot: usize, value: &Expr, faulting: &[usize]) -> Expr {
    let reads = reads(&body, slot);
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

fn descend(mut expr: Expr, slot: usize, value: &Expr, free: &[usize], faulting: &[usize]) -> Expr {
    match reads(&expr, slot) {
        0 => return expr,
        1 => {
            substitute(&mut expr, slot, value);
            return expr;
        }
        _ => {}
    }
    let mut bound = Vec::new();
    bound_within(&expr, &mut bound);
    if !bound.iter().any(|slot| free.contains(slot)) {
        let held = match reached(&expr, slot, faulting) {
            Reached::First => Some(value.clone()),
            Reached::When(condition) if holds_at_entry(&condition, &expr) => Some(Expr::Choose(
                Box::new(condition),
                Box::new(value.clone()),
                Box::new(Expr::SetOf(Vec::new())),
            )),
            _ => None,
        };
        if let Some(held) = held {
            return Expr::Bind {
                slot,
                value: Box::new(held),
                body: Box::new(expr),
            };
        }
    }
    each_part_mut(&mut expr, &mut |part| {
        let taken = std::mem::replace(part, Expr::Const(Value::Null));
        *part = descend(taken, slot, value, free, faulting);
    });
    expr
}

fn holds_at_entry(condition: &Expr, expr: &Expr) -> bool {
    if nodes(condition, MOST_NODES_IN_A_CONDITION) > MOST_NODES_IN_A_CONDITION {
        return false;
    }
    let mut read = Vec::new();
    free_slots(condition, &mut Vec::new(), &mut read);
    let mut bound = Vec::new();
    bound_within(expr, &mut bound);
    !read.iter().any(|slot| bound.contains(slot))
}

fn bound_within(expr: &Expr, bound: &mut Vec<usize>) {
    bound.extend(binders(expr));
    expr.each_part(&mut |part| bound_within(part, bound));
}

fn binders(expr: &Expr) -> Vec<usize> {
    match expr {
        Expr::Bind { slot, .. } | Expr::Sweep { slot, .. } => vec![*slot],
        Expr::Fold { total, item, .. } => vec![*total, *item],
        _ => Vec::new(),
    }
}

const ALWAYS: Expr = Expr::Const(Value::Bool(true));
const NEVER: Expr = Expr::Const(Value::Bool(false));

fn either(first: Expr, second: Expr) -> Expr {
    if first == ALWAYS || second == NEVER {
        return first;
    }
    if first == NEVER || second == ALWAYS {
        return second;
    }
    Expr::Or(Box::new(first), Box::new(second))
}

fn both(first: Expr, second: Expr) -> Expr {
    if first == NEVER || second == ALWAYS {
        return first;
    }
    if first == ALWAYS || second == NEVER {
        return second;
    }
    Expr::And(Box::new(first), Box::new(second))
}

fn negated(expr: Expr) -> Expr {
    Expr::Apply(Op::Not, vec![expr])
}

fn chosen(test: &Expr, then: Expr, otherwise: Expr) -> Expr {
    match (&then, &otherwise) {
        _ if then == otherwise => then,
        (Expr::Const(Value::Bool(true)), Expr::Const(Value::Bool(false))) => test.clone(),
        (Expr::Const(Value::Bool(false)), Expr::Const(Value::Bool(true))) => negated(test.clone()),
        _ => Expr::Choose(Box::new(test.clone()), Box::new(then), Box::new(otherwise)),
    }
}

fn when(condition: Expr) -> Reached {
    if condition == NEVER {
        Reached::Clean
    } else if condition == ALWAYS {
        Reached::First
    } else {
        Reached::When(condition)
    }
}

fn in_order<'e>(
    parts: impl IntoIterator<Item = &'e Expr>,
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

fn never_faults(op: Op) -> bool {
    matches!(
        op,
        Op::Not
            | Op::Negate
            | Op::SomeOf
            | Op::Equal
            | Op::Differ
            | Op::Order(_)
            | Op::Math(Math::Add | Math::Subtract | Math::Multiply)
            | Op::Set(_)
            | Op::Map(
                MapOp::Has | MapOp::Get | MapOp::Set | MapOp::Delete | MapOp::Size | MapOp::Keys
            )
            | Op::Seq(
                SeqOp::Size
                    | SeqOp::Get
                    | SeqOp::First
                    | SeqOp::Last
                    | SeqOp::Push
                    | SeqOp::Shift
                    | SeqOp::Pop
                    | SeqOp::Includes
                    | SeqOp::Concat
            )
    )
}

fn reached(expr: &Expr, slot: usize, faulting: &[usize]) -> Reached {
    match expr {
        Expr::Local(read) if *read == slot => Reached::First,
        Expr::Local(read) if faulting.contains(read) => Reached::Unsure,
        Expr::Const(_) | Expr::Field(_) | Expr::Local(_) => Reached::Clean,
        Expr::Apply(op, arguments) if never_faults(*op) => in_order(arguments, slot, faulting),
        Expr::Apply(_, arguments) => then_faults(&in_order(arguments, slot, faulting)),
        Expr::And(first, second) => match (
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
        Expr::Or(first, second) => match (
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
        Expr::Choose(test, then, otherwise) => match reached(test, slot, faulting) {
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
        Expr::Bind { value, body, .. } => in_order([&**value, &**body], slot, faulting),
        Expr::Record(fields) => in_order(fields.iter().map(|(_, each)| each), slot, faulting),
        Expr::SetOf(items) | Expr::SeqOf(items) => in_order(items, slot, faulting),
        Expr::MapOf(entries) => in_order(
            entries.iter().flat_map(|(key, each)| [key, each]),
            slot,
            faulting,
        ),
        Expr::Get(inner, _) => then_faults(&reached(inner, slot, faulting)),
        Expr::With(base, changes) => then_faults(&in_order(
            std::iter::once(&**base).chain(changes.iter().map(|(_, each)| each)),
            slot,
            faulting,
        )),
        Expr::Sweep { source, body, .. } => match reached(source, slot, faulting) {
            Reached::Clean if reached(body, slot, faulting) == Reached::Clean => Reached::Clean,
            source => then_faults(&source),
        },
        Expr::Fold {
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

fn reads(expr: &Expr, slot: usize) -> usize {
    if let Expr::Local(read) = expr {
        return usize::from(*read == slot);
    }
    let mut count = 0_usize;
    expr.each_part(&mut |part| count = count.saturating_add(reads(part, slot)));
    count
}

fn nodes(expr: &Expr, most: usize) -> usize {
    let mut count = 1_usize;
    expr.each_part(&mut |part| {
        if count <= most {
            count = count.saturating_add(nodes(part, most.saturating_sub(count)));
        }
    });
    count
}

fn substitute(expr: &mut Expr, slot: usize, value: &Expr) {
    match expr {
        Expr::Local(read) if *read == slot => value.clone_into(expr),
        _ => each_part_mut(expr, &mut |part| substitute(part, slot, value)),
    }
}

fn free_slots(expr: &Expr, open: &mut Vec<usize>, free: &mut Vec<usize>) {
    match expr {
        Expr::Local(slot) => {
            if !open.contains(slot) && !free.contains(slot) {
                free.push(*slot);
            }
        }
        Expr::Bind { slot, value, body } => {
            free_slots(value, open, free);
            open.push(*slot);
            free_slots(body, open, free);
            open.pop();
        }
        Expr::Sweep {
            slot, source, body, ..
        } => {
            free_slots(source, open, free);
            open.push(*slot);
            free_slots(body, open, free);
            open.pop();
        }
        Expr::Fold {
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
        _ => expr.each_part(&mut |part| free_slots(part, open, free)),
    }
}

fn each_part_mut(expr: &mut Expr, visit: &mut impl FnMut(&mut Expr)) {
    match expr {
        Expr::Apply(_, items) | Expr::SetOf(items) | Expr::SeqOf(items) => {
            items.iter_mut().for_each(visit);
        }
        Expr::And(first, second) | Expr::Or(first, second) => {
            visit(first);
            visit(second);
        }
        Expr::Choose(test, then, otherwise) => {
            visit(test);
            visit(then);
            visit(otherwise);
        }
        Expr::Bind { value, body, .. } => {
            visit(value);
            visit(body);
        }
        Expr::Record(fields) => {
            for (_, each) in fields {
                visit(each);
            }
        }
        Expr::Get(inner, _) => visit(inner),
        Expr::With(base, changes) => {
            visit(base);
            for (_, each) in changes {
                visit(each);
            }
        }
        Expr::MapOf(entries) => entries.iter_mut().for_each(|(key, each)| {
            visit(key);
            visit(each);
        }),
        Expr::Sweep { source, body, .. } => {
            visit(source);
            visit(body);
        }
        Expr::Fold {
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
