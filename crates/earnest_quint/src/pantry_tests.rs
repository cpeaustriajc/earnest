use crate::read;
use earnest_ir::{Action, Fault, Model};
use earnest_value::{Symbols, Value};
use std::time::Instant;

const PANTRY: &str = include_str!("../fixtures/pantry.json");
const JARS: usize = 200;

fn pantry() -> Model {
    read("pantry.json", PANTRY).unwrap_or_else(|problems| panic!("unreadable: {problems:?}"))
}

fn stocking(model: &Model) -> Vec<&Action> {
    model
        .actions
        .iter()
        .filter(|action| action.id.starts_with("stock"))
        .collect()
}

fn labels(symbols: &mut Symbols, names: &[&str]) -> Value {
    Value::set(
        names
            .iter()
            .map(|name| Value::Str(symbols.intern(name)))
            .collect(),
    )
}

fn jars(symbols: &mut Symbols, count: usize) -> Value {
    let kinds: [&[&str]; 3] = [&["a"], &["a", "b"], &["b"]];
    Value::sequence(
        (0..count)
            .map(|at| {
                let held = labels(symbols, kinds.get(at % kinds.len()).copied().unwrap_or(&[]));
                Value::record(vec![
                    (symbols.intern("labels"), held),
                    (symbols.intern("sealed"), Value::Bool(at % 2 == 0)),
                    (symbols.intern("dusty"), Value::Bool(at % 3 == 0)),
                ])
            })
            .collect(),
    )
}

#[derive(Debug, PartialEq)]
struct Answers(Vec<Result<Value, Fault>>);

fn answers(model: &Model, actions: &[&Action], deadline: Option<Instant>) -> Answers {
    let mut symbols = model.symbols.clone();
    let list = jars(&mut symbols, JARS);
    let state: Vec<Value> = model
        .fields
        .iter()
        .map(|field| {
            if field.name == "jars" {
                list.clone()
            } else {
                Value::Null
            }
        })
        .collect();
    let wanted = labels(&mut symbols, &["a"]);
    let slots = actions.iter().map(|action| action.slots).max().unwrap_or(0);
    let mut frame = crate::frame(&state, slots).until(deadline);
    let mut found = Vec::new();
    for action in actions {
        for input in &action.inputs {
            frame.put(input.slot, wanted.clone());
        }
        found.push(action.guard.eval(&mut frame));
        for update in action.updates.iter().flatten() {
            found.push(update.eval(&mut frame));
        }
    }
    Answers(found)
}

#[test]
fn two_actions_that_shelve_one_list_with_the_same_labels_fold_it_once() {
    let model = pantry();
    let both = stocking(&model);
    assert_eq!(both.len(), 2, "the model stocks in two ways");
    let free = answers(&model, &both, None);
    assert!(
        free.0.iter().all(Result::is_ok),
        "the guards and the updates have values: {free:?}"
    );
    for one in &both {
        assert_eq!(
            answers(&model, &[one], Some(Instant::now())),
            answers(&model, &[one], None),
            "one action alone works through the {JARS} jars before a passed deadline is read"
        );
    }
    assert_eq!(
        answers(&model, &both, Some(Instant::now())),
        free,
        "the second action reads the first one's folds and tests back, so both together work \
         through the {JARS} jars before a passed deadline is first read"
    );
}
