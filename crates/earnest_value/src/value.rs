use num_bigint::{BigInt, Sign};
use rustc_hash::FxHashMap;
use serde_json::Value as Json;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// An interned name: a text value, or the name of a record field.
///
/// Only the [`Symbols`] that handed it out can turn it back into text. Two names from the same
/// `Symbols` are equal exactly when their text is equal. They sort in the order they were first
/// interned, so a `Symbols` made by [`Symbols::alphabetical`] sorts them by their text, in the
/// order of the code points, which is how a set, a map and a record are ordered everywhere.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Symbol(u32);

/// What one field of a model holds in one state.
///
/// An optional value has no wrapper: it is [`Value::Null`] when absent and the plain value when
/// present. A queue is a [`Value::Sequence`], an owned lock is its owner or `Null`, and a timer or a
/// request is the [`Value::Str`] naming its stage. Collections are shared, so a clone is cheap.
///
/// Values of two kinds sort in the order the kinds are listed here, except that a
/// [`Value::Big`] sorts among the [`Value::Int`]s by its size, so whole numbers sort as numbers.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Value {
    /// An absent optional value.
    Null,
    /// True or false.
    Bool(bool),
    /// A whole number that fits in 64 bits.
    Int(i64),
    /// A text value or an enum value.
    Str(Symbol),
    /// Named fields, sorted by name. Build one with [`Value::record`] to keep them sorted.
    Record(Arc<Vec<(Symbol, Value)>>),
    /// Distinct items in sorted order.
    Set(Arc<BTreeSet<Value>>),
    /// Keys in sorted order, each with one value.
    Map(Arc<BTreeMap<Value, Value>>),
    /// Items in the order they were added.
    Sequence(Arc<Vec<Value>>),
    /// A whole number that does not fit in 64 bits, which only a Quint model gives. Build one
    /// with [`Value::whole`], so that every number that fits is a [`Value::Int`].
    Big(Big),
}

/// A whole number outside 64 bits: what a Quint `int` holds past `-2^63` and `2^63 - 1`.
///
/// [`Value::whole`] is the only way to make one, so no `Big` holds a number that fits in an
/// `i64`, and a number has one value.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Big(Arc<BigInt>);

impl Big {
    /// The number.
    #[must_use]
    pub fn number(&self) -> &BigInt {
        &self.0
    }

    fn below_every_int(&self) -> bool {
        self.0.sign() == Sign::Minus
    }
}

impl Ord for Value {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Int(left), Self::Int(right)) => left.cmp(right),
            (Self::Str(left), Self::Str(right)) => left.cmp(right),
            (Self::Bool(left), Self::Bool(right)) => left.cmp(right),
            (Self::Null, Self::Null) => Ordering::Equal,
            (Self::Record(left), Self::Record(right)) => left.cmp(right),
            (Self::Set(left), Self::Set(right)) => left.cmp(right),
            (Self::Map(left), Self::Map(right)) => left.cmp(right),
            (Self::Sequence(left), Self::Sequence(right)) => left.cmp(right),
            (Self::Big(left), Self::Big(right)) => left.cmp(right),
            (Self::Big(big), Self::Int(_)) => {
                if big.below_every_int() {
                    Ordering::Less
                } else {
                    Ordering::Greater
                }
            }
            (Self::Int(_), Self::Big(big)) => {
                if big.below_every_int() {
                    Ordering::Greater
                } else {
                    Ordering::Less
                }
            }
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl PartialOrd for Value {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Value {
    fn rank(&self) -> u8 {
        match self {
            Self::Null => 0,
            Self::Bool(_) => 1,
            Self::Int(_) | Self::Big(_) => 2,
            Self::Str(_) => 3,
            Self::Record(_) => 4,
            Self::Set(_) => 5,
            Self::Map(_) => 6,
            Self::Sequence(_) => 7,
        }
    }

    /// `number` as a value: a [`Value::Int`] when it fits in 64 bits, a [`Value::Big`] when
    /// it does not.
    #[must_use]
    pub fn whole(number: BigInt) -> Self {
        i64::try_from(&number).map_or_else(|_| Self::Big(Big(Arc::new(number))), Self::Int)
    }

    /// The whole number this value is, of any size. `None` when it is not a number.
    #[must_use]
    pub fn whole_number(&self) -> Option<BigInt> {
        match self {
            Self::Int(number) => Some(BigInt::from(*number)),
            Self::Big(big) => Some(big.number().clone()),
            Self::Null
            | Self::Bool(_)
            | Self::Str(_)
            | Self::Record(_)
            | Self::Set(_)
            | Self::Map(_)
            | Self::Sequence(_) => None,
        }
    }

    /// A record of `fields`, in any order. Two records with the same fields are equal however
    /// they were listed.
    #[must_use]
    pub fn record(mut fields: Vec<(Symbol, Self)>) -> Self {
        fields.sort_by_key(|(name, _)| *name);
        Self::Record(Arc::new(fields))
    }

    /// A set holding `items`.
    #[must_use]
    pub fn set(items: BTreeSet<Self>) -> Self {
        Self::Set(Arc::new(items))
    }

    /// A map holding `entries`.
    #[must_use]
    pub fn map(entries: BTreeMap<Self, Self>) -> Self {
        Self::Map(Arc::new(entries))
    }

    /// A sequence or a queue holding `items`, first item first.
    #[must_use]
    pub fn sequence(items: Vec<Self>) -> Self {
        Self::Sequence(Arc::new(items))
    }

    /// The value of the record field `name`. `None` when this is not a record or the record has
    /// no such field.
    #[must_use]
    pub fn field(&self, name: Symbol) -> Option<&Self> {
        match self {
            Self::Record(fields) => fields
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value),
            Self::Null
            | Self::Bool(_)
            | Self::Int(_)
            | Self::Big(_)
            | Self::Str(_)
            | Self::Set(_)
            | Self::Map(_)
            | Self::Sequence(_) => None,
        }
    }
}

/// Every name one model uses, and the way its values are printed.
///
/// A [`Symbol`] means something only to the `Symbols` that made it. Keep one per model and pass it
/// along with the model's values.
#[derive(Clone, Debug, Default)]
pub struct Symbols {
    names: Vec<String>,
    ids: FxHashMap<String, Symbol>,
    notation: Notation,
}

/// The way [`Symbols::show`], [`Symbols::plain`] and [`Symbols::json`] write a value: earnest's
/// own, or the language the model was read from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Notation {
    /// `{a, b}` for a set, `{k -> v}` for a map and `{name: value}` for a record.
    #[default]
    Earnest,
    /// Quint's, as its REPL writes values: `Set(a, b)`, `Map(k -> v)` and `{ name: value }`,
    /// with the records [`Quint`] names written as tuples and variants.
    Quint(Quint),
}

/// Which records a model read from Quint holds for a Quint tuple or variant, so
/// [`Notation::Quint`] writes them as Quint does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quint {
    /// A record of the fields `_1` to `_n` is the tuple `(a, b)`, `()` when it has none. In JSON
    /// it is `{"#tup": [a, b]}`, as Quint's ITF traces write it.
    pub tuples: bool,
    /// A record of the fields `tag`, a text, and `value` is the variant `Tag(value)`, or `Tag`
    /// when its value is the empty tuple. In JSON it is `{"tag": "Tag", "value": value}`.
    pub variants: bool,
}

enum Shape<'v> {
    Tuple(Vec<&'v Value>),
    Variant(Symbol, &'v Value),
}

const TUPLE_ITEMS_START_WITH: char = '_';
const VARIANT_TAG: &str = "tag";
const VARIANT_VALUE: &str = "value";
const ITF_TUPLE: &str = "#tup";
const ITF_BIG: &str = "#bigint";

impl Symbols {
    /// The name for `text`. Interning the same text again gives the same name back.
    pub fn intern(&mut self, text: &str) -> Symbol {
        if let Some(found) = self.ids.get(text) {
            return *found;
        }
        let symbol = Symbol(u32::try_from(self.names.len()).unwrap_or(u32::MAX));
        self.names.push(text.to_owned());
        self.ids.insert(text.to_owned(), symbol);
        symbol
    }

    /// A `Symbols` that holds the same texts with the names handed out in the order of their
    /// code points, which is the order of Rust's `str` and of the UTF-8 bytes.
    ///
    /// Intern every text into the result in any order and all the names sort by their text, so
    /// the order of a set, of a map's keys and of a record's fields does not depend on the order
    /// the texts were first met in. Names of the old `Symbols` mean something else in the new
    /// one; intern the texts again.
    #[must_use]
    pub fn alphabetical(&self) -> Self {
        let mut texts: Vec<&String> = self.names.iter().collect();
        texts.sort();
        let mut sorted = Self {
            notation: self.notation,
            ..Self::default()
        };
        for text in texts {
            sorted.intern(text);
        }
        sorted
    }

    /// The same names, with values printed in `notation`. A model keeps
    /// [`Notation::Earnest`] unless its reader says otherwise.
    #[must_use]
    pub fn written_in(self, notation: Notation) -> Self {
        Self { notation, ..self }
    }

    /// The way values are printed.
    #[must_use]
    pub fn notation(&self) -> Notation {
        self.notation
    }

    fn shape<'v>(&self, fields: &'v [(Symbol, Value)]) -> Option<Shape<'v>> {
        let Notation::Quint(quint) = self.notation else {
            return None;
        };
        if quint.variants
            && let [(first, Value::Str(tag)), (second, inner)] = fields
            && self.name(*first) == VARIANT_TAG
            && self.name(*second) == VARIANT_VALUE
        {
            return Some(Shape::Variant(*tag, inner));
        }
        if !quint.tuples {
            return None;
        }
        let mut items: Vec<Option<&Value>> = vec![None; fields.len()];
        for (name, inner) in fields {
            let position: usize = self
                .name(*name)
                .strip_prefix(TUPLE_ITEMS_START_WITH)
                .filter(|digits| !digits.starts_with('0'))?
                .parse()
                .ok()?;
            let slot = items.get_mut(position.checked_sub(1)?)?;
            *slot = Some(inner);
        }
        items
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .map(Shape::Tuple)
    }

    /// Every text interned so far, in the order the names were handed out.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    /// The name for `text` if it was interned before. Unlike [`Symbols::intern`], it adds
    /// nothing.
    #[must_use]
    pub fn find(&self, text: &str) -> Option<Symbol> {
        self.ids.get(text).copied()
    }

    /// The text behind `symbol`. Empty when `symbol` came from a different `Symbols` that holds more
    /// names than this one.
    #[must_use]
    pub fn name(&self, symbol: Symbol) -> &str {
        usize::try_from(symbol.0)
            .ok()
            .and_then(|index| self.names.get(index))
            .map_or("", String::as_str)
    }

    /// `value` as the text report prints it: `"text"`, `12`, `true`, `null`, `{a, b}` for a set,
    /// `[a, b]` for a sequence or queue, `{k -> v}` for a map and `{name: value}` for a record,
    /// or in Quint's forms when the [`Notation`] is [`Notation::Quint`].
    ///
    /// A text value stays on one line and can be read back: inside the quotes `"` is `\"`, `\`
    /// is `\\`, a line feed is `\n`, a carriage return `\r`, a tab `\t`, and any other
    /// control character or line separator is `\u{...}` with its code in hexadecimal.
    #[must_use]
    pub fn show(&self, value: &Value) -> String {
        let mut out = String::new();
        self.write(value, &mut out);
        out
    }

    /// `value` as a chart label prints it: a text value loses its quotes, and everything else is
    /// as [`Symbols::show`] prints it.
    #[must_use]
    pub fn plain(&self, value: &Value) -> String {
        match value {
            Value::Str(symbol) => self.name(*symbol).to_owned(),
            Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Big(_)
            | Value::Record(_)
            | Value::Set(_)
            | Value::Map(_)
            | Value::Sequence(_) => self.show(value),
        }
    }

    fn write(&self, value: &Value, out: &mut String) {
        match value {
            Value::Null => out.push_str("null"),
            Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Value::Int(number) => out.push_str(&number.to_string()),
            Value::Big(big) => out.push_str(&big.number().to_string()),
            Value::Str(symbol) => write_quoted(self.name(*symbol), out),
            Value::Record(fields) => match self.shape(fields) {
                Some(Shape::Tuple(items)) => {
                    write_listed(out, "(", items.into_iter().map(|item| self.show(item)), ")");
                }
                Some(Shape::Variant(tag, inner)) => {
                    out.push_str(self.name(tag));
                    if !matches!(self.shape_of(inner), Some(Shape::Tuple(items)) if items.is_empty())
                    {
                        write_listed(out, "(", std::iter::once(self.show(inner)), ")");
                    }
                }
                None if fields.is_empty() => out.push_str("{}"),
                None => {
                    let shown = fields
                        .iter()
                        .map(|(name, inner)| format!("{}: {}", self.name(*name), self.show(inner)));
                    let (open, close) = self.braces();
                    write_listed(out, open, shown, close);
                }
            },
            Value::Set(items) => {
                let open = if self.is_quint() { "Set(" } else { "{" };
                let close = if self.is_quint() { ")" } else { "}" };
                write_listed(out, open, items.iter().map(|item| self.show(item)), close);
            }
            Value::Map(entries) => {
                let shown = entries
                    .iter()
                    .map(|(key, inner)| format!("{} -> {}", self.show(key), self.show(inner)));
                let open = if self.is_quint() { "Map(" } else { "{" };
                let close = if self.is_quint() { ")" } else { "}" };
                write_listed(out, open, shown, close);
            }
            Value::Sequence(items) => {
                write_listed(out, "[", items.iter().map(|item| self.show(item)), "]");
            }
        }
    }

    /// `value` as the JSON output holds it: a set and a sequence are arrays, a map is an array
    /// of `[key, value]` pairs and a record is an object. In [`Notation::Quint`] a tuple is
    /// `{"#tup": [...]}`, as Quint's ITF traces write it. A [`Value::Big`] is
    /// `{"#bigint": "digits"}`, as ITF writes every integer, since a JSON number past 64 bits
    /// is not read back exactly.
    #[must_use]
    pub fn json(&self, value: &Value) -> Json {
        match value {
            Value::Null => Json::Null,
            Value::Bool(flag) => Json::Bool(*flag),
            Value::Int(number) => Json::from(*number),
            Value::Big(big) => Json::Object(
                [(ITF_BIG.to_owned(), Json::String(big.number().to_string()))]
                    .into_iter()
                    .collect(),
            ),
            Value::Str(symbol) => Json::String(self.name(*symbol).to_owned()),
            Value::Record(fields) => match self.shape(fields) {
                Some(Shape::Tuple(items)) => Json::Object(
                    [(
                        ITF_TUPLE.to_owned(),
                        Json::Array(items.into_iter().map(|item| self.json(item)).collect()),
                    )]
                    .into_iter()
                    .collect(),
                ),
                Some(Shape::Variant(_, _)) | None => Json::Object(
                    fields
                        .iter()
                        .map(|(name, inner)| (self.name(*name).to_owned(), self.json(inner)))
                        .collect(),
                ),
            },
            Value::Set(items) => Json::Array(items.iter().map(|item| self.json(item)).collect()),
            Value::Map(entries) => Json::Array(
                entries
                    .iter()
                    .map(|(key, inner)| Json::Array(vec![self.json(key), self.json(inner)]))
                    .collect(),
            ),
            Value::Sequence(items) => {
                Json::Array(items.iter().map(|item| self.json(item)).collect())
            }
        }
    }
}

impl Symbols {
    fn is_quint(&self) -> bool {
        matches!(self.notation, Notation::Quint(_))
    }

    fn braces(&self) -> (&'static str, &'static str) {
        if self.is_quint() {
            ("{ ", " }")
        } else {
            ("{", "}")
        }
    }

    fn shape_of<'v>(&self, value: &'v Value) -> Option<Shape<'v>> {
        match value {
            Value::Record(fields) => self.shape(fields),
            Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Big(_)
            | Value::Str(_)
            | Value::Set(_)
            | Value::Map(_)
            | Value::Sequence(_) => None,
        }
    }
}

fn write_quoted(text: &str, out: &mut String) {
    out.push('"');
    for letter in text.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if other.is_control() || matches!(other, '\u{2028}' | '\u{2029}') => {
                out.extend(other.escape_unicode());
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

fn write_listed(out: &mut String, open: &str, items: impl Iterator<Item = String>, close: &str) {
    out.push_str(open);
    for (index, item) in items.enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&item);
    }
    out.push_str(close);
}
