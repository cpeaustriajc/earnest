use earnest_ir::{Action, Code, Expr, Fault, Frame, Input, Model, Pick};
use earnest_value::Value;
use std::sync::Arc;

pub(crate) fn sets_for(
    picks: &[Pick],
    script: Option<usize>,
    action: usize,
    inputs: usize,
) -> Option<Box<[Option<Code>]>> {
    let mut sets: Vec<Option<Code>> = vec![None; inputs];
    let mut picked = false;
    for pick in picks
        .iter()
        .filter(|pick| pick.script == script && pick.action == action)
    {
        if let Some(place) = sets.get_mut(pick.input) {
            *place = Some(pick.from.clone());
            picked = true;
        }
    }
    picked.then(|| sets.into_boxed_slice())
}

pub(crate) fn sets_of(model: &Model, action: usize) -> Option<Box<[Option<Code>]>> {
    let inputs = model.actions.get(action)?.inputs.len();
    sets_for(&model.runs.picks, None, action, inputs)
}

#[derive(Debug, Default)]
pub(crate) struct Shared {
    items: Vec<Option<Known>>,
}

#[derive(Debug)]
struct Known {
    read: Vec<Value>,
    items: Result<Vec<Value>, Fault>,
}

#[derive(Debug, Clone)]
pub(crate) struct Number {
    at: usize,
    fields: Box<[usize]>,
}

impl Shared {
    fn items(
        &mut self,
        number: &Number,
        set: &Code,
        frame: &mut Frame<'_>,
        state: &[Value],
    ) -> Result<Vec<Value>, Fault> {
        if self.items.len() <= number.at {
            self.items.resize_with(number.at.saturating_add(1), || None);
        }
        let read = || number.fields.iter().map(|field| state.get(*field));
        if let Some(Some(known)) = self.items.get(number.at)
            && known.read.len() == number.fields.len()
            && known
                .read
                .iter()
                .zip(read())
                .all(|(kept, now)| now.is_some_and(|now| same(kept, now)))
        {
            return known.items.clone();
        }
        let found = items(set.eval(frame));
        if found != Err(Fault::Stopped)
            && let Some(place) = self.items.get_mut(number.at)
        {
            *place = Some(Known {
                read: read()
                    .map(|value| value.cloned().unwrap_or(Value::Null))
                    .collect(),
                items: found.clone(),
            });
        }
        found
    }
}

fn same(kept: &Value, now: &Value) -> bool {
    match (kept, now) {
        (Value::Record(first), Value::Record(second)) => Arc::ptr_eq(first, second),
        (Value::Set(first), Value::Set(second)) => Arc::ptr_eq(first, second),
        (Value::Map(first), Value::Map(second)) => Arc::ptr_eq(first, second),
        (Value::Seq(first), Value::Seq(second)) => Arc::ptr_eq(first, second),
        (Value::Record(_) | Value::Set(_) | Value::Map(_) | Value::Seq(_), _) => false,
        _ => kept == now,
    }
}

pub(crate) fn numbered(sets: &[Option<Box<[Option<Code>]>>]) -> Vec<Box<[Option<Number>]>> {
    let mut known: Vec<(&Expr, usize)> = Vec::new();
    for expr in sets
        .iter()
        .flatten()
        .flat_map(|sets| sets.iter().filter_map(|set| shareable(set.as_ref())))
    {
        match known.iter_mut().find(|(other, _)| *other == expr) {
            Some((_, count)) => *count = count.saturating_add(1),
            None => known.push((expr, 1)),
        }
    }
    known.retain(|(_, count)| *count > 1);
    sets.iter()
        .map(|sets| {
            sets.iter()
                .flat_map(|sets| sets.iter())
                .map(|set| {
                    let expr = shareable(set.as_ref())?;
                    let at = known.iter().position(|(other, _)| *other == expr)?;
                    let mut fields = Vec::new();
                    fields_in(expr, &mut fields);
                    fields.sort_unstable();
                    fields.dedup();
                    Some(Number {
                        at,
                        fields: fields.into_boxed_slice(),
                    })
                })
                .collect()
        })
        .collect()
}

fn fields_in(expr: &Expr, fields: &mut Vec<usize>) {
    if let Expr::Field(field) = expr {
        fields.push(*field);
    }
    expr.each_part(&mut |part| fields_in(part, fields));
}

fn shareable(set: Option<&Code>) -> Option<&Expr> {
    set.filter(|set| set.slots_read().is_some_and(|slots| slots.is_empty()))
        .map(Code::expr)
}

pub(crate) enum Next {
    Ready,
    Faulted(Fault),
    Done,
}

pub(crate) struct Cursor<'a> {
    inputs: &'a [Input],
    sets: &'a [Option<Code>],
    lists: Box<[Vec<Value>]>,
    digits: Box<[usize]>,
    depth: usize,
    descending: bool,
}

fn items(set: Result<Value, Fault>) -> Result<Vec<Value>, Fault> {
    match set? {
        Value::Set(items) => Ok(items.iter().cloned().collect()),
        _ => Err(Fault::WrongKind),
    }
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(inputs: &'a [Input], sets: &'a [Option<Code>]) -> Self {
        Self {
            inputs,
            sets,
            lists: inputs.iter().map(|_| Vec::new()).collect(),
            digits: inputs.iter().map(|_| 0).collect(),
            depth: 0,
            descending: true,
        }
    }

    fn chosen_values(&self) -> impl Iterator<Item = &Value> {
        self.lists
            .iter()
            .zip(&self.digits)
            .take(self.depth)
            .filter_map(|(list, digit)| list.get(*digit))
    }

    fn put_chosen(&self, frame: &mut Frame<'_>) {
        for (input, value) in self.inputs.iter().zip(self.chosen_values()) {
            frame.put_copy(input.slot, value);
        }
    }

    fn chosen(&self) -> Vec<Value> {
        self.chosen_values().cloned().collect()
    }

    pub(crate) fn next(&mut self, frame: &mut Frame<'_>) -> Next {
        self.next_sharing(frame, &[], &mut Shared::default(), &[])
    }

    pub(crate) fn next_sharing(
        &mut self,
        frame: &mut Frame<'_>,
        numbers: &[Option<Number>],
        shared: &mut Shared,
        state: &[Value],
    ) -> Next {
        loop {
            if self.descending {
                self.put_chosen(frame);
                let depth = self.depth;
                let (Some(input), Some(list), Some(digit)) = (
                    self.inputs.get(depth),
                    self.lists.get_mut(depth),
                    self.digits.get_mut(depth),
                ) else {
                    self.descending = false;
                    return Next::Ready;
                };
                let listed = match (
                    self.sets.get(depth).and_then(Option::as_ref),
                    numbers.get(depth).and_then(Option::as_ref),
                ) {
                    (Some(set), Some(number)) => shared.items(number, set, frame, state),
                    (Some(set), None) => items(set.eval(frame)),
                    (None, _) => Ok(input.values.clone()),
                };
                match listed {
                    Ok(values) => {
                        self.descending = !values.is_empty();
                        *list = values;
                        *digit = 0;
                        self.depth = depth.saturating_add(1);
                    }
                    Err(fault) => {
                        self.descending = false;
                        return Next::Faulted(fault);
                    }
                }
            } else {
                let Some(deepest) = self.depth.checked_sub(1) else {
                    return Next::Done;
                };
                let (Some(digit), Some(list)) =
                    (self.digits.get_mut(deepest), self.lists.get(deepest))
                else {
                    return Next::Done;
                };
                *digit = digit.saturating_add(1);
                if *digit < list.len() {
                    self.descending = true;
                } else {
                    self.depth = deepest;
                }
            }
        }
    }
}

/// Every combination of values the inputs of `action` take in `state`, each in the order of
/// the action's inputs, in the order the search numbers them: the first input turns slowest,
/// and each input's set is worked out with the earlier inputs in their slots. An input with a
/// set in `sets`, by its position, takes the items of that set in that state; any other input
/// takes its listed values. A set that faults leaves out the combinations under it, and the
/// first such fault is given beside the list.
pub(crate) fn combinations_of(
    action: &Action,
    sets: &[Option<Code>],
    state: &[Value],
) -> (Vec<Vec<Value>>, Option<Fault>) {
    let mut frame = Frame::new(state, action.slots);
    let mut cursor = Cursor::new(&action.inputs, sets);
    let mut all = Vec::new();
    let mut first_fault = None;
    loop {
        match cursor.next(&mut frame) {
            Next::Ready => all.push(cursor.chosen()),
            Next::Faulted(fault) => {
                first_fault.get_or_insert(fault);
            }
            Next::Done => return (all, first_fault),
        }
    }
}

/// Every combination of values the inputs of the action at `action` in [`Model::actions`] take
/// in `state`, as [`combinations_of`] gives them, with the sets [`earnest_ir::Runs::picks`]
/// names for that action. Empty for a position past the last action.
pub(crate) fn combinations(
    model: &Model,
    action: usize,
    state: &[Value],
) -> (Vec<Vec<Value>>, Option<Fault>) {
    let Some(found) = model.actions.get(action) else {
        return (Vec::new(), None);
    };
    let sets =
        sets_of(model, action).unwrap_or_else(|| vec![None; found.inputs.len()].into_boxed_slice());
    combinations_of(found, &sets, state)
}
