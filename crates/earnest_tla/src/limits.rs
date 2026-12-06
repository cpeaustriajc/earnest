use earnest_ir::{Expression, Model};
use earnest_value::{BigInt, Domain, Symbols, Value};

#[derive(Default)]
struct Found {
    widest: Option<BigInt>,
    text: Option<String>,
}

impl Found {
    fn number(&mut self, number: i64) {
        if i32::try_from(number).is_err() {
            self.wide(&BigInt::from(number));
        }
    }

    fn wide(&mut self, number: &BigInt) {
        if self
            .widest
            .as_ref()
            .is_none_or(|known| number.magnitude() > known.magnitude())
        {
            self.widest = Some(number.clone());
        }
    }

    fn name(&mut self, symbols: &Symbols, symbol: earnest_value::Symbol) {
        let text = symbols.name(symbol);
        if !text.is_ascii() && self.text.is_none() {
            self.text = Some(text.to_owned());
        }
    }

    fn value(&mut self, symbols: &Symbols, value: &Value) {
        match value {
            Value::Int(number) => self.number(*number),
            Value::Big(big) => self.wide(big.number()),
            Value::Str(symbol) => self.name(symbols, *symbol),
            Value::Record(fields) => {
                for (name, inner) in fields.iter() {
                    self.name(symbols, *name);
                    self.value(symbols, inner);
                }
            }
            Value::Set(items) => {
                for item in items.iter() {
                    self.value(symbols, item);
                }
            }
            Value::Sequence(items) => {
                for item in items.iter() {
                    self.value(symbols, item);
                }
            }
            Value::Map(entries) => {
                for (key, inner) in entries.iter() {
                    self.value(symbols, key);
                    self.value(symbols, inner);
                }
            }
            _ => {}
        }
    }

    fn domain(&mut self, symbols: &Symbols, domain: &Domain) {
        match domain {
            Domain::Int { low, high } => {
                self.number(*low);
                self.number(*high);
            }
            Domain::OneOf(values) => {
                for value in values {
                    self.value(symbols, value);
                }
            }
            Domain::Optional(inner) | Domain::Set(inner) => self.domain(symbols, inner),
            Domain::Record(fields) => {
                for (name, inner) in fields {
                    self.name(symbols, *name);
                    self.domain(symbols, inner);
                }
            }
            Domain::Map(key, value) => {
                self.domain(symbols, key);
                self.domain(symbols, value);
            }
            Domain::Sequence { item, .. } => self.domain(symbols, item),
            _ => {}
        }
    }

    fn expression(&mut self, symbols: &Symbols, expression: &Expression) {
        match expression {
            Expression::Const(value) => self.value(symbols, value),
            Expression::Apply(_, arguments) => {
                for each in arguments {
                    self.expression(symbols, each);
                }
            }
            Expression::And(left, right) | Expression::Or(left, right) => {
                self.expression(symbols, left);
                self.expression(symbols, right);
            }
            Expression::Choose(test, yes, no) => {
                for part in [test, yes, no] {
                    self.expression(symbols, part);
                }
            }
            Expression::Bind { value, body, .. } => {
                self.expression(symbols, value);
                self.expression(symbols, body);
            }
            Expression::Record(fields) => {
                for (name, inner) in fields {
                    self.name(symbols, *name);
                    self.expression(symbols, inner);
                }
            }
            Expression::Get(inner, name) => {
                self.name(symbols, *name);
                self.expression(symbols, inner);
            }
            Expression::With(base, changes) => {
                self.expression(symbols, base);
                for (name, inner) in changes {
                    self.name(symbols, *name);
                    self.expression(symbols, inner);
                }
            }
            Expression::SetOf(items) | Expression::SequenceOf(items) => {
                for item in items {
                    self.expression(symbols, item);
                }
            }
            Expression::MapOf(entries) => {
                for (key, inner) in entries {
                    self.expression(symbols, key);
                    self.expression(symbols, inner);
                }
            }
            Expression::Sweep { source, body, .. } => {
                self.expression(symbols, source);
                self.expression(symbols, body);
            }
            _ => {}
        }
    }
}

/// The reasons TLC can't confirm `model`, from what the model declares: the largest number
/// outside TLC's 32-bit integers, and a text that is not ASCII. Each reason is one sentence.
/// A number the model computes is known only by running the search; see
/// [`BEYOND_32_BITS_COMPUTED`].
pub(crate) fn declared(model: &Model) -> Vec<String> {
    let symbols = &model.symbols;
    let mut found = Found::default();
    for field in &model.fields {
        found.domain(symbols, &field.domain);
        for start in &field.starts {
            found.value(symbols, start);
        }
    }
    for action in &model.actions {
        for input in &action.inputs {
            found.domain(symbols, &input.domain);
            for value in &input.values {
                found.value(symbols, value);
            }
        }
        found.expression(symbols, action.guard.expression());
        for update in action.updates.iter().flatten() {
            found.expression(symbols, update.expression());
        }
    }
    for rule in &model.rules {
        found.expression(symbols, rule.holds.expression());
    }
    for end in &model.ends {
        found.expression(symbols, end.when.expression());
    }
    let mut reasons = Vec::new();
    if let Some(number) = found.widest {
        reasons.push(format!(
            "the model declares the number {number}, and TLC's integers hold 32 bits, from \
             -2147483648 to 2147483647"
        ));
    }
    if let Some(text) = found.text {
        reasons.push(format!(
            "the model has the text \"{text}\", which is not ASCII, and TLC compares some texts \
             above ASCII as equal when it counts states"
        ));
    }
    reasons
}

/// The sentence for a number the search computed outside 32 bits: TLC's integers can't hold it.
pub const BEYOND_32_BITS_COMPUTED: &str = "the search computed a number outside 32 bits, and \
    TLC's integers hold 32 bits, from -2147483648 to 2147483647";
