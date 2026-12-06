use crate::ids::Ids;
use crate::lexer::lex;
use crate::parser::parse;
use std::cell::Cell;

thread_local! {
    static READINGS: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn count_reading() {
    READINGS.with(|readings| readings.set(readings.get() + 1));
}

fn block_of(lines: usize, value: impl Fn(usize) -> String) -> String {
    let mut text = String::from(
        "module Nested {\n  var a: int\n  pure def f(x: int, y: int): int = x + y\n  action init = a' = 0\n  action step = {\n",
    );
    for line in 0..lines {
        text.push_str("    val v");
        text.push_str(&line.to_string());
        text.push_str(" = ");
        text.push_str(&value(line));
        text.push('\n');
    }
    text.push_str("    val x = v0 > 0 and v1 > 0\n");
    text.push_str("    all { a < 2, x or not(x), a' = a + 1 }\n  }\n  val Low = a <= 2\n}\n");
    text
}

fn readings_of(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let lexed = lex(&chars);
    let mut ids = Ids::default();
    let source = ids.source("/m/a.qnt");
    READINGS.with(|readings| readings.set(0));
    let parsed = parse(&lexed.tokens, &mut ids, source);
    assert!(parsed.is_ok(), "the block is read:\n{text}");
    READINGS.with(Cell::get)
}

#[test]
fn a_block_of_value_lines_ending_in_an_infix_value_is_read_a_number_of_times_in_line_with_its_length()
 {
    let sum = |line: usize| format!("a + {line}");
    let counts: Vec<usize> = [8, 12, 16]
        .into_iter()
        .map(|lines| readings_of(&block_of(lines, sum)))
        .collect();
    assert!(
        counts[2] - counts[1] <= counts[1] - counts[0] && counts[2] <= 2 * 18,
        "readings for 8, 12 and 16 lines: {counts:?}"
    );
}
