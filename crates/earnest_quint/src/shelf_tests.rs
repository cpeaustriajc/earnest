use crate::read;
use earnest_ir::{Action, Fault, Model};
use earnest_value::{Symbols, Value};
use std::time::Instant;

const SHELF: &str = include_str!("../fixtures/shelf.json");
const BOXES: usize = 60;

fn shelf() -> Model {
    read("shelf.json", SHELF).unwrap_or_else(|problems| panic!("unreadable: {problems:?}"))
}

fn add(model: &Model) -> &Action {
    model
        .actions
        .iter()
        .find(|action| action.id.starts_with("add"))
        .unwrap_or_else(|| panic!("the model adds boxes"))
}

fn labels(symbols: &mut Symbols, names: &[&str]) -> Value {
    Value::set(
        names
            .iter()
            .map(|name| Value::Str(symbols.intern(name)))
            .collect(),
    )
}

fn boxes(symbols: &mut Symbols, count: usize) -> Value {
    let kinds: [&[&str]; 3] = [&["a"], &["a", "b"], &["b"]];
    Value::sequence(
        (0..count)
            .map(|at| {
                let held = labels(symbols, kinds.get(at % kinds.len()).copied().unwrap_or(&[]));
                Value::record(vec![
                    (symbols.intern("labels"), held),
                    (symbols.intern("sealed"), Value::Bool(at % 2 == 0)),
                    (symbols.intern("flagged"), Value::Bool(at % 3 == 0)),
                    (symbols.intern("age"), Value::Int(0)),
                ])
            })
            .collect(),
    )
}

fn answers(model: &Model, count: usize, deadline: Option<Instant>) -> Vec<Result<Value, Fault>> {
    let mut symbols = model.symbols.clone();
    let action = add(model);
    let list = boxes(&mut symbols, count);
    let state: Vec<Value> = model
        .fields
        .iter()
        .map(|field| {
            if field.name == "boxes" {
                list.clone()
            } else {
                Value::Null
            }
        })
        .collect();
    let wanted = labels(&mut symbols, &["a"]);
    let mut frame = crate::frame(&state, action.slots).until(deadline);
    for input in &action.inputs {
        frame.put(input.slot, wanted.clone());
    }
    let mut found = vec![action.guard.eval(&mut frame)];
    for update in action.updates.iter().flatten() {
        found.push(update.eval(&mut frame));
    }
    found
}

#[test]
fn a_folded_list_read_by_the_guard_and_the_updates_is_not_folded_again_for_each_reading() {
    let model = shelf();
    let free = answers(&model, BOXES, None);
    assert!(
        free.iter().all(Result::is_ok),
        "the guard and the updates have values: {free:?}"
    );
    assert_eq!(
        answers(&model, BOXES, Some(Instant::now())),
        free,
        "the {BOXES} boxes are folded and searched in fewer loop steps than a passed deadline is \
         first read after"
    );
}
