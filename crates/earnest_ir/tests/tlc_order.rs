//! The forms that make a Quint model give the answers Quint's TLC run gives: a set's items in
//! TLC's order, a map built from pairs that must not give one key two values, and ranges too
//! wide to build. Each case is evaluated by the reference walk and by the prepared [`Code`].

use earnest_ir::{Code, Expression, Fault, Frame, MOST_RANGE_VALUES, MapOperator, Operator, eval};
use earnest_value::{Symbols, Value};

struct Agreed(Result<Value, Fault>);

fn agreed(expression: &Expression) -> Agreed {
    let reference = eval(expression, &mut Frame::new(&[], 0));
    let code = Code::new(expression.clone()).eval(&mut Frame::new(&[], 0));
    assert_eq!(
        reference, code,
        "the walk and the code agree on {expression:?}"
    );
    Agreed(reference)
}

fn both(expression: &Expression) -> Result<Value, Fault> {
    agreed(expression).0
}

fn int(number: i64) -> Value {
    Value::Int(number)
}

fn set(items: &[Value]) -> Value {
    Value::set(items.iter().cloned().collect())
}

fn sequence(items: &[Value]) -> Value {
    Value::sequence(items.to_vec())
}

fn ints(numbers: &[i64]) -> Vec<Value> {
    numbers.iter().copied().map(Value::Int).collect()
}

fn map(pairs: &[(Value, Value)]) -> Value {
    Value::map(pairs.iter().cloned().collect())
}

fn in_tlc_order(items: &[Value]) -> Result<Value, Fault> {
    both(&Expression::Apply(
        Operator::InTlcOrder,
        vec![Expression::Const(set(items))],
    ))
}

fn apply(operator: Operator, arguments: &[Value]) -> Result<Value, Fault> {
    both(&Expression::Apply(
        operator,
        arguments.iter().cloned().map(Expression::Const).collect(),
    ))
}

#[test]
fn numbers_keep_their_order() {
    assert_eq!(
        in_tlc_order(&ints(&[3, -1, 2])),
        Ok(sequence(&ints(&[-1, 2, 3])))
    );
}

#[test]
fn smaller_sets_come_first_then_item_by_item() {
    let (small, large, other) = (
        set(&ints(&[2])),
        set(&ints(&[1, 2, 3])),
        set(&ints(&[1, 4])),
    );
    let ordered = in_tlc_order(&[large.clone(), small.clone(), other.clone(), set(&[])]);
    assert_eq!(ordered, Ok(sequence(&[set(&[]), small, other, large])));
}

#[test]
fn shorter_lists_come_first_then_item_by_item() {
    let lists = [
        sequence(&ints(&[1, 2, 3])),
        sequence(&ints(&[2])),
        sequence(&ints(&[1, 9])),
        sequence(&ints(&[1, 2])),
    ];
    let expected = [
        sequence(&ints(&[2])),
        sequence(&ints(&[1, 2])),
        sequence(&ints(&[1, 9])),
        sequence(&ints(&[1, 2, 3])),
    ];
    assert_eq!(in_tlc_order(&lists), Ok(sequence(&expected)));
}

#[test]
fn maps_compare_their_size_then_every_key_then_the_values() {
    let one = map(&[(int(5), int(0))]);
    let low_keys = map(&[(int(1), int(9)), (int(2), int(9))]);
    let high_keys = map(&[(int(1), int(0)), (int(3), int(0))]);
    let ordered = in_tlc_order(&[high_keys.clone(), low_keys.clone(), one.clone()]);
    assert_eq!(ordered, Ok(sequence(&[one, low_keys, high_keys])));
}

#[test]
fn sets_inside_sets_are_put_in_the_same_order_before_they_are_compared() {
    let early = set(&[set(&ints(&[5])), set(&ints(&[1, 2]))]);
    let late = set(&[set(&ints(&[6])), set(&ints(&[0, 1]))]);
    assert_eq!(
        in_tlc_order(&[late.clone(), early.clone()]),
        Ok(sequence(&[early, late])),
        "{{5}} is the first item of both before {{1, 2}} and {{6}} before {{0, 1}}, and 5 < 6"
    );
}

#[test]
fn records_compare_their_fields_by_name() {
    let mut symbols = Symbols::default();
    let (field_a, field_b) = (symbols.intern("a"), symbols.intern("b"));
    let record = |first: i64, second: i64| {
        Value::record(vec![(field_a, int(first)), (field_b, int(second))])
    };
    assert_eq!(
        in_tlc_order(&[record(2, 0), record(1, 5), record(1, 3)]),
        Ok(sequence(&[record(1, 3), record(1, 5), record(2, 0)]))
    );
}

#[test]
fn a_key_given_its_value_again_is_kept_and_another_value_is_a_fault() {
    let start = map(&[(int(1), int(2))]);
    assert_eq!(
        apply(
            Operator::Map(MapOperator::Once),
            &[start.clone(), int(1), int(2)]
        ),
        Ok(start.clone())
    );
    assert_eq!(
        apply(
            Operator::Map(MapOperator::Once),
            &[start.clone(), int(2), int(3)]
        ),
        Ok(map(&[(int(1), int(2)), (int(2), int(3))]))
    );
    assert_eq!(
        apply(Operator::Map(MapOperator::Once), &[start, int(1), int(3)]),
        Err(Fault::KeyTwice)
    );
    assert!(Fault::KeyTwice.describe().contains("`setToMap`"));
}

#[test]
fn a_range_of_the_most_numbers_is_built_and_a_wider_one_is_a_fault() {
    let most = i64::try_from(MOST_RANGE_VALUES).expect("the limit fits");
    let built = apply(Operator::Interval, &[int(1), int(most)]);
    assert!(matches!(built, Ok(Value::Set(items)) if items.len() == 1_000_000));
    assert_eq!(
        apply(Operator::Interval, &[int(0), int(most)]),
        Err(Fault::TooWide)
    );
    assert_eq!(
        apply(Operator::Interval, &[int(0), int(i64::MAX)]),
        Err(Fault::TooWide)
    );
    assert_eq!(
        apply(Operator::Interval, &[int(5), int(-5_000_000)]),
        Ok(set(&[]))
    );
    assert_eq!(
        apply(Operator::Ascending, &[int(-1), int(most)]),
        Err(Fault::TooWide)
    );
    assert!(
        Fault::TooWide
            .describe()
            .contains("`a.to(b)` or `range(a, b)`) of more than the 1000000 numbers")
    );
}

#[test]
fn a_tuple_given_its_item_names_compares_its_items_by_position() {
    let mut met = Symbols::default();
    for position in 1..=10 {
        met.intern(&format!("_{position}"));
    }
    let mut symbols = met.alphabetical();
    let names: Vec<_> = (1..=10)
        .map(|position| symbols.intern(&format!("_{position}")))
        .collect();
    let tuple = |one_at: usize| {
        Value::record(
            names
                .iter()
                .enumerate()
                .map(|(index, name)| (*name, int(i64::from(index == one_at))))
                .collect(),
        )
    };
    let (second, tenth) = (tuple(1), tuple(9));
    let items = set(&[second.clone(), tenth.clone()]);
    let positions = sequence(&names.iter().copied().map(Value::Str).collect::<Vec<_>>());
    assert_eq!(
        both(&Expression::Apply(
            Operator::InTlcOrder,
            vec![
                Expression::Const(items.clone()),
                Expression::Const(positions)
            ]
        )),
        Ok(sequence(&[tenth.clone(), second.clone()])),
        "TLC compares a tuple from its first item: a 1 in the tenth comes before a 1 in the second"
    );
    assert_eq!(
        both(&Expression::Apply(
            Operator::InTlcOrder,
            vec![Expression::Const(items)]
        )),
        Ok(sequence(&[second, tenth])),
        "without the item names a record compares its fields by name, `_10` before `_2`"
    );
}
