use crate::quint::{front_end, with_front_end};
use earnest_quint::{TypecheckParts, Typechecked};
use earnest_quint_syntax::Json;
use serde_json::{Map, Number, Value};
use std::collections::HashMap;

const STAGE: &str = "typechecking";
const ID: &str = "id";
const IMPORTED_FROM: &str = "importedFrom";

pub(crate) fn typechecked(shown: &str) -> Option<Typechecked> {
    with_front_end(|| {
        let output = front_end(shown).ok()?.typecheck().ok()?;
        read_from(&output)
    })
}

struct Output<'j> {
    modules: &'j [Json],
    table: &'j [(String, Json)],
    schemes: HashMap<&'j str, &'j Json>,
    whole: &'j Json,
}

impl TypecheckParts for Output<'_> {
    fn modules(&self) -> Vec<Value> {
        self.modules.iter().map(value_of).collect()
    }

    fn table(&self, kept: &[&str], kept_in_import: &[&str]) -> Map<String, Value> {
        self.table
            .iter()
            .map(|(key, entry)| {
                let entry = match entry.unshared() {
                    Json::Object(fields) => Value::Object(
                        fields
                            .iter()
                            .filter(|(name, _)| kept.contains(&name.as_str()))
                            .map(|(name, field)| {
                                let field = if name == IMPORTED_FROM {
                                    kept_of(field, kept_in_import)
                                } else {
                                    value_of(field)
                                };
                                (name.clone(), field)
                            })
                            .collect(),
                    ),
                    other => value_of(other),
                };
                (key.clone(), entry)
            })
            .collect()
    }

    fn scheme(&self, id: &str) -> Option<Value> {
        self.schemes.get(id).map(|scheme| value_of(scheme))
    }

    fn most_id(&self) -> u64 {
        most_id(self.whole)
    }
}

fn kept_of(json: &Json, kept: &[&str]) -> Value {
    match json.unshared() {
        Json::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(name, _)| kept.contains(&name.as_str()))
                .map(|(name, field)| (name.clone(), value_of(field)))
                .collect(),
        ),
        other => value_of(other),
    }
}

fn read_from(output: &Json) -> Option<Typechecked> {
    let part = |key: &str| output.get(key).map(Json::unshared);
    let reported = matches!(part("errors"), Some(Json::List(errors)) if !errors.is_empty());
    if reported || !matches!(part("stage"), Some(Json::Text(stage)) if stage == STAGE) {
        return None;
    }
    let Some(Json::List(modules)) = part("modules") else {
        return None;
    };
    let Some(Json::Object(table)) = part("table") else {
        return None;
    };
    let schemes = match part("types") {
        Some(Json::Object(schemes)) => schemes
            .iter()
            .map(|(id, scheme)| (id.as_str(), scheme))
            .collect(),
        _ => HashMap::new(),
    };
    Typechecked::of_parts(&Output {
        modules,
        table,
        schemes,
        whole: output,
    })
}

fn value_of(json: &Json) -> Value {
    match json.unshared() {
        Json::Bool(value) => Value::Bool(*value),
        Json::Number(digits) => number_of(digits),
        Json::Text(text) => Value::String(text.clone()),
        Json::List(items) => Value::Array(items.iter().map(value_of).collect()),
        Json::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, inner)| (key.clone(), value_of(inner)))
                .collect(),
        ),
        _ => Value::Null,
    }
}

fn whole(digits: &str) -> bool {
    let unsigned = digits.strip_prefix('-').unwrap_or(digits);
    !unsigned.is_empty() && unsigned.bytes().all(|byte| byte.is_ascii_digit())
}

fn number_of(digits: &str) -> Value {
    if let Ok(number) = digits.parse::<i64>() {
        return Value::Number(Number::from(number));
    }
    if let Ok(number) = digits.parse::<u64>() {
        return Value::Number(Number::from(number));
    }
    if whole(digits) {
        return Value::String(digits.to_owned());
    }
    serde_json::from_str(digits).unwrap_or(Value::Null)
}

fn most_id(json: &Json) -> u64 {
    match json.unshared() {
        Json::List(items) => items.iter().map(most_id).max().unwrap_or(0),
        Json::Object(fields) => fields
            .iter()
            .map(|(key, inner)| {
                let here = match inner.unshared() {
                    Json::Number(digits) if key == ID && !digits.starts_with('-') => {
                        digits.parse::<u64>().unwrap_or(0)
                    }
                    _ => 0,
                };
                here.max(most_id(inner))
            })
            .max()
            .unwrap_or(0),
        _ => 0,
    }
}
