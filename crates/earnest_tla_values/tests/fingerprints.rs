//! Checks that `Fingerprint` and `Value::fingerprint` match TLC 1.8.0's `FP64` vectors.

use std::rc::Rc;

use earnest_tla_values::{
    Fingerprint, FunctionValue, InfiniteSet, InternTable, Interval, LazySet, ModelValue,
    RecordValue, SetValue, Value,
};

fn fingerprint_hex(value: &Value) -> String {
    let fingerprint = value.fingerprint().expect("TLC fingerprints this value");
    format!("{:x}", fingerprint.raw())
}

#[test]
fn initial_state_matches_tlc_default_polynomial() {
    assert_eq!(
        Fingerprint::new().raw(),
        0x9114_98ae_0e66_bad6,
        "initial fingerprint starts from FP64.Polys[0]"
    );
}

#[test]
fn primitives_match_tlc_fp64_vectors() {
    let mut table = InternTable::new();
    assert_eq!(
        fingerprint_hex(&Value::Boolean(true)),
        "67160b34d23c0a57",
        "TRUE fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::Boolean(false)),
        "d912ae59071cef72",
        "FALSE fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::Integer(0)),
        "d0ba3e880dcdd983",
        "integer 0 fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::Integer(1)),
        "f67893cfa654c4b3",
        "integer 1 fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::Integer(-1)),
        "2ce34a8160fe01f7",
        "integer -1 fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::Integer(i32::MIN)),
        "41aea62603ab6355",
        "i32::MIN fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::Integer(i32::MAX)),
        "bdf7d22f6e98bb21",
        "i32::MAX fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::String(table.intern(""))),
        "2d2c49000856a2b1",
        "empty string fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::String(table.intern("abc"))),
        "72129dcd5334cbd6",
        "ASCII string fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::String(table.intern("\u{03b1}"))),
        "7ee6178d02c5eb3b",
        "BMP non-ASCII string fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&Value::String(table.intern("\u{1f600}"))),
        "59bdb0ac178071b1",
        "surrogate-pair string fingerprint matches TLC"
    );
}

#[test]
fn sets_functions_and_records_match_tlc_fp64_vectors() {
    let mut table = InternTable::new();
    let set_one_to_three = Value::Set(Rc::new(SetValue::new(vec![
        Value::Integer(3),
        Value::Integer(1),
        Value::Integer(2),
        Value::Integer(1),
    ])));
    let interval_one_to_three = Value::Interval(Interval { low: 1, high: 3 });
    assert_eq!(
        fingerprint_hex(&set_one_to_three),
        "6394b328778c44fc",
        "set {{1, 2, 3}} fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&interval_one_to_three),
        "6394b328778c44fc",
        "interval 1..3 fingerprint matches set {{1, 2, 3}}"
    );

    let empty_set = Value::Set(Rc::new(SetValue::new(Vec::new())));
    let empty_interval = Value::Interval(Interval { low: 2, high: 1 });
    assert_eq!(
        fingerprint_hex(&empty_set),
        "9bfe0c41a365a4a",
        "empty set fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&empty_interval),
        "9bfe0c41a365a4a",
        "empty interval fingerprint matches empty set"
    );

    let tuple = Value::Tuple(Rc::from([Value::Integer(10), Value::Integer(20)]));
    let function_interval = Value::Function(Rc::new(FunctionValue::over_interval(
        Interval { low: 1, high: 2 },
        vec![Value::Integer(10), Value::Integer(20)],
    )));
    let function_listed = Value::Function(Rc::new(FunctionValue::over_listed(
        vec![Value::Integer(2), Value::Integer(1)],
        vec![Value::Integer(20), Value::Integer(10)],
    )));
    assert_eq!(
        fingerprint_hex(&tuple),
        "42bfa3daec8074dc",
        "tuple <<10, 20>> fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&function_interval),
        "42bfa3daec8074dc",
        "interval function fingerprint matches tuple"
    );
    assert_eq!(
        fingerprint_hex(&function_listed),
        "42bfa3daec8074dc",
        "listed function fingerprint matches tuple"
    );

    let first_field = table.intern("b_first");
    let second_field = table.intern("a_second");
    let record = Value::Record(Rc::new(RecordValue::new(
        vec![second_field.clone(), first_field.clone()],
        vec![Value::Integer(2), Value::Integer(1)],
    )));
    let function_record = Value::Function(Rc::new(FunctionValue::over_listed(
        vec![Value::String(second_field), Value::String(first_field)],
        vec![Value::Integer(2), Value::Integer(1)],
    )));
    assert_eq!(
        fingerprint_hex(&record),
        "1516f247cd8e555d",
        "record fingerprint matches TLC"
    );
    assert_eq!(
        fingerprint_hex(&function_record),
        "1516f247cd8e555d",
        "string-domain function fingerprint matches record"
    );
}

#[test]
fn lazy_sets_match_tlc_fp64_vectors() {
    let mut table = InternTable::new();
    let subset = Value::Lazy(Rc::new(LazySet::PowerSet(Value::Interval(Interval {
        low: 1,
        high: 2,
    }))));
    assert_eq!(
        fingerprint_hex(&subset),
        "68af1f2366b6865c",
        "SUBSET (1..2) fingerprint matches TLC"
    );

    let domain = Value::Interval(Interval { low: 1, high: 2 });
    let range = Value::Set(Rc::new(SetValue::new(vec![
        Value::Integer(10),
        Value::Integer(20),
    ])));
    for lazy in [
        Value::Lazy(Rc::new(LazySet::Functions {
            domain: domain.clone(),
            range: range.clone(),
        })),
        Value::Lazy(Rc::new(LazySet::records(
            vec![table.intern("first"), table.intern("second")],
            vec![domain.clone(), range.clone()],
        ))),
        Value::Lazy(Rc::new(LazySet::Product(vec![domain, range]))),
        Value::Lazy(Rc::new(LazySet::Union(
            subset,
            Value::Set(Rc::new(SetValue::new(vec![Value::Set(Rc::new(
                SetValue::new(vec![Value::Integer(9)]),
            ))]))),
        ))),
    ] {
        let listed = Value::Set(
            lazy.enumerated()
                .expect("lazy set lists")
                .expect("finite lazy set"),
        );
        assert_eq!(
            lazy.fingerprint().expect("lazy set fingerprints"),
            listed.fingerprint().expect("listed set fingerprints"),
            "lazy set fingerprint matches its enumerated set"
        );
    }
}

#[test]
fn multi_variable_states_match_tlc_fp64_vectors() {
    let mut table = InternTable::new();
    let state_one = Fingerprint::new()
        .extend(&Value::Integer(1))
        .expect("integer fingerprints")
        .extend(&Value::String(table.intern("abc")))
        .expect("string fingerprints");
    assert_eq!(
        format!("{:x}", state_one.raw()),
        "8e47df8e2bed7476",
        "two-variable state fingerprint matches TLC"
    );

    let state_two = Fingerprint::new()
        .extend(&Value::Integer(2))
        .expect("first variable fingerprints")
        .extend(&Value::Integer(1))
        .expect("second variable fingerprints")
        .extend(&Value::Integer(3))
        .expect("third variable fingerprints");
    assert_eq!(
        format!("{:x}", state_two.raw()),
        "d913a5727a5c6b96",
        "three-variable state fingerprint matches TLC"
    );
}

#[test]
fn model_values_fingerprint_distinctly_by_identity() {
    let mut table = InternTable::new();
    let first = Value::Model(ModelValue::new(table.intern("M1")));
    let second = Value::Model(ModelValue::new(table.intern("M2")));
    let first_again = Value::Model(ModelValue::new(table.intern("M1")));
    assert_eq!(
        first.fingerprint().expect("model value fingerprints"),
        first_again.fingerprint().expect("model value fingerprints"),
        "identical model value produces identical fingerprint"
    );
    assert_ne!(
        first.fingerprint().expect("model value fingerprints"),
        second.fingerprint().expect("model value fingerprints"),
        "distinct model values produce distinct fingerprints"
    );
}

#[test]
fn infinite_and_sequence_sets_refuse_fingerprinting_with_tlc_messages() {
    let naturals = Value::Infinite(InfiniteSet::Naturals);
    assert_eq!(
        naturals
            .fingerprint()
            .expect_err("Nat must fail fingerprinting")
            .message(),
        "TLC has found a state in which the value of a variable contains Nat",
        "Nat fingerprinting error matches TLC"
    );

    let integers = Value::Infinite(InfiniteSet::Integers);
    assert_eq!(
        integers
            .fingerprint()
            .expect_err("Int must fail fingerprinting")
            .message(),
        "TLC has found a state in which the value of a variable contains Int",
        "Int fingerprinting error matches TLC"
    );

    let strings = Value::Infinite(InfiniteSet::Strings);
    assert_eq!(
        strings
            .fingerprint()
            .expect_err("STRING must fail fingerprinting")
            .message(),
        "TLC has found a state in which the value of a variable contains STRING",
        "STRING fingerprinting error matches TLC"
    );

    let sequences = Value::Sequences(Rc::new(Value::Interval(Interval { low: 1, high: 2 })));
    assert_eq!(
        sequences
            .fingerprint()
            .expect_err("Seq must fail fingerprinting")
            .message(),
        "TLC has found a state in which the value of a variable contains Seq(1..2)",
        "Seq fingerprinting error matches TLC"
    );

    let subset_naturals = Value::Lazy(Rc::new(LazySet::PowerSet(naturals.clone())));
    assert_eq!(
        subset_naturals
            .fingerprint()
            .expect_err("SUBSET Nat must fail fingerprinting")
            .message(),
        "Attempted to compute the number of elements in the overridden value Nat.",
        "SUBSET Nat fingerprinting error matches TLC"
    );

    let set_of_naturals = Value::Set(Rc::new(SetValue::new(vec![naturals])));
    assert_eq!(
        set_of_naturals
            .fingerprint()
            .expect_err("set containing Nat must fail fingerprinting")
            .message(),
        "TLC has found a state in which the value of a variable contains Nat",
        "nested Nat fingerprinting error matches TLC"
    );

    let any = Value::Infinite(InfiniteSet::Any);
    assert_eq!(
        any.fingerprint()
            .expect_err("ANY must fail fingerprinting")
            .message(),
        "TLC has found a state in which the value of a variable contains ANY",
        "ANY fingerprinting error matches TLC"
    );
}

#[test]
fn streamed_power_sets_match_normalized_enumeration() {
    let mut table = InternTable::new();
    let base = Value::Set(Rc::new(SetValue::new(vec![
        Value::String(table.intern("Ł")),
        Value::String(table.intern("A")),
        Value::String(table.intern("Ł")),
    ])));
    for base in (0..=10)
        .map(|high| Value::Interval(Interval { low: 1, high }))
        .chain([base])
    {
        let power = base.power_set();
        let listed = Value::Set(power.enumerated().expect("enumerate").expect("finite set"));
        let initial = Fingerprint::new()
            .extend(&Value::Integer(17))
            .expect("prefix");
        assert_eq!(initial.extend(&power), initial.extend(&listed));
    }
}
