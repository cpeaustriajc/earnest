use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::marker::PhantomData;

const ID: &str = "id";
const IMPORTED_FROM: &str = "importedFrom";
pub(crate) const READ_OF_AN_ENTRY: [&str; 6] =
    ["kind", ID, "depth", "name", "shadowing", IMPORTED_FROM];
pub(crate) const READ_OF_AN_IMPORT: [&str; 2] = ["kind", ID];

type Fields<'s> = BTreeMap<String, &'s RawValue>;

fn seeded<'s, S: DeserializeSeed<'s>>(text: &'s str, seed: S) -> Option<S::Value> {
    let mut reader = serde_json::Deserializer::from_str(text);
    reader.disable_recursion_limit();
    let value = seed.deserialize(&mut reader).ok()?;
    reader.end().ok()?;
    Some(value)
}

pub(crate) fn parsed<'s, T: Deserialize<'s>>(text: &'s str) -> Option<T> {
    seeded(text, PhantomData::<T>)
}

pub(crate) fn fields(text: &str) -> Option<Fields<'_>> {
    parsed(text)
}

pub(crate) fn most_id(text: &str) -> Option<u64> {
    seeded(text, MostId { under_id: false })
}

pub(crate) fn table_read(text: &str) -> Option<Map<String, Value>> {
    fields(text)?
        .into_iter()
        .map(|(key, entry)| Some((key, as_read(entry, &READ_OF_AN_ENTRY)?)))
        .collect()
}

pub(crate) fn types_read(text: &str, wanted: &HashSet<String>) -> Map<String, Value> {
    fields(text)
        .unwrap_or_default()
        .into_iter()
        .filter(|(key, _)| wanted.contains(key))
        .filter_map(|(key, scheme)| Some((key, parsed(scheme.get())?)))
        .collect()
}

fn as_read(raw: &RawValue, read: &[&str]) -> Option<Value> {
    let Some(found) = fields(raw.get()) else {
        return parsed(raw.get());
    };
    found
        .into_iter()
        .filter(|(key, _)| read.contains(&key.as_str()))
        .map(|(key, field)| {
            let value = if key == IMPORTED_FROM {
                as_read(field, &READ_OF_AN_IMPORT)?
            } else {
                parsed(field.get())?
            };
            Some((key, value))
        })
        .collect::<Option<Map<String, Value>>>()
        .map(Value::Object)
}

#[derive(Clone, Copy)]
struct MostId {
    under_id: bool,
}

impl<'de> DeserializeSeed<'de> for MostId {
    type Value = u64;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<u64, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for MostId {
    type Value = u64;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON")
    }

    fn visit_bool<E>(self, _: bool) -> Result<u64, E> {
        Ok(0)
    }

    fn visit_i64<E>(self, _: i64) -> Result<u64, E> {
        Ok(0)
    }

    fn visit_u64<E>(self, number: u64) -> Result<u64, E> {
        Ok(if self.under_id { number } else { 0 })
    }

    fn visit_f64<E>(self, _: f64) -> Result<u64, E> {
        Ok(0)
    }

    fn visit_str<E>(self, _: &str) -> Result<u64, E> {
        Ok(0)
    }

    fn visit_unit<E>(self) -> Result<u64, E> {
        Ok(0)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<u64, A::Error> {
        let mut most = 0;
        while let Some(each) = items.next_element_seed(MostId { under_id: false })? {
            most = most.max(each);
        }
        Ok(most)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<u64, A::Error> {
        let mut most = 0;
        while let Some(key) = entries.next_key::<String>()? {
            let each = entries.next_value_seed(MostId {
                under_id: key == ID,
            })?;
            most = most.max(each);
        }
        Ok(most)
    }
}
