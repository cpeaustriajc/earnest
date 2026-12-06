use crate::helper::Helper;
use crate::kind::Kind;
use crate::names::Names;
use earnest_ir::{
    Expression, MapOperator, Math, Operator, Order, SequenceOperator, SetOperator, Shelf, Sweep,
};
use earnest_value::{Domain, IntType, Notation, Symbol, Symbols, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const NULL: &str = "<<>>";
const AND: &str = "/\\";
const OR: &str = "\\/";

#[derive(Clone, Debug)]
pub(crate) struct Written {
    pub(crate) text: String,
    pub(crate) kind: Kind,
    pub(crate) sound: Option<String>,
}

impl Written {
    fn new(text: String, kind: Kind) -> Self {
        Self {
            text,
            kind,
            sound: None,
        }
    }

    fn needing(mut self, needed: impl IntoIterator<Item = Option<String>>) -> Self {
        let all: Vec<String> = needed.into_iter().flatten().collect();
        self.sound = all_of(&all);
        self
    }

    fn truth(text: String) -> Self {
        Self::new(text, Kind::Bool)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Variable {
    pub(crate) name: String,
    pub(crate) kind: Kind,
}

#[derive(Debug)]
struct Local {
    slot: usize,
    name: String,
    kind: Kind,
}

#[derive(Debug)]
pub(crate) struct Scope {
    names: Names,
    locals: Vec<Local>,
}

impl Scope {
    pub(crate) fn new(module: &Names) -> Self {
        Self {
            names: module.clone(),
            locals: Vec::new(),
        }
    }

    pub(crate) fn claim(&mut self, wanted: &str) -> String {
        self.names.claim(wanted)
    }

    pub(crate) fn bind(&mut self, slot: usize, wanted: &str, kind: Kind) -> String {
        let name = self.claim(wanted);
        self.locals.push(Local {
            slot,
            name: name.clone(),
            kind,
        });
        name
    }

    fn release(&mut self) {
        self.locals.pop();
    }

    fn find(&self, slot: usize) -> Option<&Local> {
        self.locals.iter().rev().find(|local| local.slot == slot)
    }
}

pub(crate) fn number(number: i64) -> String {
    if number < 0 {
        format!("({number})")
    } else {
        number.to_string()
    }
}

pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn listed(open: &str, items: &[String], close: &str) -> String {
    format!("{open}{}{close}", items.join(", "))
}

fn tuple_of(items: &[String]) -> String {
    let inner = items.join(", ");
    if inner.starts_with('<') || inner.ends_with('>') {
        format!("<< {inner} >>")
    } else {
        format!("<<{inner}>>")
    }
}

pub(crate) fn set_of(items: &[String]) -> String {
    listed("{", items, "}")
}

fn record_text(fields: &[(String, String)]) -> String {
    if fields.is_empty() {
        return NULL.to_owned();
    }
    let all: Vec<String> = fields
        .iter()
        .map(|(label, text)| format!("{label} |-> {text}"))
        .collect();
    listed("[", &all, "]")
}

#[derive(Debug)]
pub(crate) struct Scribe<'a> {
    symbols: &'a Symbols,
    variables: Vec<Variable>,
    labels: BTreeMap<Symbol, String>,
    label_names: Names,
    in_tlc_order: bool,
    tuple_items: Vec<Symbol>,
}

impl<'a> Scribe<'a> {
    pub(crate) fn new(symbols: &'a Symbols, variables: Vec<Variable>, labels: Names) -> Self {
        Self {
            symbols,
            variables,
            labels: BTreeMap::new(),
            label_names: labels,
            in_tlc_order: false,
            tuple_items: Vec::new(),
        }
    }

    pub(crate) fn variables(&self) -> &[Variable] {
        &self.variables
    }

    pub(crate) fn label_written(&self, text: &str) -> Option<String> {
        let name = self.symbols.find(text)?;
        self.labels.get(&name).cloned()
    }

    fn label(&mut self, name: Symbol) -> String {
        if let Some(known) = self.labels.get(&name) {
            return known.clone();
        }
        let label = self.label_names.claim(self.symbols.name(name));
        self.labels.insert(name, label.clone());
        label
    }

    pub(crate) fn value(&mut self, value: &Value, kind: &Kind) -> String {
        if let Kind::Optional(inner) = kind {
            return match value {
                Value::Null => NULL.to_owned(),
                present => tuple_of(&[self.value(present, inner)]),
            };
        }
        match value {
            Value::Null => NULL.to_owned(),
            Value::Bool(true) => "TRUE".to_owned(),
            Value::Bool(false) => "FALSE".to_owned(),
            Value::Int(found) => number(*found),
            Value::Big(big) if big.number().sign() == earnest_value::Sign::Minus => {
                format!("({})", big.number())
            }
            Value::Big(big) => big.number().to_string(),
            Value::Str(text) => quoted(self.symbols.name(*text)),
            Value::Record(fields) => {
                let all: Vec<(String, String)> = fields
                    .iter()
                    .map(|(name, inner)| (self.label(*name), self.value(inner, &kind.field(*name))))
                    .collect();
                record_text(&all)
            }
            Value::Set(items) => listed("{", &self.values(items.iter(), &kind.item()), "}"),
            Value::Sequence(items) => tuple_of(&self.values(items.iter(), &kind.item())),
            Value::Map(entries) => {
                let keys = self.values(entries.keys(), &kind.key());
                let values = self.values(entries.values(), &kind.value());
                let all: Vec<(String, String)> = keys.into_iter().zip(values).collect();
                map_text(&all)
            }
            _ => unknown("a value of a kind added after it was written").text,
        }
    }

    pub(crate) fn values<'v>(
        &mut self,
        values: impl Iterator<Item = &'v Value>,
        kind: &Kind,
    ) -> Vec<String> {
        values.map(|value| self.value(value, kind)).collect()
    }

    pub(crate) fn within(&mut self, subject: &str, domain: &Domain, scope: &mut Scope) -> String {
        match domain {
            Domain::Bool => format!("({subject} \\in BOOLEAN)"),
            Domain::Int { low, high } => {
                format!("({subject} \\in {}..{})", number(*low), number(*high))
            }
            Domain::OneOf(values) => {
                let kind = Kind::of_values(values.iter());
                let all = self.values(values.iter(), &kind);
                format!("({subject} \\in {})", listed("{", &all, "}"))
            }
            Domain::Optional(inner) => {
                let present = self.within(&format!("{subject}[1]"), inner, scope);
                format!("(({subject} = {NULL}) \\/ {present})")
            }
            Domain::Record(fields) => {
                let mut all = Vec::with_capacity(fields.len());
                for (name, inner) in fields {
                    let label = self.label(*name);
                    all.push(self.within(&format!("{subject}.{label}"), inner, scope));
                }
                every_one(&all)
            }
            Domain::Set(item) => {
                let each = scope.claim("item");
                let fits = self.within(&each, item, scope);
                format!("(\\A {each} \\in {subject} : {fits})")
            }
            Domain::Map(key, value) => {
                let each = scope.claim("key");
                let key_fits = self.within(&each, key, scope);
                let value_fits = self.within(&format!("{subject}[{each}]"), value, scope);
                format!("(\\A {each} \\in DOMAIN {subject} : ({key_fits} /\\ {value_fits}))")
            }
            Domain::Sequence { item, max } => {
                let each = scope.claim("index");
                let fits = self.within(&format!("{subject}[{each}]"), item, scope);
                format!(
                    "((Len({subject}) <= {max}) /\\ (\\A {each} \\in DOMAIN {subject} : {fits}))"
                )
            }
            Domain::Any => "TRUE".to_owned(),
            _ => unknown("a declaration of a kind added after it was written").text,
        }
    }

    pub(crate) fn expression(&mut self, expression: &Expression, scope: &mut Scope) -> Written {
        match expression {
            Expression::Const(value) => {
                let kind = Kind::of_value(value);
                Written::new(self.value(value, &kind), kind)
            }
            Expression::Field(position) => match self.variables.get(*position) {
                Some(variable) => Written::new(variable.name.clone(), variable.kind.clone()),
                None => unknown("a state field the model does not have"),
            },
            Expression::Local(slot) => match scope.find(*slot) {
                Some(local) => Written::new(local.name.clone(), local.kind.clone()),
                None => unknown("a local value that nothing binds"),
            },
            Expression::Apply(operator, arguments) => self.apply(*operator, arguments, scope),
            Expression::And(left, right) => self.both(left, AND, right, scope),
            Expression::Or(left, right) => self.both(left, OR, right, scope),
            Expression::Choose(test, yes, no) => {
                let tested = self.expression(test, scope);
                let first = self.expression(yes, scope);
                let second = self.expression(no, scope);
                let branches = (first.sound.is_some() || second.sound.is_some()).then(|| {
                    format!(
                        "(IF {} THEN {} ELSE {})",
                        tested.text,
                        first.sound.as_deref().unwrap_or("TRUE"),
                        second.sound.as_deref().unwrap_or("TRUE")
                    )
                });
                Written::new(
                    format!(
                        "(IF {} THEN {} ELSE {})",
                        tested.text, first.text, second.text
                    ),
                    first.kind.join(&second.kind),
                )
                .needing([tested.sound, branches])
            }
            Expression::Bind { slot, value, body } => {
                let bound = self.expression(value, scope);
                let name = scope.bind(*slot, "local", bound.kind.clone());
                let inner = self.expression(body, scope);
                scope.release();
                let later = inner
                    .sound
                    .as_ref()
                    .map(|needed| format!("(LET {name} == {} IN {needed})", bound.text));
                Written::new(
                    format!("(LET {name} == {} IN {})", bound.text, inner.text),
                    inner.kind,
                )
                .needing([bound.sound, later])
            }
            Expression::Get(inner, name) => {
                let record = self.expression(inner, scope);
                let label = self.label(*name);
                Written::new(format!("{}.{label}", record.text), record.kind.field(*name))
                    .needing([record.sound])
            }
            other => self.built(other, scope),
        }
    }

    fn built(&mut self, expression: &Expression, scope: &mut Scope) -> Written {
        match expression {
            Expression::Record(fields) => {
                let written = self.named(fields, scope);
                let kind = Kind::Record(kinds_of(&written));
                let needed: Vec<Option<String>> =
                    written.iter().map(|(_, each)| each.sound.clone()).collect();
                Written::new(record_text(&self.labelled(&written)), kind).needing(needed)
            }
            Expression::With(base, changes) => self.with(base, changes, scope),
            Expression::SetOf(items) => {
                let all = self.each(items, scope);
                Written::new(listed("{", &texts_of(&all), "}"), Kind::set(joined(&all)))
                    .needing(needs_of(&all))
            }
            Expression::SequenceOf(items) => {
                let all = self.each(items, scope);
                Written::new(tuple_of(&texts_of(&all)), Kind::sequence(joined(&all)))
                    .needing(needs_of(&all))
            }
            Expression::MapOf(entries) => {
                let mut keys = Vec::with_capacity(entries.len());
                let mut values = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    keys.push(self.expression(key, scope));
                    values.push(self.expression(value, scope));
                }
                let kind = Kind::map(joined(&keys), joined(&values));
                let all: Vec<(String, String)> =
                    texts_of(&keys).into_iter().zip(texts_of(&values)).collect();
                let needed: Vec<Option<String>> = needs_of(&keys)
                    .into_iter()
                    .chain(needs_of(&values))
                    .collect();
                Written::new(map_text(&all), kind).needing(needed)
            }
            Expression::Sweep {
                sweep,
                shelf,
                slot,
                source,
                body,
            } => self.sweep((*sweep, *shelf), *slot, source, body, scope),
            Expression::Fold {
                shelf,
                source,
                start,
                total,
                item,
                body,
            } => self.fold((*shelf, source), start, (*total, *item), body, scope),
            _ => unknown("an expression of a kind added after it was written"),
        }
    }

    fn both(
        &mut self,
        left: &Expression,
        sign: &str,
        right: &Expression,
        scope: &mut Scope,
    ) -> Written {
        let first = self.expression(left, scope);
        let second = self.expression(right, scope);
        let later = second.sound.as_ref().map(|needed| {
            if sign == AND {
                format!("((~{}) {OR} {needed})", first.text)
            } else {
                format!("({} {OR} {needed})", first.text)
            }
        });
        Written::truth(format!("({} {sign} {})", first.text, second.text))
            .needing([first.sound, later])
    }

    fn each(&mut self, items: &[Expression], scope: &mut Scope) -> Vec<Written> {
        items
            .iter()
            .map(|item| self.expression(item, scope))
            .collect()
    }

    fn named(
        &mut self,
        fields: &[(Symbol, Expression)],
        scope: &mut Scope,
    ) -> Vec<(Symbol, Written)> {
        fields
            .iter()
            .map(|(name, inner)| (*name, self.expression(inner, scope)))
            .collect()
    }

    fn labelled(&mut self, fields: &[(Symbol, Written)]) -> Vec<(String, String)> {
        fields
            .iter()
            .map(|(name, written)| (self.label(*name), written.text.clone()))
            .collect()
    }

    fn with(
        &mut self,
        base: &Expression,
        changes: &[(Symbol, Expression)],
        scope: &mut Scope,
    ) -> Written {
        let on = self.expression(base, scope);
        let replaced = self.named(changes, scope);
        if replaced.is_empty() {
            return on;
        }
        let known = match &on.kind {
            Kind::Record(fields) => Some(fields.clone()),
            _ => None,
        };
        let kind = if on.kind == Kind::Unknown {
            Kind::Unknown
        } else {
            on.kind.join(&Kind::Record(kinds_of(&replaced)))
        };
        let needed: Vec<Option<String>> = std::iter::once(on.sound.clone())
            .chain(replaced.iter().map(|(_, each)| each.sound.clone()))
            .collect();
        let adds_a_field = known.as_ref().is_some_and(|fields| {
            replaced
                .iter()
                .any(|(name, _)| !fields.iter().any(|(had, _)| had == name))
        });
        if !adds_a_field {
            let all: Vec<String> = self
                .labelled(&replaced)
                .iter()
                .map(|(label, text)| format!("!.{label} = {text}"))
                .collect();
            return Written::new(format!("[{} EXCEPT {}]", on.text, all.join(", ")), kind)
                .needing(needed);
        }
        let old = scope.claim("local");
        let mut fields: Vec<(Symbol, Written)> = Vec::new();
        for (name, _) in known.iter().flatten() {
            let label = self.label(*name);
            let kept = Written::new(format!("{old}.{label}"), Kind::Unknown);
            fields.push((*name, kept));
        }
        for (name, written) in replaced {
            match fields.iter_mut().find(|(had, _)| *had == name) {
                Some((_, place)) => *place = written,
                None => fields.push((name, written)),
            }
        }
        let record = record_text(&self.labelled(&fields));
        Written::new(format!("(LET {old} == {} IN {record})", on.text), kind).needing(needed)
    }

    fn sweep(
        &mut self,
        how: (Sweep, Shelf),
        slot: usize,
        source: &Expression,
        body: &Expression,
        scope: &mut Scope,
    ) -> Written {
        let (reach, gives) = how;
        let over = self.expression(source, scope);
        let from_a_sequence = match (&over.kind, gives) {
            (Kind::Sequence(_), _) => true,
            (Kind::Set(_), _) => false,
            (_, found) => found == Shelf::Sequence,
        };
        let item = scope.bind(slot, "item", over.kind.item());
        let tested = self.expression(body, scope);
        let test = &tested.text;
        scope.release();
        let selects = matches!((reach, gives), (Sweep::Filter, Shelf::Sequence));
        let items = if from_a_sequence && (!selects || tested.sound.is_some()) {
            call(Helper::SequenceItems, &[&over.text], Kind::Unknown).text
        } else {
            over.text.clone()
        };
        let stops = matches!(reach, Sweep::Every | Sweep::Some);
        let each = match (&tested.sound, stops) {
            (Some(needed), true) => {
                let earlier = scope.bind(slot, "item", over.kind.item());
                let again = self.expression(body, scope);
                scope.release();
                let stopping_value = match reach {
                    Sweep::Every => format!("(~{})", again.text),
                    _ => again.text.clone(),
                };
                let stops_here = format!(
                    "({} /\\ {stopping_value})",
                    again.sound.as_deref().unwrap_or("TRUE")
                );
                let names = [scope.claim("Ok"), scope.claim("Hit")];
                let places = [scope.claim("at"), scope.claim("before")];
                let order = if from_a_sequence {
                    Some(Visit::Index)
                } else {
                    let [at, before] = &places;
                    self.before(&over.kind.item(), before, at, scope)
                        .map(Visit::Before)
                };
                Some(match order {
                    Some(order) => short_circuit(
                        &order,
                        (&item, &earlier),
                        &over.text,
                        (needed, &stops_here),
                        (&names, &places),
                    ),
                    None => format!("(\\A {item} \\in {items} : {needed})"),
                })
            }
            (Some(needed), false) => Some(format!("(\\A {item} \\in {items} : {needed})")),
            (None, _) => None,
        };
        let done = match (reach, gives) {
            (Sweep::Every, _) => Written::truth(match &tested.sound {
                Some(needed) => format!("(\\A {item} \\in {items} : ((~{needed}) \\/ {test}))"),
                None => format!("(\\A {item} \\in {items} : {test})"),
            }),
            (Sweep::Some, _) => Written::truth(match &tested.sound {
                Some(needed) => format!("(\\E {item} \\in {items} : ({needed} /\\ {test}))"),
                None => format!("(\\E {item} \\in {items} : {test})"),
            }),
            (Sweep::Filter, Shelf::Set) => Written::new(
                format!("{{{item} \\in {items} : {test}}}"),
                Kind::set(over.kind.item()),
            ),
            (Sweep::Filter, Shelf::Sequence) if from_a_sequence => {
                let keep = scope.claim("Keep");
                Written::new(
                    format!(
                        "(LET {keep}({item}) == {test} IN SelectSeq({}, {keep}))",
                        over.text
                    ),
                    Kind::sequence(over.kind.item()),
                )
            }
            (Sweep::Filter, Shelf::Sequence) => {
                unknown("the order of a set filtered as a sequence")
            }
            _ => unknown("a test over a collection of a kind added after it was written"),
        };
        done.needing([over.sound, each])
    }

    fn fold(
        &mut self,
        (declared, source): (Shelf, &Expression),
        start: &Expression,
        (total, item): (usize, usize),
        body: &Expression,
        scope: &mut Scope,
    ) -> Written {
        let (declared, source, in_tlc_order, tuple_items) = match source {
            Expression::Apply(Operator::InTlcOrder, inner) if declared == Shelf::Sequence => {
                match inner.as_slice() {
                    [set] => (Shelf::Set, set, true, Vec::new()),
                    [set, Expression::Const(Value::Sequence(items))] => (
                        Shelf::Set,
                        set,
                        true,
                        items
                            .iter()
                            .filter_map(|item| match item {
                                Value::Str(name) => Some(*name),
                                _ => None,
                            })
                            .collect(),
                    ),
                    _ => (declared, source, false, Vec::new()),
                }
            }
            _ => (declared, source, false, Vec::new()),
        };
        let over = self.expression(source, scope);
        let first = self.expression(start, scope);
        let operator = scope.claim("Fold");
        let rest = scope.claim("rest");
        let so_far = scope.bind(total, "total", first.kind.clone());
        let each = scope.bind(item, "item", over.kind.item());
        let step = self.expression(body, scope);
        scope.release();
        scope.release();
        let kind = match (&over.kind, declared) {
            (Kind::Unknown, Shelf::Sequence) => Kind::sequence(Kind::Unknown),
            (Kind::Unknown, _) => Kind::set(Kind::Unknown),
            (known, _) => known.clone(),
        };
        let (empty, taken, left) = match &kind {
            Kind::Sequence(_) => (
                NULL.to_owned(),
                format!("Head({rest})"),
                format!("Tail({rest})"),
            ),
            Kind::Set(inner) => {
                let other = scope.claim("other");
                let pick = scope.claim("pick");
                self.in_tlc_order = in_tlc_order;
                self.tuple_items = tuple_items;
                let before = self.before(inner, &pick, &other, scope);
                self.in_tlc_order = false;
                self.tuple_items = Vec::new();
                let least = before.map_or_else(
                    || "TRUE".to_owned(),
                    |before| format!("\\A {other} \\in ({rest} \\ {{{pick}}}) : {before}"),
                );
                (
                    "{}".to_owned(),
                    format!("CHOOSE {pick} \\in {rest} : {least}"),
                    format!("({rest} \\ {{{each}}})"),
                )
            }
            _ => return unknown("a fold over a collection whose kind it does not know"),
        };
        let text = format!(
            "(LET RECURSIVE {operator}(_, _) {operator}({so_far}, {rest}) == IF {rest} = {empty} \
             THEN {so_far} ELSE LET {each} == {taken} IN {operator}({}, {left}) IN \
             {operator}({}, {}))",
            step.text, first.text, over.text
        );
        Written::new(text, first.kind.join(&step.kind)).needing([over.sound, first.sound])
    }

    fn apply(
        &mut self,
        operator: Operator,
        arguments: &[Expression],
        scope: &mut Scope,
    ) -> Written {
        let given = self.each(arguments, scope);
        let mut needed = needs_of(&given);
        if matches!(self.symbols.notation(), Notation::Quint(_))
            && let Some((written, divisor)) = floored(operator, &given)
        {
            needed.push(Some(format!("({divisor} # 0)")));
            return written.needing(needed);
        }
        needed.push(has_a_value(operator, &given));
        applied(operator, &given).needing(needed)
    }

    fn before(
        &mut self,
        kind: &Kind,
        left: &str,
        right: &str,
        scope: &mut Scope,
    ) -> Option<String> {
        Some(match kind {
            Kind::Int => format!("({left} < {right})"),
            Kind::Bool => format!("((~{left}) /\\ {right})"),
            Kind::Text => format!(
                "({} < {})",
                call(Helper::TextRank, &[left], Kind::Int).text,
                call(Helper::TextRank, &[right], Kind::Int).text
            ),
            Kind::Optional(inner) => {
                let present =
                    self.before(inner, &format!("{left}[1]"), &format!("{right}[1]"), scope)?;
                format!(
                    "((({left} = {NULL}) /\\ ({right} # {NULL})) \\/ (({left} # {NULL}) /\\ \
                     ({right} # {NULL}) /\\ {present}))"
                )
            }
            Kind::Record(fields) => self.before_fields(fields, left, right, scope)?,
            Kind::Sequence(item) if self.in_tlc_order => {
                let items = self.before_sequences(item, left, right, scope)?;
                format!(
                    "((Len({left}) < Len({right})) \\/ ((Len({left}) = Len({right})) /\\ {items}))"
                )
            }
            Kind::Set(item) if self.in_tlc_order => {
                let member = |scribe: &mut Self, first: &str, second: &str, scope: &mut Scope| {
                    scribe.before(item, first, second, scope)
                };
                let items = self.before_sets(&member, left, right, scope)?;
                format!(
                    "((Cardinality({left}) < Cardinality({right})) \\/ \
                     ((Cardinality({left}) = Cardinality({right})) /\\ {items}))"
                )
            }
            Kind::Map(key, value) if self.in_tlc_order => {
                self.before_maps_in_tlc_order((key, value), left, right, scope)?
            }
            Kind::Sequence(item) => self.before_sequences(item, left, right, scope)?,
            Kind::Set(item) => {
                let member = |scribe: &mut Self, first: &str, second: &str, scope: &mut Scope| {
                    scribe.before(item, first, second, scope)
                };
                self.before_sets(&member, left, right, scope)?
            }
            Kind::Map(key, value) => {
                let member = |scribe: &mut Self, first: &str, second: &str, scope: &mut Scope| {
                    let keys = scribe.before(
                        key,
                        &format!("{first}[1]"),
                        &format!("{second}[1]"),
                        scope,
                    )?;
                    let values = scribe.before(
                        value,
                        &format!("{first}[2]"),
                        &format!("{second}[2]"),
                        scope,
                    )?;
                    Some(format!(
                        "({keys} \\/ (({first}[1] = {second}[1]) /\\ {values}))"
                    ))
                };
                let pairs = |map: &str, scope: &mut Scope| {
                    let each = scope.claim("key");
                    format!("{{<<{each}, {map}[{each}]>> : {each} \\in DOMAIN {map}}}")
                };
                let (first, second) = (pairs(left, scope), pairs(right, scope));
                self.before_sets(&member, &first, &second, scope)?
            }
            Kind::Unknown => return None,
        })
    }

    fn before_fields(
        &mut self,
        fields: &[(Symbol, Kind)],
        left: &str,
        right: &str,
        scope: &mut Scope,
    ) -> Option<String> {
        let mut named: Vec<&(Symbol, Kind)> = fields.iter().collect();
        named.sort_by(|first, second| self.symbols.name(first.0).cmp(self.symbols.name(second.0)));
        let positions: Option<Vec<usize>> = named
            .iter()
            .map(|(name, _)| self.tuple_items.iter().position(|item| item == name))
            .collect();
        if let Some(positions) = positions {
            let mut by_position: Vec<(usize, &(Symbol, Kind))> =
                positions.into_iter().zip(named).collect();
            by_position.sort_by_key(|(position, _)| *position);
            named = by_position.into_iter().map(|(_, field)| field).collect();
        }
        let mut text = "FALSE".to_owned();
        for (name, kind) in named.into_iter().rev() {
            let label = self.label(*name);
            let (first, second) = (format!("{left}.{label}"), format!("{right}.{label}"));
            let here = self.before(kind, &first, &second, scope)?;
            text = format!("({here} \\/ (({first} = {second}) /\\ {text}))");
        }
        Some(text)
    }

    fn before_sequences(
        &mut self,
        item: &Kind,
        left: &str,
        right: &str,
        scope: &mut Scope,
    ) -> Option<String> {
        let at = scope.claim("at");
        let lead = scope.claim("lead");
        let here = self.before(
            item,
            &format!("{left}[{at}]"),
            &format!("{right}[{at}]"),
            scope,
        )?;
        Some(format!(
            "((\\E {at} \\in 1..Len({left}) : (({at} <= Len({right})) /\\ \
             (\\A {lead} \\in 1..({at} - 1) : {left}[{lead}] = {right}[{lead}]) /\\ {here})) \\/ \
             ((Len({left}) < Len({right})) /\\ \
             (\\A {lead} \\in 1..Len({left}) : {left}[{lead}] = {right}[{lead}])))"
        ))
    }

    fn before_maps_in_tlc_order(
        &mut self,
        (key, value): (&Kind, &Kind),
        left: &str,
        right: &str,
        scope: &mut Scope,
    ) -> Option<String> {
        let member = |scribe: &mut Self, first: &str, second: &str, scope: &mut Scope| {
            scribe.before(key, first, second, scope)
        };
        let (left_keys, right_keys) = (format!("(DOMAIN {left})"), format!("(DOMAIN {right})"));
        let keys = self.before_sets(&member, &left_keys, &right_keys, scope)?;
        let [at, lead] = [scope.claim("at"), scope.claim("lead")];
        let earlier = self.before(key, &lead, &at, scope)?;
        let values = self.before(
            value,
            &format!("{left}[{at}]"),
            &format!("{right}[{at}]"),
            scope,
        )?;
        Some(format!(
            "((Cardinality({left_keys}) < Cardinality({right_keys})) \\/ \
             ((Cardinality({left_keys}) = Cardinality({right_keys})) /\\ \
             ((({left_keys} # {right_keys}) /\\ {keys}) \\/ (({left_keys} = {right_keys}) /\\ \
             (\\E {at} \\in {left_keys} : (({left}[{at}] # {right}[{at}]) /\\ {values} /\\ \
             (\\A {lead} \\in {left_keys} : ({earlier} => ({left}[{lead}] = {right}[{lead}])))))))))"
        ))
    }

    fn before_sets(
        &mut self,
        member: &dyn Fn(&mut Self, &str, &str, &mut Scope) -> Option<String>,
        left: &str,
        right: &str,
        scope: &mut Scope,
    ) -> Option<String> {
        let apart = scope.claim("apart");
        let least = scope.claim("least");
        let [first, second, other] = [scope.claim("x"), scope.claim("y"), scope.claim("z")];
        let among = member(self, &first, &second, scope)?;
        let beyond = member(self, &least, &other, scope)?;
        Some(format!(
            "(LET {apart} == (({left} \\ {right}) \\cup ({right} \\ {left})) IN \
             (({apart} # {{}}) /\\ LET {least} == CHOOSE {first} \\in {apart} : \
             \\A {second} \\in ({apart} \\ {{{first}}}) : {among} IN \
             ((({least} \\in {left}) /\\ (\\E {other} \\in {right} : {beyond})) \\/ \
             (({least} \\in {right}) /\\ (~(\\E {other} \\in {left} : {beyond}))))))"
        ))
    }
}

enum Visit {
    Index,
    Before(String),
}

fn short_circuit(
    order: &Visit,
    (item, earlier): (&str, &str),
    source: &str,
    (needed, decided): (&str, &str),
    (names, places): (&[String; 2], &[String; 2]),
) -> String {
    let [ok, hit] = names;
    let [at, before] = places;
    let definitions =
        format!("LET {ok}({item}) == {needed} IN LET {hit}({earlier}) == {decided} IN");
    let body = match order {
        Visit::Index => format!(
            "\\A {at} \\in 1..Len({source}) : {ok}({source}[{at}]) \\/ \\E {before} \\in \
             1..({at} - 1) : {hit}({source}[{before}])"
        ),
        Visit::Before(first) => format!(
            "\\A {at} \\in {source} : {ok}({at}) \\/ \\E {before} \\in {source} : \
             {first} /\\ {hit}({before})"
        ),
    };
    format!("({definitions} {body})")
}

fn applied(operator: Operator, given: &[Written]) -> Written {
    let Some(first) = given.first() else {
        return unknown("an operation without an argument");
    };
    if let Some(done) = alone(operator, first) {
        return done;
    }
    let Some(second) = given.get(1) else {
        return unknown("an operation that lacks its second argument");
    };
    pair(operator, first, second, given.get(2))
}

fn alone(operator: Operator, on: &Written) -> Option<Written> {
    let text = &on.text;
    Some(match operator {
        Operator::Not => Written::truth(format!("(~{text})")),
        Operator::Negate => Written::new(format!("(-{text})"), Kind::Int),
        Operator::SomeOf => Written::new(
            tuple_of(std::slice::from_ref(text)),
            Kind::optional(on.kind.clone()),
        ),
        Operator::Unwrap => Written::new(format!("{text}[1]"), on.kind.present()),
        Operator::Fit(_) | Operator::Safe => Written::new(text.clone(), Kind::Int),
        Operator::Assert => Written::truth("TRUE".to_owned()),
        Operator::Set(SetOperator::Size) => Written::new(format!("Cardinality({text})"), Kind::Int),
        Operator::Map(MapOperator::Size) => {
            Written::new(format!("Cardinality(DOMAIN {text})"), Kind::Int)
        }
        Operator::Map(MapOperator::Keys) => {
            Written::new(format!("(DOMAIN {text})"), Kind::set(on.kind.key()))
        }
        Operator::Sequence(SequenceOperator::Size) => {
            Written::new(format!("Len({text})"), Kind::Int)
        }
        Operator::Sequence(SequenceOperator::First) => found(
            Helper::SequenceFirst,
            Helper::SequenceFirstOptional,
            on.kind.item(),
            &[text],
        ),
        Operator::Sequence(SequenceOperator::Last) => found(
            Helper::SequenceLast,
            Helper::SequenceLastOptional,
            on.kind.item(),
            &[text],
        ),
        Operator::Sequence(SequenceOperator::Shift) => {
            call(Helper::SequenceShift, &[text], on.kind.clone())
        }
        Operator::Sequence(SequenceOperator::Pop) => {
            call(Helper::SequencePop, &[text], on.kind.clone())
        }
        Operator::Sequence(SequenceOperator::Head) => {
            call(Helper::SequenceHead, &[text], on.kind.item())
        }
        Operator::Sequence(SequenceOperator::Tail) => {
            call(Helper::SequenceTail, &[text], on.kind.clone())
        }
        _ => return None,
    })
}

fn pair(operator: Operator, first: &Written, second: &Written, third: Option<&Written>) -> Written {
    let (left, right) = (&first.text, &second.text);
    match operator {
        Operator::Equal => Written::truth(format!("({left} = {right})")),
        Operator::Differ => Written::truth(format!("({left} # {right})")),
        Operator::Order(order) => {
            let sign = match order {
                Order::Less => "<",
                Order::LessOrEqual => "<=",
                Order::Greater => ">",
                Order::GreaterOrEqual => ">=",
                _ => return unknown("a comparison added after it was written"),
            };
            Written::truth(format!("({left} {sign} {right})"))
        }
        Operator::Math(math) => {
            let sign = match math {
                Math::Add => "+",
                Math::Subtract => "-",
                Math::Multiply => "*",
                Math::Remainder => {
                    return call(Helper::Remainder, &[left, right], Kind::Int);
                }
                Math::Divide => {
                    return call(Helper::Division, &[left, right], Kind::Int);
                }
                Math::TruncatedRemainder(_) => {
                    return call(Helper::TruncatedRemainder, &[left, right], Kind::Int);
                }
                Math::TruncatedDivide => {
                    return call(Helper::TruncatedDivision, &[left, right], Kind::Int);
                }
                _ => return unknown("arithmetic added after it was written"),
            };
            Written::new(format!("({left} {sign} {right})"), Kind::Int)
        }
        Operator::Set(set_operator) => on_set(set_operator, first, second),
        Operator::Map(map_operator) => on_map(map_operator, first, second, third),
        Operator::Sequence(sequence_operator) => {
            on_sequence(sequence_operator, first, second, third)
        }
        Operator::Power => call(Helper::Power, &[left, right], Kind::Int),
        Operator::Interval => Written::new(format!("({left}..{right})"), Kind::set(Kind::Int)),
        Operator::Ascending => call(Helper::Ascending, &[left, right], Kind::sequence(Kind::Int)),
        _ => unknown("an operation added after it was written"),
    }
}

fn on_set(operator: SetOperator, first: &Written, second: &Written) -> Written {
    let (left, right) = (&first.text, &second.text);
    let both = first.kind.join(&second.kind);
    match operator {
        SetOperator::Has => Written::truth(format!("({right} \\in {left})")),
        SetOperator::Add => Written::new(
            format!("({left} \\cup {{{right}}})"),
            first.kind.join(&Kind::set(second.kind.clone())),
        ),
        SetOperator::Delete => Written::new(format!("({left} \\ {{{right}}})"), first.kind.clone()),
        SetOperator::Union => Written::new(format!("({left} \\cup {right})"), both),
        SetOperator::Intersect => Written::new(format!("({left} \\cap {right})"), both),
        SetOperator::Subtract => Written::new(format!("({left} \\ {right})"), both),
        SetOperator::IsSubset => Written::truth(format!("({left} \\subseteq {right})")),
        _ => unknown("a set primitive added after it was written"),
    }
}

fn on_map(
    operator: MapOperator,
    first: &Written,
    second: &Written,
    third: Option<&Written>,
) -> Written {
    let (map, key) = (&first.text, &second.text);
    match (operator, third) {
        (MapOperator::Has, _) => Written::truth(format!("({key} \\in DOMAIN {map})")),
        (MapOperator::Get, _) => found(
            Helper::MapGet,
            Helper::MapGetOptional,
            first.kind.value(),
            &[map, key],
        ),
        (MapOperator::Delete, _) => call(Helper::MapDelete, &[map, key], first.kind.clone()),
        (MapOperator::Set, Some(value)) => {
            let set = Kind::map(second.kind.clone(), value.kind.clone());
            call(
                Helper::MapSet,
                &[map, key, &value.text],
                first.kind.join(&set),
            )
        }
        (MapOperator::Set, None) => unknown("a map set without a value"),
        (MapOperator::Once, Some(value)) => {
            let set = Kind::map(second.kind.clone(), value.kind.clone());
            let written = call(
                Helper::MapSet,
                &[map, key, &value.text],
                first.kind.join(&set),
            );
            let twice = quoted("setToMap given two pairs with one key");
            Written::new(
                format!(
                    "(IF ({key} \\in DOMAIN {map}) /\\ ({map}[{key}] # {}) THEN {}({twice}) ELSE \
                     {})",
                    value.text,
                    Helper::Fault.name(),
                    written.text
                ),
                written.kind,
            )
        }
        (MapOperator::MustGet, _) => call(Helper::MapMustGet, &[map, key], first.kind.value()),
        (MapOperator::Replace, Some(value)) => call(
            Helper::MapReplace,
            &[map, key, &value.text],
            first
                .kind
                .join(&Kind::map(second.kind.clone(), value.kind.clone())),
        ),
        _ => unknown("a map primitive added after it was written"),
    }
}

fn on_sequence(
    operator: SequenceOperator,
    first: &Written,
    second: &Written,
    third: Option<&Written>,
) -> Written {
    let (sequence, other) = (&first.text, &second.text);
    match operator {
        SequenceOperator::Get => found(
            Helper::SequenceGet,
            Helper::SequenceGetOptional,
            first.kind.item(),
            &[sequence, other],
        ),
        SequenceOperator::Push => Written::new(
            format!("Append({sequence}, {other})"),
            first.kind.join(&Kind::sequence(second.kind.clone())),
        ),
        SequenceOperator::Includes => {
            call(Helper::SequenceIncludes, &[sequence, other], Kind::Bool)
        }
        SequenceOperator::Nth => call(Helper::SequenceNth, &[sequence, other], first.kind.item()),
        SequenceOperator::Concat => Written::new(
            format!("({sequence} \\o {other})"),
            first.kind.join(&second.kind),
        ),
        SequenceOperator::Slice | SequenceOperator::ReplaceAt => match third {
            Some(last) if operator == SequenceOperator::Slice => call(
                Helper::SequenceSlice,
                &[sequence, other, &last.text],
                first.kind.clone(),
            ),
            Some(last) => call(
                Helper::SequenceReplaceAt,
                &[sequence, other, &last.text],
                first.kind.join(&Kind::sequence(last.kind.clone())),
            ),
            None => unknown("a sequence primitive without its third argument"),
        },
        _ => unknown("a sequence primitive added after it was written"),
    }
}

fn floored(operator: Operator, given: &[Written]) -> Option<(Written, String)> {
    let helper = match operator {
        Operator::Math(Math::Divide) => Helper::FlooredDivision,
        Operator::Math(Math::Remainder) => Helper::FlooredRemainder,
        _ => return None,
    };
    let [left, right, ..] = given else {
        return None;
    };
    Some((
        call(helper, &[&left.text, &right.text], Kind::Int),
        right.text.clone(),
    ))
}

fn has_a_value(operator: Operator, given: &[Written]) -> Option<String> {
    match (operator, given) {
        (Operator::Unwrap, [on, ..]) => Some(format!("({} # {NULL})", on.text)),
        (Operator::Fit(value_type), [on, ..]) => inside(value_type, &on.text),
        (Operator::Assert, [on, ..]) => Some(on.text.clone()),
        (Operator::Math(Math::Remainder | Math::Divide), [left, right, ..]) => Some(format!(
            "(({} >= 0) {AND} ({} >= 1))",
            left.text, right.text
        )),
        (Operator::Math(Math::TruncatedDivide), [_, right, ..]) => {
            Some(format!("({} # 0)", right.text))
        }
        (Operator::Math(Math::TruncatedRemainder(value_type)), [left, right, ..]) => {
            let lowest = value_type
                .map(IntType::lowest)
                .filter(|lowest| *lowest < 0 && *lowest > i64::from(i32::MIN));
            Some(match lowest {
                Some(lowest) => format!(
                    "(({right} # 0) {AND} (({left} # {}) \\/ ({right} # {})))",
                    number(lowest),
                    number(-1),
                    left = left.text,
                    right = right.text
                ),
                None => format!("({} # 0)", right.text),
            })
        }
        _ => None,
    }
}

fn inside(value_type: IntType, text: &str) -> Option<String> {
    let lowest = Some(value_type.lowest()).filter(|bound| *bound > i64::from(i32::MIN));
    let highest = Some(value_type.highest()).filter(|bound| *bound < i64::from(i32::MAX));
    match (lowest, highest) {
        (Some(low), Some(high)) => Some(format!("({text} \\in {}..{})", number(low), number(high))),
        (Some(low), None) => Some(format!("({text} >= {})", number(low))),
        (None, Some(high)) => Some(format!("({text} <= {})", number(high))),
        (None, None) => None,
    }
}

fn all_of(conditions: &[String]) -> Option<String> {
    match conditions {
        [] => None,
        [only] => Some(only.clone()),
        many => Some(format!("({})", many.join(" /\\ "))),
    }
}

fn every_one(conditions: &[String]) -> String {
    all_of(conditions).unwrap_or_else(|| "TRUE".to_owned())
}

fn needs_of(written: &[Written]) -> Vec<Option<String>> {
    written.iter().map(|each| each.sound.clone()).collect()
}

fn texts_of(written: &[Written]) -> Vec<String> {
    written.iter().map(|each| each.text.clone()).collect()
}

fn kinds_of(fields: &[(Symbol, Written)]) -> Vec<(Symbol, Kind)> {
    fields
        .iter()
        .map(|(name, written)| (*name, written.kind.clone()))
        .collect()
}

fn joined(written: &[Written]) -> Kind {
    written
        .iter()
        .fold(Kind::Unknown, |kind, each| kind.join(&each.kind))
}

fn unknown(what: &str) -> Written {
    let message = quoted(&format!("the TLA+ export does not know {what}"));
    Written::new(
        format!("{}({message})", Helper::Fault.name()),
        Kind::Unknown,
    )
}

fn call(helper: Helper, arguments: &[&str], kind: Kind) -> Written {
    Written::new(format!("{}({})", helper.name(), arguments.join(", ")), kind)
}

fn found(plain: Helper, optional: Helper, item: Kind, on: &[&str]) -> Written {
    let helper = if item.is_optional() { optional } else { plain };
    call(helper, on, item.once_optional())
}

fn map_text(entries: &[(String, String)]) -> String {
    let mut text = Helper::EmptyMap.name().to_owned();
    for (key, value) in entries {
        text = format!("{}({text}, {key}, {value})", Helper::MapSet.name());
    }
    text
}

pub(crate) fn names_written(text: &str) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    let mut in_a_text = false;
    let mut escaped = false;
    let mut start = None;
    for (at, letter) in text.char_indices() {
        let in_a_name = letter.is_ascii_alphanumeric() || letter == '_';
        if in_a_text {
            in_a_text = escaped || letter != '"';
            escaped = !escaped && letter == '\\';
        } else if in_a_name {
            start.get_or_insert(at);
        } else {
            names.extend(start.take().and_then(|from| text.get(from..at)));
            in_a_text = letter == '"';
        }
    }
    names.extend(start.and_then(|from| text.get(from..)));
    names
}

#[cfg(test)]
mod tests {
    use super::{names_written, number, quoted, unknown};

    #[test]
    fn the_names_in_a_text_value_are_not_names_the_module_writes() {
        let names = names_written("SeqShift(line) = \"MapGet(\\\"x\\\") \\\\\" /\\ Fault_2");
        assert!(names.contains("SeqShift"), "{names:?}");
        assert!(names.contains("line"), "{names:?}");
        assert!(names.contains("Fault_2"), "{names:?}");
        assert!(!names.contains("MapGet"), "{names:?}");
        assert!(!names.contains("x"), "{names:?}");
        assert!(!names.contains("Fault"), "{names:?}");
    }

    #[test]
    fn a_name_at_the_very_end_is_found() {
        assert!(names_written("\\/ Stop").contains("Stop"));
    }

    #[test]
    fn a_negative_number_is_put_in_brackets() {
        assert_eq!(number(0), "0");
        assert_eq!(number(12), "12");
        assert_eq!(number(-12), "(-12)");
        assert_eq!(number(i64::MIN), "(-9223372036854775808)");
    }

    #[test]
    fn a_text_is_quoted_with_its_special_letters_escaped() {
        assert_eq!(quoted("open"), "\"open\"");
        assert_eq!(quoted("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(quoted("\n\t\r\u{c}"), "\"\\n\\t\\r\\f\"");
        assert_eq!(quoted(""), "\"\"");
    }

    #[test]
    fn what_the_writer_does_not_know_is_a_fault_that_says_so() {
        assert_eq!(
            unknown("an operation added after it was written").text,
            "Fault(\"the TLA+ export does not know an operation added after it was written\")"
        );
    }
}
