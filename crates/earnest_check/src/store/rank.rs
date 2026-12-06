use earnest_value::{Domain, Symbol, Value};
use rustc_hash::FxHashMap;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const SET_ITEMS_IN_A_WORD: u32 = u64::BITS - 1;

#[derive(Clone, Debug)]
pub(super) struct Ranks {
    count: u64,
    shape: Shape,
}

#[derive(Clone, Debug)]
enum Shape {
    Truth,
    Whole {
        lowest: i64,
    },
    Listed {
        values: Vec<Value>,
        codes: FxHashMap<Value, u64>,
    },
    Optional(Box<Ranks>),
    Record(Vec<(Symbol, Ranks)>),
    Set(Box<Ranks>),
    Map {
        key: Box<Ranks>,
        value: Box<Ranks>,
    },
    Sequence {
        item: Box<Ranks>,
        most: usize,
    },
}

impl Ranks {
    pub(super) fn of(domain: &Domain) -> Option<Self> {
        let count = u64::try_from(domain.count())
            .ok()
            .filter(|count| *count > 0)?;
        let shape = match domain {
            Domain::Bool => Shape::Truth,
            Domain::Int { low, .. } => Shape::Whole { lowest: *low },
            Domain::OneOf(values) => {
                let mut codes = FxHashMap::default();
                for (code, value) in (0_u64..).zip(values) {
                    codes.entry(value.clone()).or_insert(code);
                }
                Shape::Listed {
                    values: values.clone(),
                    codes,
                }
            }
            Domain::Optional(inner) => Shape::Optional(Box::new(Self::of(inner)?)),
            Domain::Record(fields) => Shape::Record(
                fields
                    .iter()
                    .map(|(name, inner)| Some((*name, Self::of(inner)?)))
                    .collect::<Option<_>>()?,
            ),
            Domain::Set(item) => {
                let item = Self::of(item)?;
                if item.count > u64::from(SET_ITEMS_IN_A_WORD) {
                    return None;
                }
                Shape::Set(Box::new(item))
            }
            Domain::Map(key, value) => Shape::Map {
                key: Box::new(Self::of(key)?),
                value: Box::new(Self::of(value)?),
            },
            Domain::Sequence { item, max } => Shape::Sequence {
                item: Box::new(Self::of(item)?),
                most: *max,
            },
            _ => return None,
        };
        Some(Self { count, shape })
    }

    pub(super) fn count(&self) -> u64 {
        self.count
    }

    pub(super) fn rank(&self, value: &Value) -> Option<u64> {
        let code = match (&self.shape, value) {
            (Shape::Truth, Value::Bool(truth)) => u64::from(*truth),
            (Shape::Whole { lowest }, Value::Int(number)) if number >= lowest => {
                number.abs_diff(*lowest)
            }
            (Shape::Listed { codes, .. }, found) => *codes.get(found)?,
            (Shape::Optional(_), Value::Null) => 0,
            (Shape::Optional(inner), found) => inner.rank(found)?.checked_add(1)?,
            (Shape::Record(fields), Value::Record(found)) => rank_record(fields, found)?,
            (Shape::Set(item), Value::Set(found)) => {
                found.iter().try_fold(0_u64, |code, each| {
                    let bit = u32::try_from(item.rank(each)?).ok()?;
                    Some(code | 1_u64.checked_shl(bit)?)
                })?
            }
            (Shape::Map { key, value }, Value::Map(found)) => rank_map(key, value, found)?,
            (Shape::Sequence { item, most }, Value::Sequence(found)) => {
                rank_sequence(item, *most, found)?
            }
            _ => return None,
        };
        (code < self.count).then_some(code)
    }

    pub(super) fn unrank(&self, code: u64) -> Option<Value> {
        if code >= self.count {
            return None;
        }
        Some(match &self.shape {
            Shape::Truth => Value::Bool(code != 0),
            Shape::Whole { lowest } => Value::Int(lowest.checked_add_unsigned(code)?),
            Shape::Listed { values, .. } => values.get(usize::try_from(code).ok()?)?.clone(),
            Shape::Optional(inner) => match code.checked_sub(1) {
                None => Value::Null,
                Some(within) => inner.unrank(within)?,
            },
            Shape::Record(fields) => unrank_record(fields, code)?,
            Shape::Set(item) => {
                let mut items = BTreeSet::new();
                let mut left = code;
                while left != 0 {
                    items.insert(item.unrank(u64::from(left.trailing_zeros()))?);
                    left &= left.wrapping_sub(1);
                }
                Value::Set(Arc::new(items))
            }
            Shape::Map { key, value } => unrank_map(key, value, code)?,
            Shape::Sequence { item, most } => unrank_sequence(item, *most, code)?,
        })
    }
}

fn rank_record(fields: &[(Symbol, Ranks)], found: &[(Symbol, Value)]) -> Option<u64> {
    if fields.len() != found.len() {
        return None;
    }
    fields.iter().try_fold(0_u64, |code, (name, inner)| {
        let (_, each) = found.iter().find(|(found_name, _)| found_name == name)?;
        code.checked_mul(inner.count)?
            .checked_add(inner.rank(each)?)
    })
}

fn unrank_record(fields: &[(Symbol, Ranks)], code: u64) -> Option<Value> {
    let mut left = code;
    let mut built = Vec::with_capacity(fields.len());
    for (name, inner) in fields.iter().rev() {
        built.push((*name, inner.unrank(left.checked_rem(inner.count)?)?));
        left = left.checked_div(inner.count)?;
    }
    Some(Value::record(built))
}

fn rank_map(key: &Ranks, value: &Ranks, found: &BTreeMap<Value, Value>) -> Option<u64> {
    let base = value.count.checked_add(1)?;
    found
        .iter()
        .try_fold(0_u64, |code, (each_key, each_value)| {
            let place = base.checked_pow(u32::try_from(key.rank(each_key)?).ok()?)?;
            let digit = value.rank(each_value)?.checked_add(1)?;
            code.checked_add(digit.checked_mul(place)?)
        })
}

fn unrank_map(key: &Ranks, value: &Ranks, code: u64) -> Option<Value> {
    let base = value.count.checked_add(1)?;
    let mut entries = BTreeMap::new();
    let mut left = code;
    let mut at = 0_u64;
    while left != 0 {
        let digit = left.checked_rem(base)?;
        if let Some(within) = digit.checked_sub(1) {
            entries.insert(key.unrank(at)?, value.unrank(within)?);
        }
        left = left.checked_div(base)?;
        at = at.checked_add(1)?;
    }
    Some(Value::Map(Arc::new(entries)))
}

fn rank_sequence(item: &Ranks, most: usize, found: &[Value]) -> Option<u64> {
    if found.len() > most {
        return None;
    }
    let shorter = shorter_than(item.count, found.len())?;
    let within = found.iter().try_fold(0_u64, |code, each| {
        code.checked_mul(item.count)?.checked_add(item.rank(each)?)
    })?;
    shorter.checked_add(within)
}

fn unrank_sequence(item: &Ranks, most: usize, code: u64) -> Option<Value> {
    let mut left = code;
    let mut length = 0;
    let mut of_length = 1_u64;
    while left >= of_length {
        left -= of_length;
        length += 1;
        if length > most {
            return None;
        }
        of_length = of_length.checked_mul(item.count)?;
    }
    let mut items = Vec::with_capacity(length);
    for _ in 0..length {
        items.push(item.unrank(left.checked_rem(item.count)?)?);
        left = left.checked_div(item.count)?;
    }
    items.reverse();
    Some(Value::Sequence(Arc::new(items)))
}

fn shorter_than(each: u64, length: usize) -> Option<u64> {
    let mut total = 0_u64;
    let mut of_length = 1_u64;
    for _ in 0..length {
        total = total.checked_add(of_length)?;
        of_length = of_length.checked_mul(each)?;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::Ranks;
    use earnest_value::{Domain, Symbols, Value};

    fn domains() -> Vec<Domain> {
        let mut symbols = Symbols::default();
        let names: Vec<Value> = ["a", "b", "c"]
            .iter()
            .map(|name| Value::Str(symbols.intern(name)))
            .collect();
        let pick = Domain::OneOf(names);
        let proc = Domain::Record(vec![
            (symbols.intern("pc"), Domain::Int { low: 0, high: 3 }),
            (symbols.intern("ticket"), Domain::Int { low: -2, high: 4 }),
            (
                symbols.intern("unread"),
                Domain::Set(Box::new(pick.clone())),
            ),
            (
                symbols.intern("next"),
                Domain::Optional(Box::new(Domain::Bool)),
            ),
        ]);
        vec![
            proc.clone(),
            Domain::Map(Box::new(pick.clone()), Box::new(proc)),
            Domain::Sequence {
                item: Box::new(Domain::Optional(Box::new(pick.clone()))),
                max: 3,
            },
            Domain::Set(Box::new(Domain::Optional(Box::new(pick)))),
            Domain::Map(
                Box::new(Domain::Int { low: 0, high: 2 }),
                Box::new(Domain::Sequence {
                    item: Box::new(Domain::Bool),
                    max: 2,
                }),
            ),
        ]
    }

    #[test]
    fn every_value_of_a_domain_has_its_own_code_below_the_count_and_comes_back_from_it() {
        for domain in domains() {
            let count = domain.count();
            let ranks = Ranks::of(&domain).expect("fits in a word");
            assert_eq!(u128::from(ranks.count()), count, "{domain:?}");
            if count > 1 << 16 {
                continue;
            }
            let mut seen = vec![false; usize::try_from(count).expect("small")];
            for value in domain.values() {
                let code = ranks.rank(&value).expect("a value of the domain");
                let at = usize::try_from(code).expect("small");
                assert!(!seen[at], "{value:?} shares code {code}");
                seen[at] = true;
                assert_eq!(ranks.unrank(code), Some(value), "{domain:?}");
            }
            assert!(
                seen.iter().all(|taken| *taken),
                "{domain:?}: every code is used"
            );
        }
    }

    #[test]
    fn a_value_outside_the_domain_has_no_code() {
        let ranks = Ranks::of(&Domain::Sequence {
            item: Box::new(Domain::Int { low: 0, high: 2 }),
            max: 2,
        })
        .expect("fits");
        assert_eq!(
            ranks.rank(&Value::sequence(vec![Value::Int(3)])),
            None,
            "an item too large"
        );
        assert_eq!(
            ranks.rank(&Value::sequence(vec![Value::Int(0); 3])),
            None,
            "too many items"
        );
        assert_eq!(ranks.rank(&Value::Int(0)), None, "another kind");
        assert_eq!(ranks.unrank(ranks.count()), None, "a code past the count");
    }

    #[test]
    fn a_domain_with_more_values_than_a_word_holds_has_no_ranks() {
        let wide = Domain::Set(Box::new(Domain::Int { low: 0, high: 63 }));
        assert!(Ranks::of(&wide).is_none(), "2^64 sets");
        assert!(Ranks::of(&Domain::Any).is_none(), "every value");
    }
}
