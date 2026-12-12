//! The values TLC computes with, compared, normalized and printed as TLC 1.8.0 does.
//!
//! A [`Value`] is a boolean, a 32-bit integer, a string, a model value, a set, an interval, a
//! tuple, a record or a function with a finite domain. [`Value::compare`] and [`Value::equals`]
//! follow TLC's `compareTo` and `equals` case for case, errors included, so a sort, a `CHOOSE`
//! or a test for equality agrees with TLC's. [`Value::print`] writes a value as TLC does.
//!
//! Strings are ordered as TLC orders them: by the order they were first interned in, not
//! alphabetically. An [`InternTable`] gives each string its [`Text`]; intern them in TLC's order
//! to get TLC's results.

mod compare;
mod convert;
mod deferred;
mod error;
mod fingerprint;
mod normalize;
mod operations;
mod polynomials;
mod pretty;
mod print;
mod sets;
mod text;
mod value;

pub use deferred::Deferred;
pub use error::ValueError;
pub use fingerprint::{Fingerprint, FingerprintPolynomial};
pub use pretty::pretty;
pub use text::{InternTable, Text};
pub use value::{
    FunctionDomain, FunctionValue, InfiniteSet, Interval, LazySet, ModelValue, RecordValue,
    SetValue, Value,
};
