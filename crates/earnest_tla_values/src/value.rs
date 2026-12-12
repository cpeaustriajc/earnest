use std::rc::Rc;

use crate::text::Text;

/// A value TLC computes with.
///
/// Sets, records and functions keep the order they were built in until they are normalized, as
/// TLC's do, because TLC prints and reports some of them in that order.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Value {
    /// `TRUE` or `FALSE`.
    Boolean(bool),
    /// A 32-bit integer, the only integers TLC keeps in a state.
    Integer(i32),
    /// A string, ordered by when it was interned.
    String(Text),
    /// A model value, named in the TLC configuration.
    Model(ModelValue),
    /// A set given by its elements.
    Set(Rc<SetValue>),
    /// The integers from `low` to `high`, written `low..high`.
    Interval(Interval),
    /// A tuple, the function from `1..n` to its elements.
    Tuple(Rc<[Value]>),
    /// A record, the function from its field names to its values.
    Record(Rc<RecordValue>),
    /// Any other function with a finite domain.
    Function(Rc<FunctionValue>),
    /// A function over a domain that cannot be enumerated.
    DeferredFunction(Rc<crate::Deferred>),
    /// The elements of a non-enumerable set satisfying a predicate.
    DeferredFilter(Rc<crate::Deferred>),
    /// A set TLC can't list, such as `Nat`, that only answers whether a value is in it.
    Infinite(InfiniteSet),
    /// `Seq(S)`, the sequences of elements of `S`, which TLC implements in Java and which only
    /// answers whether a value is in it.
    Sequences(Rc<Value>),
    /// A set TLC keeps as the expression that made it, such as `SUBSET S`, and lists only when
    /// it must.
    Lazy(Rc<LazySet>),
}

/// A set of the language or the standard modules that TLC can't list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InfiniteSet {
    /// `Nat`, from `Naturals`.
    Naturals,
    /// `Int`, from `Integers`.
    Integers,
    /// `STRING`, the set of all strings.
    Strings,
    /// `ANY`, the universal set from `TLC`.
    Any,
}

impl InfiniteSet {
    /// The name the set is written with, which TLC prints.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            InfiniteSet::Naturals => "Nat",
            InfiniteSet::Integers => "Int",
            InfiniteSet::Strings => "STRING",
            InfiniteSet::Any => "ANY",
        }
    }
}

/// A set kept as the expression that made it, as TLC keeps it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum LazySet {
    /// `SUBSET S`.
    PowerSet(Value),
    /// `[S -> T]`.
    Functions {
        /// `S`.
        domain: Value,
        /// `T`.
        range: Value,
    },
    /// `[a : S, b : T]`, its fields sorted by name in TLC's order of strings.
    Records {
        /// The field names.
        names: Vec<Text>,
        /// The set each field takes its values from.
        sets: Vec<Value>,
    },
    /// `S \X T`.
    Product(Vec<Value>),
    /// `S \cup T` where neither set is listed.
    Union(Value, Value),
    /// `S \cap T` where neither set is listed.
    Intersection(Value, Value),
    /// `S \ T` where `S` is not listed.
    Difference(Value, Value),
    /// `UNION S` where `S` or one of its elements is not listed.
    BigUnion(Value),
}

impl LazySet {
    /// `[a : S, b : T]` with its fields sorted as TLC sorts them.
    #[must_use]
    pub fn records(names: Vec<Text>, sets: Vec<Value>) -> Self {
        let mut fields: Vec<(Text, Value)> = names.into_iter().zip(sets).collect();
        fields.sort_by(|left, right| left.0.cmp(&right.0));
        let (names, sets) = fields.into_iter().unzip();
        LazySet::Records { names, sets }
    }
}

/// A model value: a name equal only to itself.
///
/// A name of three or more characters whose second is `_`, such as `p_1`, is typed by its first
/// character. TLC refuses to compare a typed model value with anything but a model value of the
/// same type or an untyped one, while an untyped model value is simply unequal to the rest.
#[derive(Clone, Debug)]
pub struct ModelValue {
    name: Text,
    kind: Option<char>,
}

impl ModelValue {
    /// The model value named `name`, typed by the name as TLC types it.
    #[must_use]
    pub fn new(name: Text) -> Self {
        let mut characters = name.content().chars();
        let first = characters.next();
        let second = characters.next();
        let has_more = characters.next().is_some();
        let kind = if has_more && second == Some('_') {
            first
        } else {
            None
        };
        Self { name, kind }
    }

    /// The name the configuration gives the value.
    #[must_use]
    pub fn name(&self) -> &Text {
        &self.name
    }

    /// The type of the value: the first character of its name when it is typed.
    #[must_use]
    pub fn kind(&self) -> Option<char> {
        self.kind
    }
}

/// The integers from `low` to `high`, empty when `high` is below `low`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    /// The smallest integer included.
    pub low: i32,
    /// The largest integer included.
    pub high: i32,
}

impl Interval {
    /// The number of integers in the interval.
    #[must_use]
    pub fn size(self) -> usize {
        if self.high < self.low {
            return 0;
        }
        let difference = i64::from(self.high) - i64::from(self.low);
        usize::try_from(difference + 1).unwrap_or(usize::MAX)
    }

    /// The integer at `index`, counted from 0.
    #[must_use]
    pub fn element(self, index: usize) -> i64 {
        let offset = i64::try_from(index).unwrap_or(i64::MAX);
        i64::from(self.low) + offset
    }

    pub(crate) fn elements(self) -> Vec<Value> {
        if self.high < self.low {
            return Vec::new();
        }
        (self.low..=self.high).map(Value::Integer).collect()
    }
}

/// The elements of a set, in the order they were given until the set is normalized.
#[derive(Clone, Debug)]
pub struct SetValue {
    pub(crate) elements: Vec<Value>,
    pub(crate) normalized: bool,
}

impl SetValue {
    /// The set of these elements. It may list an element more than once until it is normalized.
    #[must_use]
    pub fn new(elements: Vec<Value>) -> Self {
        Self {
            elements,
            normalized: false,
        }
    }

    /// The elements as they are kept now: sorted and without repeats once normalized.
    #[must_use]
    pub fn elements(&self) -> &[Value] {
        &self.elements
    }

    /// Whether the elements are sorted in TLC's order, each once.
    #[must_use]
    pub fn is_normalized(&self) -> bool {
        self.normalized
    }
}

/// The fields of a record, in the order they were given until the record is normalized.
#[derive(Clone, Debug)]
pub struct RecordValue {
    pub(crate) names: Vec<Text>,
    pub(crate) values: Vec<Value>,
    pub(crate) normalized: bool,
}

impl RecordValue {
    /// The record with these fields in this order, not yet normalized.
    ///
    /// # Panics
    ///
    /// Panics if `names` and `values` have different lengths.
    #[must_use]
    pub fn new(names: Vec<Text>, values: Vec<Value>) -> Self {
        assert_eq!(
            names.len(),
            values.len(),
            "a record needs one value per field"
        );
        Self {
            names,
            values,
            normalized: false,
        }
    }

    /// The field names as they are kept now.
    #[must_use]
    pub fn names(&self) -> &[Text] {
        &self.names
    }

    /// The value of each field, in the order of [`RecordValue::names`].
    #[must_use]
    pub fn values(&self) -> &[Value] {
        &self.values
    }

    /// Whether the fields are sorted in TLC's order.
    #[must_use]
    pub fn is_normalized(&self) -> bool {
        self.normalized
    }
}

/// The domain of a [`FunctionValue`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum FunctionDomain {
    /// An interval of integers, always in order.
    Interval(Interval),
    /// The listed values, in the order they were given until the function is normalized.
    Listed(Vec<Value>),
}

/// A function with a finite domain, kept as its domain and one value per domain element.
#[derive(Clone, Debug)]
pub struct FunctionValue {
    pub(crate) domain: FunctionDomain,
    pub(crate) values: Vec<Value>,
    pub(crate) normalized: bool,
}

impl FunctionValue {
    /// The function from the integers of `interval` to `values`, in order.
    ///
    /// # Panics
    ///
    /// Panics if `values` doesn't hold one value per integer of the interval.
    #[must_use]
    pub fn over_interval(interval: Interval, values: Vec<Value>) -> Self {
        assert_eq!(
            interval.size(),
            values.len(),
            "a function needs one value per domain element"
        );
        Self {
            domain: FunctionDomain::Interval(interval),
            values,
            normalized: true,
        }
    }

    /// The function from each of `domain` to the value at the same place in `values`.
    ///
    /// # Panics
    ///
    /// Panics if `domain` and `values` have different lengths.
    #[must_use]
    pub fn over_listed(domain: Vec<Value>, values: Vec<Value>) -> Self {
        assert_eq!(
            domain.len(),
            values.len(),
            "a function needs one value per domain element"
        );
        Self {
            domain: FunctionDomain::Listed(domain),
            values,
            normalized: false,
        }
    }

    /// The domain as it is kept now.
    #[must_use]
    pub fn domain(&self) -> &FunctionDomain {
        &self.domain
    }

    /// The value of each domain element, in the order of the domain.
    #[must_use]
    pub fn values(&self) -> &[Value] {
        &self.values
    }

    /// Whether the domain is sorted in TLC's order.
    #[must_use]
    pub fn is_normalized(&self) -> bool {
        self.normalized
    }

    pub(crate) fn domain_value(&self, index: usize) -> Value {
        match &self.domain {
            FunctionDomain::Interval(interval) => {
                let element = interval.element(index);
                Value::Integer(i32::try_from(element).unwrap_or(i32::MAX))
            }
            FunctionDomain::Listed(domain) => domain[index].clone(),
        }
    }
}
