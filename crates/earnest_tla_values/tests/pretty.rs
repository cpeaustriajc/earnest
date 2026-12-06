//! `pretty` against layouts TLC 1.8.0 printed; the evaluator's probes check many more.

use earnest_tla_values::pretty;

#[test]
fn a_value_that_fits_stays_on_its_line() {
    assert_eq!(pretty("{1, 2, 3}"), "{1, 2, 3}");
}

#[test]
fn a_long_tuple_puts_each_element_on_a_line() {
    let text =
        r#"<<"one long element", "two long element", "three long element", "four long element">>"#;
    let expected = "<< \"one long element\",\n   \"two long element\",\n   \"three long element\",\n   \"four long element\" >>";
    assert_eq!(pretty(text), expected);
}

#[test]
fn text_tlc_cannot_read_back_stays_as_it_is() {
    let model_values = (1..=20)
        .map(|i| format!("p_{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!("{{{model_values}}}");
    assert_eq!(pretty(&text), text);
    assert_eq!(pretty("SUBSET (1..7)"), "SUBSET (1..7)");
}
