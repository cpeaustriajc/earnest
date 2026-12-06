use crate::wellformed::assert_well_formed;
use earnest_ir::{
    Action, Code, End, Expression, Field, Input, MapOperator, Math, Model, Operator, Order, Rule,
    SequenceOperator, SetOperator, Shelf, Sweep, View,
};
use earnest_tla::write;
use earnest_value::{Domain, Symbol, Symbols, Value};
use proptest::prelude::{BoxedStrategy, Just, Strategy, any, prop_oneof, proptest};
use proptest::sample::select;
use std::collections::{BTreeMap, BTreeSet};

const WORDS: [&str; 34] = [
    "a",
    "b",
    "count",
    "IF",
    "Init",
    "Next",
    "vars",
    "seq",
    "item",
    "local",
    "Keep",
    "key",
    "x y",
    "",
    "WF_x",
    "_",
    "9lives",
    "café",
    "say \"hi\"",
    "back\\slash",
    "InRange",
    "Stop",
    "Len",
    "nothing",
    "message",
    "Fault",
    "DOMAIN",
    "index",
    "other",
    "map",
    "value",
    "left",
    "Rule_a",
    "Action_a",
];

fn words() -> (Symbols, Vec<Symbol>) {
    let mut symbols = Symbols::default();
    let interned = WORDS.iter().map(|word| symbols.intern(word)).collect();
    (symbols, interned)
}

fn word() -> BoxedStrategy<String> {
    select(WORDS.to_vec()).prop_map(str::to_owned).boxed()
}

fn symbol() -> BoxedStrategy<Symbol> {
    select(words().1).boxed()
}

fn value() -> BoxedStrategy<Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-3_i64..4).prop_map(Value::Int),
        symbol().prop_map(Value::Str),
    ];
    leaf.prop_recursive(3, 12, 3, |inner| {
        let list = proptest::collection::vec(inner.clone(), 0..3);
        prop_oneof![
            proptest::collection::btree_map(symbol(), inner.clone(), 0..3)
                .prop_map(|fields| Value::record(fields.into_iter().collect())),
            list.clone()
                .prop_map(|items| Value::set(items.into_iter().collect::<BTreeSet<Value>>())),
            list.prop_map(Value::sequence),
            proptest::collection::btree_map(inner.clone(), inner, 0..3).prop_map(Value::map),
        ]
    })
    .boxed()
}

fn domain() -> BoxedStrategy<Domain> {
    let leaf = prop_oneof![
        Just(Domain::Bool),
        (-2_i64..3, -2_i64..3).prop_map(|(low, high)| Domain::Int { low, high }),
        proptest::collection::vec(value(), 0..3).prop_map(Domain::OneOf),
    ];
    leaf.prop_recursive(3, 8, 3, |inner| {
        prop_oneof![
            inner
                .clone()
                .prop_map(|each| Domain::Optional(Box::new(each))),
            proptest::collection::btree_map(symbol(), inner.clone(), 0..3)
                .prop_map(|fields| Domain::Record(fields.into_iter().collect())),
            inner.clone().prop_map(|each| Domain::Set(Box::new(each))),
            (inner.clone(), inner.clone())
                .prop_map(|(key, each)| Domain::Map(Box::new(key), Box::new(each))),
            (inner, 0_usize..3).prop_map(|(each, max)| Domain::Sequence {
                item: Box::new(each),
                max
            }),
        ]
    })
    .boxed()
}

fn operator() -> BoxedStrategy<Operator> {
    select(vec![
        Operator::Not,
        Operator::Negate,
        Operator::SomeOf,
        Operator::Unwrap,
        Operator::Equal,
        Operator::Differ,
        Operator::Order(Order::Less),
        Operator::Order(Order::LessOrEqual),
        Operator::Order(Order::Greater),
        Operator::Order(Order::GreaterOrEqual),
        Operator::Math(Math::Add),
        Operator::Math(Math::Subtract),
        Operator::Math(Math::Multiply),
        Operator::Math(Math::Remainder),
        Operator::Set(SetOperator::Has),
        Operator::Set(SetOperator::Add),
        Operator::Set(SetOperator::Delete),
        Operator::Set(SetOperator::Union),
        Operator::Set(SetOperator::Intersect),
        Operator::Set(SetOperator::Subtract),
        Operator::Set(SetOperator::IsSubset),
        Operator::Set(SetOperator::Size),
        Operator::Map(MapOperator::Has),
        Operator::Map(MapOperator::Get),
        Operator::Map(MapOperator::Set),
        Operator::Map(MapOperator::Delete),
        Operator::Map(MapOperator::Size),
        Operator::Map(MapOperator::Keys),
        Operator::Sequence(SequenceOperator::Size),
        Operator::Sequence(SequenceOperator::Get),
        Operator::Sequence(SequenceOperator::First),
        Operator::Sequence(SequenceOperator::Last),
        Operator::Sequence(SequenceOperator::Push),
        Operator::Sequence(SequenceOperator::Shift),
        Operator::Sequence(SequenceOperator::Pop),
        Operator::Sequence(SequenceOperator::Includes),
    ])
    .boxed()
}

fn named(inner: &BoxedStrategy<Expression>) -> BoxedStrategy<Vec<(Symbol, Expression)>> {
    proptest::collection::btree_map(symbol(), inner.clone(), 0..3)
        .prop_map(|fields| fields.into_iter().collect())
        .boxed()
}

fn tested(inner: &BoxedStrategy<Expression>) -> BoxedStrategy<Expression> {
    (
        select(vec![Sweep::Every, Sweep::Some, Sweep::Filter]),
        select(vec![Shelf::Set, Shelf::Sequence]),
        0_usize..5,
        inner.clone(),
        inner.clone(),
    )
        .prop_map(|(sweep, shelf, slot, source, body)| Expression::Sweep {
            sweep,
            shelf,
            slot,
            source: Box::new(source),
            body: Box::new(body),
        })
        .boxed()
}

fn expression() -> BoxedStrategy<Expression> {
    let leaf = prop_oneof![
        value().prop_map(Expression::Const),
        (0_usize..5).prop_map(Expression::Field),
        (0_usize..5).prop_map(Expression::Local),
    ];
    leaf.prop_recursive(4, 24, 3, |inner| {
        let list = proptest::collection::vec(inner.clone(), 0..4);
        let pair = (inner.clone(), inner.clone());
        prop_oneof![
            (operator(), list.clone())
                .prop_map(|(found, arguments)| Expression::Apply(found, arguments)),
            pair.clone()
                .prop_map(|(left, right)| Expression::And(Box::new(left), Box::new(right))),
            pair.clone()
                .prop_map(|(left, right)| Expression::Or(Box::new(left), Box::new(right))),
            (inner.clone(), inner.clone(), inner.clone()).prop_map(|(test, yes, no)| {
                Expression::Choose(Box::new(test), Box::new(yes), Box::new(no))
            }),
            (0_usize..5, inner.clone(), inner.clone()).prop_map(|(slot, bound, body)| {
                Expression::Bind {
                    slot,
                    value: Box::new(bound),
                    body: Box::new(body),
                }
            }),
            named(&inner).prop_map(Expression::Record),
            (inner.clone(), symbol())
                .prop_map(|(record, name)| Expression::Get(Box::new(record), name)),
            (inner.clone(), named(&inner))
                .prop_map(|(record, changes)| Expression::With(Box::new(record), changes)),
            list.clone().prop_map(Expression::SetOf),
            list.prop_map(Expression::SequenceOf),
            proptest::collection::vec(pair, 0..3).prop_map(Expression::MapOf),
            tested(&inner),
        ]
    })
    .boxed()
}

fn field() -> BoxedStrategy<Field> {
    (word(), domain(), proptest::collection::vec(value(), 0..3))
        .prop_map(|(name, declared, starts)| {
            let (_, interned) = words();
            Field {
                name,
                symbol: interned[0],
                domain: declared,
                starts,
                guess: None,
            }
        })
        .boxed()
}

fn an_input() -> BoxedStrategy<Input> {
    (
        word(),
        0_usize..5,
        domain(),
        proptest::collection::vec(value(), 0..3),
    )
        .prop_map(|(name, slot, declared, values)| Input {
            name,
            slot,
            domain: declared,
            values,
        })
        .boxed()
}

fn action() -> BoxedStrategy<Action> {
    (
        word(),
        proptest::collection::vec(an_input(), 0..3),
        expression(),
        proptest::collection::vec(proptest::option::of(expression()), 0..5),
    )
        .prop_map(|(id, inputs, guard, updates)| Action {
            id,
            label: String::new(),
            line: 1,
            inputs,
            guard: guard.into(),
            updates: updates
                .into_iter()
                .map(|update| update.map(Code::new))
                .collect(),
            slots: 5,
        })
        .boxed()
}

fn model() -> BoxedStrategy<Model> {
    (
        word(),
        proptest::collection::vec(field(), 0..4),
        proptest::collection::vec(action(), 0..3),
        proptest::collection::vec((word(), expression()), 0..3),
        proptest::collection::vec((word(), expression()), 0..3),
    )
        .prop_map(|(name, fields, actions, rules, ends)| Model {
            name,
            file: String::new(),
            line: 1,
            symbols: words().0,
            fields,
            actions,
            rules: rules
                .into_iter()
                .map(|(id, holds)| Rule {
                    id,
                    says: String::new(),
                    line: 1,
                    text: String::new(),
                    holds: holds.into(),
                    slots: 5,
                })
                .collect(),
            ends: ends
                .into_iter()
                .map(|(id, when)| End {
                    id,
                    says: String::new(),
                    when: when.into(),
                    slots: 5,
                })
                .collect(),
            view: View::default(),
            runs: earnest_ir::Runs::default(),
        })
        .boxed()
}

proptest! {
    #[test]
    fn any_model_exports_as_well_formed_text(model in model()) {
        let files = write(&model);
        assert_well_formed(&files, model.rules.len());
    }

    #[test]
    fn exporting_the_same_model_twice_gives_the_same_text(model in model()) {
        assert_eq!(write(&model), write(&model));
    }
}

#[test]
fn a_generated_value_is_printed_from_the_words_it_was_built_with() {
    let (symbols, interned) = words();
    let entries: BTreeMap<Value, Value> = [(Value::Str(interned[3]), Value::Null)]
        .into_iter()
        .collect();
    assert_eq!(symbols.show(&Value::map(entries)), "{\"IF\" -> null}");
}
