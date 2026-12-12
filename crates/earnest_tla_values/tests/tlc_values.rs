//! Each expected text is TLC 1.8.0's `PrintT` output; `tasks/tla/values.py` checks it again.

use std::rc::Rc;

use earnest_tla_values::{
    FunctionValue, InfiniteSet, InternTable, Interval, LazySet, ModelValue, RecordValue, SetValue,
    Value,
};

struct Values {
    table: InternTable,
}

impl Values {
    fn new() -> Self {
        let mut table = InternTable::new();
        let names_in_tlc_order = [
            "_", "M1", "M2", "p_1", "p_2", "q_1", "zq", "aq", "mq", "fz", "fa", "a b", "WF_x",
        ];
        for name in names_in_tlc_order {
            table.intern(name);
        }
        Self { table }
    }

    fn string(&mut self, content: &str) -> Value {
        Value::String(self.table.intern(content))
    }

    fn model(&mut self, name: &str) -> Value {
        Value::Model(ModelValue::new(self.table.intern(name)))
    }

    fn record(&mut self, fields: &[(&str, Value)]) -> Value {
        let names = fields
            .iter()
            .map(|(name, _)| self.table.intern(name))
            .collect();
        let values = fields.iter().map(|(_, value)| value.clone()).collect();
        Value::Record(Rc::new(RecordValue::new(names, values)))
    }
}

fn integer(integer: i32) -> Value {
    Value::Integer(integer)
}

fn set(elements: Vec<Value>) -> Value {
    Value::Set(Rc::new(SetValue::new(elements)))
}

fn tuple(elements: Vec<Value>) -> Value {
    Value::Tuple(elements.into())
}

fn interval(low: i32, high: i32) -> Value {
    Value::Interval(Interval { low, high })
}

fn function(pairs: Vec<(Value, Value)>) -> Value {
    let (domain, values) = pairs.into_iter().unzip();
    Value::Function(Rc::new(FunctionValue::over_listed(domain, values)))
}

fn function_over(low: i32, high: i32, values: Vec<Value>) -> Value {
    let interval = Interval { low, high };
    Value::Function(Rc::new(FunctionValue::over_interval(interval, values)))
}

fn printed(value: &Value) -> String {
    let normalized = value.deep_normalized().expect("TLC normalizes this value");
    normalized.print().expect("TLC prints this value")
}

fn print_error(value: &Value) -> String {
    let error = value
        .deep_normalized()
        .expect_err("TLC refuses to normalize this value");
    error.message().to_owned()
}

fn equality_error(left: &Value, right: &Value) -> String {
    let error = left.equals(right).expect_err("TLC refuses this equality");
    error.message().to_owned()
}

#[test]
fn strings_sort_in_the_order_they_were_interned() {
    let mut values = Values::new();
    let strings = set(vec![
        values.string("zq"),
        values.string("aq"),
        values.string("mq"),
    ]);
    assert_eq!(printed(&strings), r#"{"zq", "aq", "mq"}"#);
}

#[test]
fn a_tuple_and_a_function_over_its_indices_are_one_element() {
    let tuples = set(vec![
        tuple(vec![integer(1), integer(2)]),
        function_over(1, 2, vec![integer(1), integer(2)]),
        tuple(vec![]),
        tuple(vec![integer(3)]),
    ]);
    assert_eq!(printed(&tuples), "{<<>>, <<3>>, <<1, 2>>}");
}

#[test]
fn records_sort_by_size_then_by_field_names() {
    let mut values = Values::new();
    let bigger = values.record(&[("fz", integer(1)), ("fa", integer(2))]);
    let smaller = values.record(&[("fa", integer(1))]);
    assert_eq!(
        printed(&set(vec![bigger.clone(), smaller])),
        "{[fa |-> 1], [fz |-> 1, fa |-> 2]}"
    );
    assert_eq!(printed(&bigger), "[fz |-> 1, fa |-> 2]");
}

#[test]
fn functions_print_as_tuples_only_over_one_to_n() {
    let reversed = function(vec![(integer(3), integer(1)), (integer(1), integer(2))]);
    assert_eq!(printed(&reversed), "(1 :> 2 @@ 3 :> 1)");
    let sequence = function(vec![(integer(1), integer(1)), (integer(2), integer(2))]);
    assert_eq!(printed(&sequence), "<<1, 2>>");
    let shifted = function(vec![(integer(2), integer(1)), (integer(3), integer(2))]);
    assert_eq!(printed(&shifted), "(2 :> 1 @@ 3 :> 2)");
}

#[test]
fn functions_over_names_print_as_records() {
    let mut values = Values::new();
    let names = function(vec![
        (values.string("zq"), integer(0)),
        (values.string("aq"), integer(0)),
    ]);
    assert_eq!(printed(&names), "[zq |-> 0, aq |-> 0]");
    let spaced = function(vec![
        (values.string("a b"), integer(0)),
        (values.string("zq"), integer(0)),
    ]);
    assert_eq!(printed(&spaced), r#"("zq" :> 0 @@ "a b" :> 0)"#);
    let fairness = function(vec![
        (values.string("WF_x"), integer(0)),
        (values.string("zq"), integer(0)),
    ]);
    assert_eq!(printed(&fairness), r#"("zq" :> 0 @@ "WF_x" :> 0)"#);
    let underscore = function(vec![
        (values.string("_"), integer(0)),
        (values.string("zq"), integer(0)),
    ]);
    assert_eq!(printed(&underscore), r#"("_" :> 0 @@ "zq" :> 0)"#);
}

#[test]
fn strings_print_with_escapes() {
    let mut values = Values::new();
    assert_eq!(printed(&values.string("a\tb\\c")), r#""a\tb\\c""#);
}

#[test]
fn intervals_equal_to_sets_keep_the_first_written() {
    let sets = set(vec![
        interval(1, 3),
        set(vec![integer(1), integer(2), integer(3)]),
        interval(2, 1),
        set(vec![]),
    ]);
    assert_eq!(printed(&sets), "{{}, 1..3}");
    assert_eq!(printed(&set(vec![set(vec![]), interval(2, 1)])), "{{}}");
    let mixed = set(vec![
        interval(-1, 0),
        interval(5, 6),
        set(vec![integer(1), integer(2)]),
    ]);
    assert_eq!(printed(&mixed), "{-1..0, {1, 2}, 5..6}");
}

#[test]
fn the_empty_tuple_sorts_before_a_record() {
    let mut values = Values::new();
    let record = values.record(&[("fa", integer(1))]);
    assert_eq!(
        printed(&set(vec![tuple(vec![]), record])),
        "{<<>>, [fa |-> 1]}"
    );
}

#[test]
fn equal_functions_of_different_kinds() {
    let mut values = Values::new();
    let sequence = function(vec![(integer(1), integer(1)), (integer(2), integer(2))]);
    let pair = tuple(vec![integer(1), integer(2)]);
    assert!(pair.equals(&sequence).unwrap());
    let record = values.record(&[("fa", integer(1))]);
    let over_name = function(vec![(values.string("fa"), integer(1))]);
    assert!(record.equals(&over_name).unwrap());
    let empty_function = function(vec![]);
    assert!(tuple(vec![]).equals(&empty_function).unwrap());
}

#[test]
fn untyped_model_values_sort_first_and_equal_nothing_else() {
    let mut values = Values::new();
    let first = set(vec![values.model("M2"), values.model("M1"), integer(1)]);
    assert_eq!(printed(&first), "{M1, M2, 1}");
    let last = set(vec![integer(1), values.model("M2"), values.model("M1")]);
    assert_eq!(printed(&last), "{M1, M2, 1}");
    assert!(!values.model("M1").equals(&integer(1)).unwrap());
    assert!(!integer(1).equals(&values.model("M1")).unwrap());
    let typed = set(vec![
        values.model("p_2"),
        values.model("M1"),
        values.model("p_1"),
    ]);
    assert_eq!(printed(&typed), "{M1, p_1, p_2}");
    let untyped_first = set(vec![values.model("p_1"), values.model("M1")]);
    assert_eq!(printed(&untyped_first), "{M1, p_1}");
}

#[test]
fn sets_sort_by_size_then_elements() {
    let sets = set(vec![
        set(vec![integer(1), integer(2)]),
        set(vec![integer(3)]),
        set(vec![integer(0), integer(0), integer(1)]),
        set(vec![]),
    ]);
    assert_eq!(printed(&sets), "{{}, {3}, {0, 1}, {1, 2}}");
    let tuples = set(vec![
        tuple(vec![integer(1), integer(2)]),
        tuple(vec![integer(1)]),
        tuple(vec![integer(0), integer(5), integer(6)]),
    ]);
    assert_eq!(printed(&tuples), "{<<1>>, <<1, 2>>, <<0, 5, 6>>}");
    let booleans = set(vec![Value::Boolean(true), Value::Boolean(false)]);
    assert_eq!(printed(&booleans), "{FALSE, TRUE}");
    let functions = set(vec![
        function(vec![(integer(2), integer(0)), (integer(3), integer(0))]),
        tuple(vec![integer(0), integer(0)]),
        function(vec![(integer(0), integer(1)), (integer(1), integer(0))]),
    ]);
    assert_eq!(
        printed(&functions),
        "{(0 :> 1 @@ 1 :> 0), <<0, 0>>, (2 :> 0 @@ 3 :> 0)}"
    );
}

#[test]
fn comparing_values_of_two_kinds_fails_as_the_left_one() {
    let mut values = Values::new();
    let integer_then_string = set(vec![integer(1), values.string("aq")]);
    assert_eq!(
        print_error(&integer_then_string),
        "Attempted to compare string \"aq\" with non-string:\n1"
    );
    let string_then_integer = set(vec![values.string("aq"), integer(1)]);
    assert_eq!(
        print_error(&string_then_integer),
        "Attempted to compare integer 1 with non-integer:\n\"aq\""
    );
    let record = values.record(&[("fa", integer(1))]);
    assert_eq!(
        print_error(&set(vec![record, integer(1)])),
        "Attempted to compare integer 1 with non-integer:\n[fa |-> 1]"
    );
    let shifted = function(vec![(integer(2), integer(1)), (integer(3), integer(1))]);
    assert_eq!(
        print_error(&set(vec![shifted, integer(1)])),
        "Attempted to compare integer 1 with non-integer:\n(2 :> 1 @@ 3 :> 1)"
    );
    assert_eq!(
        print_error(&set(vec![Value::Boolean(true), integer(1)])),
        "Attempted to compare integer 1 with non-integer:\nTRUE"
    );
    assert_eq!(
        print_error(&set(vec![interval(1, 2), integer(1)])),
        "Attempted to compare integer 1 with non-integer:\n1..2"
    );
}

#[test]
fn equality_of_two_kinds_fails_as_the_left_one() {
    let mut values = Values::new();
    let one_tuple = tuple(vec![integer(1)]);
    let one_set = set(vec![integer(1)]);
    assert_eq!(
        equality_error(&one_tuple, &one_set),
        "Attempted to check equality of the function <<1>> with the value:\n{1}"
    );
    assert_eq!(
        equality_error(&one_set, &one_tuple),
        "Attempted to check equality of the set {1} with the value:\n<<1>>"
    );
    assert_eq!(
        equality_error(&integer(1), &values.string("aq")),
        "Attempted to check equality of integer 1 with non-integer:\n\"aq\""
    );
    assert_eq!(
        equality_error(&values.string("aq"), &integer(1)),
        "Attempted to check equality of string \"aq\" with non-string:\n1"
    );
    assert_eq!(
        equality_error(&Value::Boolean(true), &integer(1)),
        "Attempted to compare equality of boolean TRUE with non-boolean:\n1"
    );
    assert_eq!(
        equality_error(&one_set, &integer(1)),
        "Attempted to check equality of the set {1} with the value:\n1"
    );
    let record = values.record(&[("fa", integer(1))]);
    assert_eq!(
        equality_error(&record, &one_tuple),
        "Attempted to check equality of record:\n[fa |-> 1]\nwith non-record\n<<1>>"
    );
    assert_eq!(
        equality_error(&one_tuple, &record),
        "Attempted to compare an integer with non-integer:\n\"fa\"."
    );
}

#[test]
fn typed_model_values_refuse_other_kinds() {
    let mut values = Values::new();
    let typed = values.model("p_1");
    assert_eq!(
        print_error(&set(vec![typed.clone(), integer(1)])),
        "Attempted to compare the typed model value p_1 and the non-model value\n1"
    );
    assert_eq!(
        print_error(&set(vec![integer(1), typed.clone()])),
        "Attempted to compare the typed model value p_1 and non-model value\n1"
    );
    assert_eq!(
        equality_error(&typed, &integer(1)),
        "Attempted to check equality of typed model value p_1 and non-model value\n1"
    );
    assert_eq!(
        equality_error(&integer(1), &typed),
        "Attempted to check equality of the typed model value p_1 and the non-model value\n1"
    );
    let other_type = values.model("q_1");
    assert_eq!(
        print_error(&set(vec![typed.clone(), other_type.clone()])),
        "Attempted to compare the differently-typed model values q_1 and p_1"
    );
    assert_eq!(
        equality_error(&typed, &other_type),
        "Attempted to check equality of the differently-typed model values p_1 and q_1",
        "differently-typed model values refuse equality"
    );
}

#[test]
fn any_contains_every_value_and_refuses_comparison() {
    let mut values = Values::new();
    let any = Value::Infinite(InfiniteSet::Any);
    let naturals = Value::Infinite(InfiniteSet::Naturals);
    assert_eq!(any.print().expect("ANY prints"), "ANY", "ANY prints as ANY");
    assert!(
        any.contains(&integer(1)).expect("integer in ANY"),
        "ANY contains integers"
    );
    assert!(
        any.contains(&values.string("aq")).expect("string in ANY"),
        "ANY contains strings"
    );
    assert!(
        any.contains(&naturals).expect("Nat in ANY"),
        "ANY contains Nat"
    );
    assert!(
        any.contains(&values.model("p_1"))
            .expect("typed model in ANY"),
        "ANY contains typed model values"
    );
    assert_eq!(
        any.is_empty_set()
            .expect_err("TLC refuses to decide emptiness of ANY")
            .to_string(),
        "Shouldn't call isEmpty() on value ANY"
    );
    assert_eq!(
        equality_error(&any, &naturals),
        "Attempted to compare ANY with the value\nNat",
        "ANY = Nat fails with TLC message"
    );
    assert_eq!(
        equality_error(&any, &any),
        "Attempted to compare ANY with the value\nANY",
        "ANY = ANY fails with TLC message"
    );
}

#[test]
fn is_finite_matches_tlc_rules_and_errors() {
    let naturals = Value::Infinite(InfiniteSet::Naturals);
    let integers = Value::Infinite(InfiniteSet::Integers);
    let any = Value::Infinite(InfiniteSet::Any);
    let empty = set(vec![]);
    let one = set(vec![integer(1)]);
    let two = set(vec![integer(1), integer(2)]);

    assert!(
        one.is_finite().expect("listed set is finite"),
        "listed set is finite"
    );
    assert!(
        interval(1, 3).is_finite().expect("interval is finite"),
        "interval is finite"
    );
    assert!(
        !naturals.is_finite().expect("Nat is infinite"),
        "Nat is infinite"
    );
    assert!(
        !any.is_finite().expect("ANY is infinite"),
        "ANY is infinite"
    );
    assert!(
        Value::Sequences(Rc::new(empty.clone()))
            .is_finite()
            .expect("Seq({}) is finite"),
        "Seq({{}}) is finite"
    );
    assert!(
        !Value::Sequences(Rc::new(one.clone()))
            .is_finite()
            .expect("Seq({1}) is infinite"),
        "Seq({{1}}) is infinite"
    );
    assert!(
        Value::Lazy(Rc::new(LazySet::Functions {
            domain: naturals.clone(),
            range: empty,
        }))
        .is_finite()
        .expect("[Nat -> {}] is finite"),
        "[Nat -> {{}}] is finite"
    );
    assert!(
        Value::Lazy(Rc::new(LazySet::Functions {
            domain: naturals.clone(),
            range: one.clone(),
        }))
        .is_finite()
        .expect("[Nat -> {1}] is finite"),
        "[Nat -> {{1}}] is finite"
    );
    assert!(
        !Value::Lazy(Rc::new(LazySet::Functions {
            domain: naturals.clone(),
            range: two,
        }))
        .is_finite()
        .expect("[Nat -> {1, 2}] is infinite"),
        "[Nat -> {{1, 2}}] is infinite"
    );
    assert!(
        !Value::Lazy(Rc::new(LazySet::Difference(naturals.clone(), one)))
            .is_finite()
            .expect("Nat \\ {1} is infinite"),
        "Nat \\ {{1}} is infinite"
    );
    assert_eq!(
        Value::Lazy(Rc::new(LazySet::Intersection(naturals, integers)))
            .is_finite()
            .expect_err("Nat \\cap Int refuses is_finite")
            .message(),
        "Attempted to check if the set Nat \\cap Intis finite.",
        "Nat \\cap Int error matches TLC"
    );
    assert_eq!(
        integer(1)
            .is_finite()
            .expect_err("integer 1 refuses is_finite")
            .message(),
        "Attempted to check if the integer 1 is a finite set.",
        "integer is_finite error matches TLC"
    );
}

#[test]
fn integer_sets_normalize_in_signed_order_with_duplicate_extremes() {
    let mut numbers = vec![i32::MAX, i32::MIN, i32::MAX];
    numbers.extend((-1024..=1024).rev().flat_map(|number| [number, number]));
    numbers.push(i32::MIN);
    let values = set(numbers.into_iter().map(Value::Integer).collect());
    let normalized = values.enumerate().expect("integer set");
    let expected = [i32::MIN].into_iter().chain(-1024..=1024).chain([i32::MAX]);
    assert_eq!(normalized.len(), 2051);
    for (actual, expected) in normalized.iter().zip(expected) {
        assert!(matches!(actual, Value::Integer(value) if *value == expected));
    }
}
