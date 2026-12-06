use earnest_value::{Domain, Symbol, Value};
use rustc_hash::FxHashMap;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const WORD_BITS: u32 = u64::BITS;
const MOST_LAYOUT_BITS: u32 = 1024;
const MOST_SET_ITEMS: usize = 64;
const MOST_MAP_KEYS: usize = 256;

/// How the values of a finite domain are written as bits of a packed row: a field of true or
/// false, a number or a listed value in the bits its count needs, an optional value as a bit
/// for presence before its value, a record as its fields in their declared order, a set of at
/// most 64 possible items as one bit for each, a map as a present bit and a value for each of
/// its at most 256 possible keys, and a sequence as its length and room for its longest.
///
/// Every value has one pattern of bits: the bits of an absent value, a missing key and the
/// room past a sequence's end are zero. So two rows are equal exactly when their values are.
#[derive(Clone, Debug)]
pub struct Layout {
    bits: u32,
    shape: Shape,
}

/// The values a map's keys or a set's items are drawn from, each with its rank: its position
/// among them in the order of [`Value`], the order a set and a map hold them in.
#[derive(Clone, Debug)]
pub(crate) struct Keys {
    pub(crate) domain: Domain,
    pub(crate) values: Vec<Value>,
    ranks: FxHashMap<Value, u32>,
}

impl Keys {
    pub(crate) fn of(domain: &Domain, most: usize) -> Option<Self> {
        if domain.count() > u128::try_from(most).ok()? {
            return None;
        }
        let mut values = domain.values();
        values.sort();
        values.dedup();
        let mut ranks = FxHashMap::default();
        for (rank, value) in (0_u32..).zip(&values) {
            ranks.entry(value.clone()).or_insert(rank);
        }
        Some(Self {
            domain: domain.clone(),
            values,
            ranks,
        })
    }

    pub(crate) fn rank(&self, value: &Value) -> Option<u32> {
        self.ranks.get(value).copied()
    }

    pub(crate) fn len(&self) -> u32 {
        u32::try_from(self.values.len()).unwrap_or(u32::MAX)
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Shape {
    Truth,
    Whole {
        lowest: i64,
        highest: i64,
    },
    Listed {
        values: Vec<Value>,
        codes: FxHashMap<Value, u64>,
    },
    Optional(Box<Layout>),
    Record(Vec<(Symbol, Layout)>),
    Set(Arc<Keys>),
    Map {
        key: Arc<Keys>,
        value: Box<Layout>,
    },
    Sequence {
        item: Box<Layout>,
        most: usize,
        length_bits: u32,
    },
}

fn bits_for(count: u128) -> u32 {
    if count <= 1 {
        0
    } else {
        (count - 1).bit_width()
    }
}

pub(crate) fn read_bits(row: &[u64], at: u32, bits: u32) -> u64 {
    if bits == 0 {
        return 0;
    }
    let word = usize::try_from(at / WORD_BITS).unwrap_or(usize::MAX);
    let shift = at % WORD_BITS;
    let low = row.get(word).map_or(0, |found| found >> shift);
    let joined = if shift + bits > WORD_BITS {
        let high = row.get(word.saturating_add(1)).copied().unwrap_or(0);
        low | high.checked_shl(WORD_BITS - shift).unwrap_or(0)
    } else {
        low
    };
    joined & mask_of(bits)
}

pub(crate) fn write_bits(row: &mut [u64], at: u32, bits: u32, code: u64) {
    if bits == 0 {
        return;
    }
    let word = usize::try_from(at / WORD_BITS).unwrap_or(usize::MAX);
    let shift = at % WORD_BITS;
    let mask = mask_of(bits);
    let code = code & mask;
    if let Some(found) = row.get_mut(word) {
        *found = (*found & !(mask << shift)) | (code << shift);
    }
    if shift + bits > WORD_BITS {
        let spill = WORD_BITS - shift;
        if let Some(found) = row.get_mut(word.saturating_add(1)) {
            let high_mask = mask >> spill;
            *found = (*found & !high_mask) | (code >> spill);
        }
    }
}

pub(crate) fn clear_bits(row: &mut [u64], at: u32, bits: u32) {
    let mut done = 0;
    while done < bits {
        let piece = (bits - done).min(WORD_BITS);
        write_bits(row, at + done, piece, 0);
        done += piece;
    }
}

fn mask_of(bits: u32) -> u64 {
    if bits >= WORD_BITS {
        u64::MAX
    } else {
        (1_u64 << bits) - 1
    }
}

impl Layout {
    /// The layout of `domain`, when it is finite and its values take at most 1024 bits.
    #[must_use]
    pub fn of(domain: &Domain) -> Option<Self> {
        Self::shaped(domain)
    }

    fn shaped(domain: &Domain) -> Option<Self> {
        let (shape, bits) = match domain {
            Domain::Bool => (Shape::Truth, 1),
            Domain::Int { low, high } if low <= high => (
                Shape::Whole {
                    lowest: *low,
                    highest: *high,
                },
                bits_for(domain.count()),
            ),
            Domain::OneOf(values) => {
                let mut codes = FxHashMap::default();
                let mut kept = Vec::with_capacity(values.len());
                for value in values {
                    if !codes.contains_key(value) {
                        codes.insert(value.clone(), u64::try_from(kept.len()).ok()?);
                        kept.push(value.clone());
                    }
                }
                let bits = bits_for(u128::try_from(kept.len()).ok()?);
                (
                    Shape::Listed {
                        values: kept,
                        codes,
                    },
                    bits,
                )
            }
            Domain::Optional(inner) => {
                let inner = Self::shaped(inner)?;
                let bits = inner.bits.checked_add(1)?;
                (Shape::Optional(Box::new(inner)), bits)
            }
            Domain::Record(fields) => {
                let mut flats = Vec::with_capacity(fields.len());
                let mut bits = 0_u32;
                for (name, inner) in fields {
                    let inner = Self::shaped(inner)?;
                    bits = bits.checked_add(inner.bits)?;
                    flats.push((*name, inner));
                }
                (Shape::Record(flats), bits)
            }
            Domain::Set(item) => {
                let keys = Keys::of(item, MOST_SET_ITEMS)?;
                let bits = keys.len();
                (Shape::Set(Arc::new(keys)), bits)
            }
            Domain::Map(key, value) => {
                let key = Arc::new(Keys::of(key, MOST_MAP_KEYS)?);
                let value = Self::shaped(value)?;
                let slot = value.bits.checked_add(1)?;
                let bits = slot.checked_mul(key.len())?;
                (
                    Shape::Map {
                        key,
                        value: Box::new(value),
                    },
                    bits,
                )
            }
            Domain::Sequence { item, max } => {
                let item = Self::shaped(item)?;
                let length_bits = bits_for(u128::try_from(*max).ok()?.checked_add(1)?);
                let items = item.bits.checked_mul(u32::try_from(*max).ok()?)?;
                let bits = items.checked_add(length_bits)?;
                (
                    Shape::Sequence {
                        item: Box::new(item),
                        most: *max,
                        length_bits,
                    },
                    bits,
                )
            }
            _ => return None,
        };
        (bits <= MOST_LAYOUT_BITS).then_some(Self { bits, shape })
    }

    /// How many bits a value takes.
    #[must_use]
    pub fn bits(&self) -> u32 {
        self.bits
    }

    pub(crate) fn shape(&self) -> &Shape {
        &self.shape
    }

    /// Writes `value` into `row`, starting `at` bits from the start of the row, over whatever
    /// those bits held. False, with the bits left in an unknown state, when `value` is not a
    /// value of the domain.
    pub fn encode(&self, value: &Value, row: &mut [u64], at: u32) -> bool {
        match (&self.shape, value) {
            (Shape::Truth, Value::Bool(flag)) => write_bits(row, at, 1, u64::from(*flag)),
            (Shape::Whole { lowest, highest }, Value::Int(number))
                if lowest <= number && number <= highest =>
            {
                write_bits(row, at, self.bits, number.abs_diff(*lowest));
            }
            (Shape::Listed { codes, .. }, found) => match codes.get(found) {
                Some(code) => write_bits(row, at, self.bits, *code),
                None => return false,
            },
            (Shape::Optional(inner), Value::Null) => {
                write_bits(row, at, 1, 0);
                clear_bits(row, at + 1, inner.bits);
            }
            (Shape::Optional(inner), found) => {
                write_bits(row, at, 1, 1);
                return inner.encode(found, row, at + 1);
            }
            (Shape::Record(fields), Value::Record(found)) => {
                if fields.len() != found.len() {
                    return false;
                }
                let mut place = at;
                for (name, inner) in fields {
                    let Some((_, each)) = found.iter().find(|(found_name, _)| found_name == name)
                    else {
                        return false;
                    };
                    if !inner.encode(each, row, place) {
                        return false;
                    }
                    place += inner.bits;
                }
            }
            (Shape::Set(item), Value::Set(found)) => {
                let mut mask = 0_u64;
                for each in found.iter() {
                    let Some(rank) = item.rank(each) else {
                        return false;
                    };
                    mask |= 1_u64.checked_shl(rank).unwrap_or(0);
                }
                write_bits(row, at, self.bits, mask);
            }
            (Shape::Map { key, value: inner }, Value::Map(found)) => {
                clear_bits(row, at, self.bits);
                let slot = inner.bits + 1;
                for (each_key, each_value) in found.iter() {
                    let Some(rank) = key.rank(each_key) else {
                        return false;
                    };
                    let place = at + rank * slot;
                    write_bits(row, place, 1, 1);
                    if !inner.encode(each_value, row, place + 1) {
                        return false;
                    }
                }
            }
            (
                Shape::Sequence {
                    item,
                    most,
                    length_bits,
                },
                Value::Sequence(found),
            ) => {
                if found.len() > *most {
                    return false;
                }
                let Ok(length) = u64::try_from(found.len()) else {
                    return false;
                };
                write_bits(row, at, *length_bits, length);
                let mut place = at + length_bits;
                for each in found.iter() {
                    if !item.encode(each, row, place) {
                        return false;
                    }
                    place += item.bits;
                }
                let used = place - at;
                clear_bits(row, place, self.bits - used);
            }
            _ => return false,
        }
        true
    }

    /// The value that [`Layout::encode`] wrote at `at`.
    #[must_use]
    pub fn decode(&self, row: &[u64], at: u32) -> Value {
        match &self.shape {
            Shape::Truth => Value::Bool(read_bits(row, at, 1) != 0),
            Shape::Whole { lowest, .. } => lowest
                .checked_add_unsigned(read_bits(row, at, self.bits))
                .map_or(Value::Null, Value::Int),
            Shape::Listed { values, .. } => usize::try_from(read_bits(row, at, self.bits))
                .ok()
                .and_then(|code| values.get(code))
                .cloned()
                .unwrap_or(Value::Null),
            Shape::Optional(inner) => {
                if read_bits(row, at, 1) == 0 {
                    Value::Null
                } else {
                    inner.decode(row, at + 1)
                }
            }
            Shape::Record(fields) => {
                let mut place = at;
                let mut built = Vec::with_capacity(fields.len());
                for (name, inner) in fields {
                    built.push((*name, inner.decode(row, place)));
                    place += inner.bits;
                }
                Value::record(built)
            }
            Shape::Set(item) => {
                let mut left = read_bits(row, at, self.bits);
                let mut items = BTreeSet::new();
                while left != 0 {
                    let rank = usize::try_from(left.trailing_zeros()).unwrap_or(usize::MAX);
                    if let Some(each) = item.values.get(rank) {
                        items.insert(each.clone());
                    }
                    left &= left.wrapping_sub(1);
                }
                Value::Set(Arc::new(items))
            }
            Shape::Map { key, value } => {
                let slot = value.bits + 1;
                let mut entries = BTreeMap::new();
                let mut place = at;
                for each_key in &key.values {
                    if read_bits(row, place, 1) != 0 {
                        entries.insert(each_key.clone(), value.decode(row, place + 1));
                    }
                    place += slot;
                }
                Value::Map(Arc::new(entries))
            }
            Shape::Sequence {
                item, length_bits, ..
            } => {
                let length = read_bits(row, at, *length_bits);
                let mut place = at + length_bits;
                let mut items = Vec::with_capacity(usize::try_from(length).unwrap_or(0));
                for _ in 0..length {
                    items.push(item.decode(row, place));
                    place += item.bits;
                }
                Value::Sequence(Arc::new(items))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Layout, read_bits, write_bits};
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
            Domain::Set(Box::new(Domain::Optional(Box::new(pick.clone())))),
            Domain::Map(
                Box::new(Domain::Int { low: 0, high: 2 }),
                Box::new(Domain::Sequence {
                    item: Box::new(Domain::Bool),
                    max: 2,
                }),
            ),
            Domain::Map(
                Box::new(pick),
                Box::new(Domain::Sequence {
                    item: Box::new(Domain::Int { low: 0, high: 1000 }),
                    max: 4,
                }),
            ),
        ]
    }

    const AT: u32 = 37;
    const MOST_LISTED: u128 = 1 << 14;

    fn wide_samples() -> Vec<Value> {
        let mut symbols = Symbols::default();
        let names: Vec<Value> = ["a", "b", "c"]
            .iter()
            .map(|name| Value::Str(symbols.intern(name)))
            .collect();
        let numbers = |all: &[i64]| Value::sequence(all.iter().copied().map(Value::Int).collect());
        let mut samples = vec![Value::map(std::collections::BTreeMap::new())];
        for (at, name) in names.iter().enumerate() {
            let lengths = [&[][..], &[1000], &[0, 999, 7], &[5, 6, 7, 8]];
            for (shift, items) in lengths.iter().enumerate() {
                let mut entries = vec![(name.clone(), numbers(items))];
                if let Some(other) = names.get((at + shift) % names.len())
                    && other != name
                {
                    entries.push((other.clone(), numbers(&[1, 2])));
                }
                samples.push(Value::map(entries.into_iter().collect()));
            }
        }
        samples
    }

    #[test]
    fn every_value_of_a_domain_has_its_own_bits_and_comes_back_from_them() {
        let all = domains();
        let last = all.len() - 1;
        for (at, domain) in all.into_iter().enumerate() {
            let flat = Layout::of(&domain).expect("fits");
            let words = usize::try_from((AT + flat.bits()).div_ceil(64) + 1).expect("small");
            let values = if domain.count() <= MOST_LISTED {
                domain.values()
            } else if at == last {
                wide_samples()
            } else {
                continue;
            };
            let mut seen = std::collections::HashMap::new();
            for value in &values {
                let mut row = vec![u64::MAX; words];
                assert!(flat.encode(value, &mut row, AT), "{value:?} fits");
                assert_eq!(flat.decode(&row, AT), *value, "{domain:?}");
                assert_eq!(
                    read_bits(&row, 0, AT),
                    (1 << AT) - 1,
                    "bits before are kept"
                );
                let mut clean = vec![0; words];
                assert!(flat.encode(value, &mut clean, AT), "{value:?} fits");
                let mut cleared = row.clone();
                write_bits(&mut cleared, 0, AT, 0);
                let end = AT + flat.bits();
                for bit in end..u32::try_from(words * 64).expect("small") {
                    write_bits(&mut cleared, bit, 1, 0);
                }
                assert_eq!(cleared, clean, "{value:?}: the same bits over any row");
                assert!(
                    seen.insert(clean, value.clone()).is_none(),
                    "{value:?}: its own bits"
                );
            }
        }
    }

    #[test]
    fn a_value_outside_the_domain_is_not_written() {
        let flat = Layout::of(&Domain::Sequence {
            item: Box::new(Domain::Int { low: 0, high: 2 }),
            max: 2,
        })
        .expect("fits");
        let mut row = vec![0; 1];
        assert!(!flat.encode(&Value::sequence(vec![Value::Int(3)]), &mut row, 0));
        assert!(!flat.encode(&Value::sequence(vec![Value::Int(0); 3]), &mut row, 0));
        assert!(!flat.encode(&Value::Int(0), &mut row, 0));
    }

    #[test]
    fn bits_that_cross_a_word_are_read_and_written_whole() {
        let mut row = vec![0; 2];
        write_bits(&mut row, 60, 10, 0b11_0101_1011);
        assert_eq!(read_bits(&row, 60, 10), 0b11_0101_1011);
        assert_eq!(row, [0b1011 << 60, 0b11_0101]);
    }
}
