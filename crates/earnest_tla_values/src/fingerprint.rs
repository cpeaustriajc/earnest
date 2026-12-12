use crate::error::ValueError;
use crate::sets::listed_lazy;
use crate::value::{FunctionDomain, Interval, Value};

const DEFAULT_POLYNOMIAL: u64 = 0x9114_98AE_0E66_BAD6;
const ONE: u64 = 1u64 << 63;

const TAG_BOOLEAN: u8 = 0;
const TAG_INTEGER: u8 = 1;
const TAG_STRING: u8 = 3;
const TAG_SET: u8 = 5;
const TAG_FUNCTION: u8 = 9;
const TAG_MODEL: u8 = 21;

const fn build_table(polynomial: u64) -> [u64; 256] {
    let mut powers = [0u64; 72];
    let mut current = ONE;
    let mut i = 0;
    while i < 72 {
        powers[i] = current;
        let mask = if (current & 1) != 0 { polynomial } else { 0 };
        current = (current >> 1) ^ mask;
        i += 1;
    }
    let mut table = [0u64; 256];
    let mut byte = 0usize;
    while byte < 256 {
        let mut entry = 0u64;
        let mut bit = 0usize;
        while bit < 8 {
            if (byte & (1usize << bit)) != 0 {
                entry ^= powers[71 - bit];
            }
            bit += 1;
        }
        table[byte] = entry;
        byte += 1;
    }
    table
}

const DEFAULT_TABLE: [u64; 256] = build_table(DEFAULT_POLYNOMIAL);

/// A 64-bit fingerprint computed with TLC's `FP64` polynomial over GF(2).
///
/// Fingerprints start from TLC's default polynomial (`FP64.Polys[0]`) and extend byte by byte in
/// the exact order TLC hashes values and states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fingerprint {
    value: u64,
}

impl Fingerprint {
    /// Starts a fingerprint from TLC's initial `FP64` state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            value: DEFAULT_POLYNOMIAL,
        }
    }

    /// Incorporates `value` into this fingerprint in TLC's canonical order.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when `value` contains an infinite set, `Seq(S)`, or a set whose elements
    /// cannot be listed or compared.
    pub fn extend(self, value: &Value) -> Result<Self, ValueError> {
        self.extend_while(value, || true)
    }

    /// Extends the fingerprint while the caller allows traversal to continue.
    ///
    /// # Errors
    ///
    /// Returns an error on cancellation or when the value cannot be fingerprinted.
    /// No partial fingerprint is returned.
    pub fn extend_while(
        self,
        value: &Value,
        mut proceed: impl FnMut() -> bool,
    ) -> Result<Self, ValueError> {
        let extended = extend_value(self.value, value, &mut proceed)?;
        Ok(Self { value: extended })
    }

    /// The raw 64-bit fingerprint word.
    #[must_use]
    pub fn raw(self) -> u64 {
        self.value
    }
}

impl Default for Fingerprint {
    fn default() -> Self {
        Self::new()
    }
}

impl Value {
    /// Computes TLC's 64-bit fingerprint for this value.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when the value contains an infinite set, `Seq(S)`, or a set whose
    /// elements cannot be listed or compared.
    pub fn fingerprint(&self) -> Result<Fingerprint, ValueError> {
        Fingerprint::new().extend(self)
    }
}

fn extend_byte(state: u64, byte: u8) -> u64 {
    let low = state.to_le_bytes()[0];
    (state >> 8) ^ DEFAULT_TABLE[usize::from(byte ^ low)]
}

fn extend_integer(mut state: u64, integer: i32) -> u64 {
    for byte in integer.to_le_bytes() {
        state = extend_byte(state, byte);
    }
    state
}

fn extend_string(mut state: u64, content: &str) -> u64 {
    let utf16_count = i32::try_from(content.encode_utf16().count()).unwrap_or(i32::MAX);
    state = extend_byte(state, TAG_STRING);
    state = extend_integer(state, utf16_count);
    for unit in content.encode_utf16() {
        state = extend_byte(state, unit.to_le_bytes()[0]);
    }
    state
}

fn extend_set_elements(
    mut state: u64,
    elements: &[Value],
    proceed: &mut impl FnMut() -> bool,
) -> Result<u64, ValueError> {
    let count = i32::try_from(elements.len()).unwrap_or(i32::MAX);
    state = extend_byte(state, TAG_SET);
    state = extend_integer(state, count);
    for element in elements {
        state = extend_value(state, element, proceed)?;
    }
    Ok(state)
}

fn extend_interval(
    mut state: u64,
    interval: Interval,
    proceed: &mut impl FnMut() -> bool,
) -> Result<u64, ValueError> {
    let size = interval.size();
    let count = i32::try_from(size).unwrap_or(i32::MAX);
    state = extend_byte(state, TAG_SET);
    state = extend_integer(state, count);
    for i in 0..size {
        if !proceed() {
            return Err(ValueError::new(
                "Fingerprint calculation interrupted".to_owned(),
            ));
        }
        let element = i32::try_from(interval.element(i)).unwrap_or(i32::MAX);
        state = extend_byte(state, TAG_INTEGER);
        state = extend_integer(state, element);
    }
    Ok(state)
}

fn extend_value(
    mut state: u64,
    value: &Value,
    proceed: &mut impl FnMut() -> bool,
) -> Result<u64, ValueError> {
    if !proceed() {
        return Err(ValueError::new(
            "Fingerprint calculation interrupted".to_owned(),
        ));
    }
    match value {
        Value::Boolean(boolean) => {
            state = extend_byte(state, TAG_BOOLEAN);
            let marker = if *boolean { b't' } else { b'f' };
            Ok(extend_byte(state, marker))
        }
        Value::Integer(integer) => {
            state = extend_byte(state, TAG_INTEGER);
            Ok(extend_integer(state, *integer))
        }
        Value::String(text) => Ok(extend_string(state, text.content())),
        Value::Model(model) => {
            state = extend_byte(state, TAG_MODEL);
            for byte in model.name().token().to_le_bytes() {
                state = extend_byte(state, byte);
            }
            Ok(state)
        }
        Value::Set(set) => {
            let normalized = set.normalized()?;
            extend_set_elements(state, &normalized.elements, proceed)
        }
        Value::Interval(interval) => extend_interval(state, *interval, proceed),
        Value::Tuple(elements) => {
            let count = i32::try_from(elements.len()).unwrap_or(i32::MAX);
            state = extend_byte(state, TAG_FUNCTION);
            state = extend_integer(state, count);
            for (i, element) in elements.iter().enumerate() {
                let index = i32::try_from(i + 1).unwrap_or(i32::MAX);
                state = extend_byte(state, TAG_INTEGER);
                state = extend_integer(state, index);
                state = extend_value(state, element, proceed)?;
            }
            Ok(state)
        }
        Value::Record(record) => {
            let normalized = record.normalized()?;
            let count = i32::try_from(normalized.values.len()).unwrap_or(i32::MAX);
            state = extend_byte(state, TAG_FUNCTION);
            state = extend_integer(state, count);
            for (name, field_value) in normalized.names.iter().zip(&normalized.values) {
                state = extend_string(state, name.content());
                state = extend_value(state, field_value, proceed)?;
            }
            Ok(state)
        }
        Value::Function(function) => {
            let normalized = function.normalized()?;
            let count = i32::try_from(normalized.values.len()).unwrap_or(i32::MAX);
            state = extend_byte(state, TAG_FUNCTION);
            state = extend_integer(state, count);
            match &normalized.domain {
                FunctionDomain::Interval(interval) => {
                    for (i, mapped) in normalized.values.iter().enumerate() {
                        let key = i32::try_from(interval.element(i)).unwrap_or(i32::MAX);
                        state = extend_byte(state, TAG_INTEGER);
                        state = extend_integer(state, key);
                        state = extend_value(state, mapped, proceed)?;
                    }
                }
                FunctionDomain::Listed(domain) => {
                    for (key, mapped) in domain.iter().zip(&normalized.values) {
                        state = extend_value(state, key, proceed)?;
                        state = extend_value(state, mapped, proceed)?;
                    }
                }
            }
            Ok(state)
        }
        Value::Lazy(lazy) => {
            if let crate::value::LazySet::PowerSet(base) = lazy.as_ref() {
                state = extend_byte(state, TAG_SET);
                state = extend_integer(state, i32::try_from(value.size()?).unwrap_or(i32::MAX));
                crate::sets::visit_subsets(base, |elements, indices| {
                    state = extend_byte(state, TAG_SET);
                    state = extend_integer(state, i32::try_from(indices.len()).unwrap_or(i32::MAX));
                    for &index in indices {
                        state = extend_value(state, &elements[index], proceed)?;
                    }
                    Ok(())
                })?;
                return Ok(state);
            }
            let listed = listed_lazy(lazy, value)?;
            extend_set_elements(state, &listed.elements, proceed)
        }
        Value::Infinite(_) | Value::Sequences(_) => Err(ValueError::new(format!(
            "TLC has found a state in which the value of a variable contains {}",
            value.describe()?
        ))),
    }
}
