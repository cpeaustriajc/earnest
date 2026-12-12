use crate::error::ValueError;
use crate::sets::listed_lazy;
use crate::value::{FunctionDomain, Interval, Value};

use crate::polynomials::POLYNOMIALS;
use std::sync::OnceLock;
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

struct Table([u64; 256]);
static TABLES: [OnceLock<Table>; POLYNOMIALS.len()] =
    [const { OnceLock::new() }; POLYNOMIALS.len()];

/// TLC's indexed FP64 polynomial and its byte lookup table.
#[derive(Clone, Copy)]
pub struct FingerprintPolynomial {
    index: usize,
    table: &'static Table,
}

impl std::fmt::Debug for FingerprintPolynomial {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("FingerprintPolynomial")
            .field(&self.index)
            .finish()
    }
}

impl Default for FingerprintPolynomial {
    fn default() -> Self {
        Self::at(0).expect("TLC defines a default polynomial")
    }
}

impl FingerprintPolynomial {
    /// Selects the polynomial at a TLC `-fp` index, or returns None for unknown indices.
    #[must_use]
    pub fn at(index: usize) -> Option<Self> {
        (index < POLYNOMIALS.len()).then(|| Self::selected(index))
    }

    fn selected(index: usize) -> Self {
        let table = TABLES[index].get_or_init(|| Table(build_table(POLYNOMIALS[index])));
        Self { index, table }
    }

    /// The initial state of the selected polynomial.
    #[must_use]
    pub fn start(self) -> Fingerprint {
        Fingerprint {
            value: POLYNOMIALS[self.index],
            index: self.index,
        }
    }

    /// Extends a word produced with this polynomial while the caller permits traversal.
    ///
    /// # Errors
    ///
    /// Returns an error on cancellation or if the value cannot be fingerprinted.
    pub fn extend_while(
        self,
        previous: Fingerprint,
        value: &Value,
        mut proceed: impl FnMut() -> bool,
    ) -> Result<Fingerprint, ValueError> {
        let value = self
            .table
            .extend_value(previous.value, value, &mut proceed)?;
        Ok(Fingerprint {
            value,
            index: self.index,
        })
    }
}

/// A 64-bit fingerprint computed with TLC's `FP64` polynomial over GF(2).
///
/// Each fingerprint retains the polynomial selected at creation. `Fingerprint::new`
/// selects TLC's default polynomial (`FP64.Polys[0]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fingerprint {
    value: u64,
    index: usize,
}

impl Fingerprint {
    /// Starts a fingerprint from TLC's initial `FP64` state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            value: POLYNOMIALS[0],
            index: 0,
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
        proceed: impl FnMut() -> bool,
    ) -> Result<Self, ValueError> {
        FingerprintPolynomial::selected(self.index).extend_while(self, value, proceed)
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

impl Table {
    fn extend_byte(&self, state: u64, byte: u8) -> u64 {
        let low = state.to_le_bytes()[0];
        (state >> 8) ^ self.0[usize::from(byte ^ low)]
    }

    fn extend_integer(&self, mut state: u64, integer: i32) -> u64 {
        for byte in integer.to_le_bytes() {
            state = self.extend_byte(state, byte);
        }
        state
    }

    fn extend_string(&self, mut state: u64, content: &str) -> u64 {
        let utf16_count = i32::try_from(content.encode_utf16().count()).unwrap_or(i32::MAX);
        state = self.extend_byte(state, TAG_STRING);
        state = self.extend_integer(state, utf16_count);
        for unit in content.encode_utf16() {
            state = self.extend_byte(state, unit.to_le_bytes()[0]);
        }
        state
    }

    fn extend_set_elements(
        &self,
        mut state: u64,
        elements: &[Value],
        proceed: &mut impl FnMut() -> bool,
    ) -> Result<u64, ValueError> {
        let count = i32::try_from(elements.len()).unwrap_or(i32::MAX);
        state = self.extend_byte(state, TAG_SET);
        state = self.extend_integer(state, count);
        for element in elements {
            state = self.extend_value(state, element, proceed)?;
        }
        Ok(state)
    }

    fn extend_interval(
        &self,
        mut state: u64,
        interval: Interval,
        proceed: &mut impl FnMut() -> bool,
    ) -> Result<u64, ValueError> {
        let size = interval.size();
        let count = i32::try_from(size).unwrap_or(i32::MAX);
        state = self.extend_byte(state, TAG_SET);
        state = self.extend_integer(state, count);
        for i in 0..size {
            if !proceed() {
                return Err(ValueError::new(
                    "Fingerprint calculation interrupted".to_owned(),
                ));
            }
            let element = i32::try_from(interval.element(i)).unwrap_or(i32::MAX);
            state = self.extend_byte(state, TAG_INTEGER);
            state = self.extend_integer(state, element);
        }
        Ok(state)
    }

    fn extend_lazy(
        &self,
        mut state: u64,
        value: &Value,
        lazy: &crate::value::LazySet,
        proceed: &mut impl FnMut() -> bool,
    ) -> Result<u64, ValueError> {
        if let crate::value::LazySet::PowerSet(base) = lazy {
            state = self.extend_byte(state, TAG_SET);
            state = self.extend_integer(state, i32::try_from(value.size()?).unwrap_or(i32::MAX));
            crate::sets::visit_subsets(base, |elements, indices| {
                state = self.extend_byte(state, TAG_SET);
                state =
                    self.extend_integer(state, i32::try_from(indices.len()).unwrap_or(i32::MAX));
                for &index in indices {
                    state = self.extend_value(state, &elements[index], proceed)?;
                }
                Ok(())
            })?;
            return Ok(state);
        }
        let listed = listed_lazy(lazy, value)?;
        self.extend_set_elements(state, &listed.elements, proceed)
    }

    fn extend_value(
        &self,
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
                state = self.extend_byte(state, TAG_BOOLEAN);
                let marker = if *boolean { b't' } else { b'f' };
                Ok(self.extend_byte(state, marker))
            }
            Value::Integer(integer) => {
                state = self.extend_byte(state, TAG_INTEGER);
                Ok(self.extend_integer(state, *integer))
            }
            Value::String(text) => Ok(self.extend_string(state, text.content())),
            Value::Model(model) => {
                state = self.extend_byte(state, TAG_MODEL);
                for byte in model.name().token().to_le_bytes() {
                    state = self.extend_byte(state, byte);
                }
                Ok(state)
            }
            Value::Set(set) => {
                let normalized = set.normalized()?;
                self.extend_set_elements(state, &normalized.elements, proceed)
            }
            Value::Interval(interval) => self.extend_interval(state, *interval, proceed),
            Value::Tuple(elements) => {
                let count = i32::try_from(elements.len()).unwrap_or(i32::MAX);
                state = self.extend_byte(state, TAG_FUNCTION);
                state = self.extend_integer(state, count);
                for (i, element) in elements.iter().enumerate() {
                    let index = i32::try_from(i + 1).unwrap_or(i32::MAX);
                    state = self.extend_byte(state, TAG_INTEGER);
                    state = self.extend_integer(state, index);
                    state = self.extend_value(state, element, proceed)?;
                }
                Ok(state)
            }
            Value::Record(record) => {
                let normalized = record.normalized()?;
                let count = i32::try_from(normalized.values.len()).unwrap_or(i32::MAX);
                state = self.extend_byte(state, TAG_FUNCTION);
                state = self.extend_integer(state, count);
                for (name, field_value) in normalized.names.iter().zip(&normalized.values) {
                    state = self.extend_string(state, name.content());
                    state = self.extend_value(state, field_value, proceed)?;
                }
                Ok(state)
            }
            Value::Function(function) => {
                let normalized = function.normalized()?;
                let count = i32::try_from(normalized.values.len()).unwrap_or(i32::MAX);
                state = self.extend_byte(state, TAG_FUNCTION);
                state = self.extend_integer(state, count);
                match &normalized.domain {
                    FunctionDomain::Interval(interval) => {
                        for (i, mapped) in normalized.values.iter().enumerate() {
                            let key = i32::try_from(interval.element(i)).unwrap_or(i32::MAX);
                            state = self.extend_byte(state, TAG_INTEGER);
                            state = self.extend_integer(state, key);
                            state = self.extend_value(state, mapped, proceed)?;
                        }
                    }
                    FunctionDomain::Listed(domain) => {
                        for (key, mapped) in domain.iter().zip(&normalized.values) {
                            state = self.extend_value(state, key, proceed)?;
                            state = self.extend_value(state, mapped, proceed)?;
                        }
                    }
                }
                Ok(state)
            }
            Value::Lazy(lazy) => self.extend_lazy(state, value, lazy, proceed),
            Value::DeferredFunction(_) | Value::DeferredFilter(_) => Err(ValueError::new(
                "Cannot fingerprint a deferred value over a non-enumerable domain".to_owned(),
            )),
            Value::Infinite(_) | Value::Sequences(_) => Err(ValueError::new(format!(
                "TLC has found a state in which the value of a variable contains {}",
                value.describe()?
            ))),
        }
    }
}
