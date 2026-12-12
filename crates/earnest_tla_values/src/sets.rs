use std::rc::Rc;

use crate::convert::interval_as_set;
use crate::error::ValueError;
use crate::text::Text;
use crate::value::{
    FunctionDomain, FunctionValue, InfiniteSet, LazySet, RecordValue, SetValue, Value,
};

type Answer<T> = Result<T, ValueError>;

fn error(message: String) -> ValueError {
    ValueError::new(message)
}

fn shown(value: &Value) -> Answer<String> {
    value.describe()
}

fn unlistable_filter<T>(filter: &crate::Deferred) -> Answer<T> {
    Err(error(format!(
        "Attempted to enumerate {{ x \\in S : p(x) }} when S:\n{}\nis not enumerable",
        shown(filter.domain())?
    )))
}

impl Value {
    /// Whether TLC can go through the value's elements: a listed set, an interval or a lazy set.
    /// Listing can still fail inside.
    #[must_use]
    pub fn is_enumerable(&self) -> bool {
        matches!(self, Value::Set(_) | Value::Interval(_) | Value::Lazy(_))
    }

    /// The elements of the set in the order TLC goes through them.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when the value, or a set it is made from, can't be listed, or when two
    /// elements can't be compared.
    pub fn enumerate(&self) -> Answer<Vec<Value>> {
        match self {
            Value::Set(set) => Ok(set.normalized()?.elements.clone()),
            Value::Interval(interval) => Ok(interval.elements()),
            Value::DeferredFilter(filter) => unlistable_filter(filter),
            Value::Lazy(lazy) => enumerate_lazy(lazy, self),
            _ => Err(error(format!(
                "Attempted to enumerate a value that is not a finite set:\n{}",
                shown(self)?
            ))),
        }
    }

    /// The set as a set given by its elements, normalized, as TLC converts a set to compare it.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when the set can't be listed.
    pub fn enumerated(&self) -> Answer<Option<Rc<SetValue>>> {
        match self {
            Value::Set(set) => Ok(Some(set.normalized()?)),
            Value::Interval(interval) => Ok(Some(interval_as_set(*interval))),
            Value::DeferredFilter(filter) => unlistable_filter(filter),
            Value::Lazy(lazy) => Ok(Some(listed_lazy(lazy, self)?)),
            _ => Ok(None),
        }
    }

    /// The number of elements of the set.
    ///
    /// # Errors
    ///
    /// Gives TLC's error for a set TLC can't count, such as `Nat`, or a count past 32 bits.
    pub fn size(&self) -> Answer<usize> {
        match self {
            Value::Set(set) => Ok(set.normalized()?.elements.len()),
            Value::Interval(interval) => Ok(interval.size()),
            Value::DeferredFilter(filter) => unlistable_filter(filter),
            Value::Lazy(lazy) => lazy_size(lazy, self),
            Value::Infinite(_) | Value::Sequences(_) => Err(error(format!(
                "Attempted to compute the number of elements in the overridden value {}.",
                shown(self)?
            ))),
            _ => Err(error(format!(
                "Attempted to compute the number of elements of the non-set value\n{}",
                shown(self)?
            ))),
        }
    }

    /// Whether the set has no element, decided as TLC decides it for each kind of set.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when deciding needs a set TLC can't list.
    pub fn is_empty_set(&self) -> Answer<bool> {
        match self {
            Value::Set(set) => Ok(set.elements.is_empty()),
            Value::Interval(interval) => Ok(interval.size() == 0),
            Value::Infinite(InfiniteSet::Any) => {
                Err(error("Shouldn't call isEmpty() on value ANY".to_owned()))
            }
            Value::Infinite(_) | Value::Sequences(_) => Ok(false),
            Value::DeferredFilter(filter) => unlistable_filter(filter),
            Value::Lazy(lazy) => match lazy.as_ref() {
                LazySet::Functions { domain, range } => {
                    Ok(!domain.is_empty_set()? && range.is_empty_set()?)
                }
                LazySet::Records { sets, .. } | LazySet::Product(sets) => {
                    for set in sets {
                        if set.is_empty_set()? {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                LazySet::PowerSet(_) => Ok(false),
                _ => Ok(enumerate_lazy(lazy, self)?.is_empty()),
            },
            _ => Err(error(format!(
                "Shouldn't call isEmpty() on value {}",
                shown(self)?
            ))),
        }
    }

    /// Whether the value is a finite set, decided as TLC's `isFinite` decides it for each kind.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when the value is not a set (such as an integer or string), or when TLC
    /// refuses to decide finiteness (such as `Nat \cap Int` or `Nat \ Int`).
    pub fn is_finite(&self) -> Answer<bool> {
        match self {
            Value::Set(_)
            | Value::Interval(_)
            | Value::Tuple(_)
            | Value::Record(_)
            | Value::Function(_) => Ok(true),
            Value::DeferredFunction(_) | Value::DeferredFilter(_) => Err(error(
                "Cannot determine finiteness without enumerating the domain".to_owned(),
            )),
            Value::Infinite(_) => Ok(false),
            Value::Sequences(range) => Ok(range.is_finite()? && range.is_empty_set()?),
            Value::Lazy(lazy) => is_finite_lazy(lazy, self),
            Value::Boolean(_) => Err(error(format!(
                "Attempted to check if the boolean {} is a finite set.",
                shown(self)?
            ))),
            Value::Integer(_) => Err(error(format!(
                "Attempted to check if the integer {} is a finite set.",
                shown(self)?
            ))),
            Value::String(_) => Err(error(format!(
                "Attempted to check if the string {} is a finite set.",
                shown(self)?
            ))),
            Value::Model(_) => Err(error(format!(
                "Attempted to check if the model value {} is a finite set.",
                shown(self)?
            ))),
        }
    }

    /// Whether `element` is in the set, asked as TLC asks each kind of set.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when the set can't answer for the element, such as a string in `Nat`.
    pub fn contains(&self, element: &Value) -> Answer<bool> {
        match self {
            Value::Set(set) => contains_listed(set, element),
            Value::Interval(interval) => {
                if let Value::Integer(integer) = element {
                    return Ok(interval.low <= *integer && *integer <= interval.high);
                }
                let untyped_model =
                    matches!(element, Value::Model(model) if model.kind().is_none());
                if interval.low <= interval.high && !untyped_model {
                    return Err(error(format!(
                        "Attempted to check if the value:\n{}\nis in the integer interval {}",
                        shown(element)?,
                        shown(self)?
                    )));
                }
                Ok(false)
            }
            Value::DeferredFilter(filter) => match filter.select(element)? {
                None => Ok(false),
                Some(Value::Boolean(member)) => Ok(member),
                Some(_) => Err(error(
                    "Set predicate did not evaluate to a Boolean".to_owned(),
                )),
            },
            Value::Infinite(infinite) => contains_infinite(*infinite, self, element),
            Value::Sequences(range) => contains_sequence(range, self, element),
            Value::Lazy(lazy) => contains_lazy(lazy, self, element),
            _ => Err(error(format!(
                "Attempted to check if the value:\n{}\nis an element of\n{}",
                shown(element)?,
                shown(self)?
            ))),
        }
    }
}

fn is_finite_lazy(lazy: &LazySet, set: &Value) -> Answer<bool> {
    match lazy {
        LazySet::PowerSet(base) => base.is_finite(),
        LazySet::Functions { domain, range } => {
            let finite_domain = domain.is_finite()?;
            if finite_domain && domain.is_empty_set()? {
                return Ok(true);
            }
            let finite_range = range.is_finite()?;
            if finite_range && range.is_empty_set()? {
                return Ok(true);
            }
            if finite_domain && finite_range {
                return Ok(true);
            }
            Ok(finite_range && range.size()? == 1)
        }
        LazySet::Records { sets, .. } | LazySet::Product(sets) => {
            let mut all_finite = true;
            for part_set in sets {
                if part_set.is_finite()? {
                    if part_set.is_empty_set()? {
                        return Ok(true);
                    }
                } else {
                    all_finite = false;
                }
            }
            Ok(all_finite)
        }
        LazySet::Union(left, right) => Ok(left.is_finite()? && right.is_finite()?),
        LazySet::Intersection(left, right) => {
            if !left.is_finite()? && !right.is_finite()? {
                return Err(error(format!(
                    "Attempted to check if the set {}is finite.",
                    shown(set)?
                )));
            }
            Ok(true)
        }
        LazySet::Difference(left, right) => {
            if left.is_finite()? {
                return Ok(true);
            }
            if !right.is_finite()? {
                return Err(error(format!(
                    "Attempted to check if the set {}is finite.",
                    shown(set)?
                )));
            }
            Ok(false)
        }
        LazySet::BigUnion(sets) => {
            if !sets.is_enumerable() {
                return Err(error(format!(
                    "Attempted to check if the nonenumerable set:\n{}\nis a finite set.",
                    shown(set)?
                )));
            }
            for element in sets.enumerate()? {
                if !element.is_finite()? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
    }
}

/// The lazy set as a normalized set given by its elements.
pub(crate) fn listed_lazy(lazy: &LazySet, set: &Value) -> Answer<Rc<SetValue>> {
    let elements = match lazy {
        LazySet::Functions { domain, .. } if domain.is_empty_set()? => {
            vec![Value::Tuple(Vec::new().into())]
        }
        LazySet::Functions { range, .. } if range.is_empty_set()? => Vec::new(),
        LazySet::Records { .. } | LazySet::Product(_) if set.is_empty_set()? => Vec::new(),
        _ => enumerate_lazy(lazy, set)?,
    };
    Rc::new(SetValue::new(elements)).normalized()
}

fn contains_listed(set: &Rc<SetValue>, element: &Value) -> Answer<bool> {
    if set.normalized {
        let elements = &set.elements;
        let mut low = 0;
        let mut high = elements.len();
        while low < high {
            let middle = low + (high - low) / 2;
            match element.compare(&elements[middle])? {
                std::cmp::Ordering::Less => high = middle,
                std::cmp::Ordering::Greater => low = middle + 1,
                std::cmp::Ordering::Equal => return Ok(true),
            }
        }
        return Ok(false);
    }
    for candidate in &set.elements {
        if candidate.equals(element)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A model value is in no set unless it is typed, when TLC refuses to ask.
fn model_member(element: &Value, set: &Value) -> Answer<Option<bool>> {
    let Value::Model(model) = element else {
        return Ok(None);
    };
    if model.kind().is_some() {
        return Err(error(format!(
            "Attempted to check if the typed model value {} is an element of\n{}",
            shown(element)?,
            shown(set)?
        )));
    }
    Ok(Some(false))
}

/// TLC's error when a set implemented in Java is asked about a value of the wrong kind.
fn not_member(element: &Value, set: &Value) -> Answer<ValueError> {
    Ok(ValueError::from_override(format!(
        "Attempted to check if the value:\n{}\nis an element of {}.",
        shown(element)?,
        shown(set)?
    )))
}

fn contains_infinite(infinite: InfiniteSet, set: &Value, element: &Value) -> Answer<bool> {
    if infinite == InfiniteSet::Any {
        return Ok(true);
    }
    if let Some(answer) = model_member(element, set)? {
        return Ok(answer);
    }
    match (infinite, element) {
        (InfiniteSet::Naturals, Value::Integer(integer)) => Ok(*integer >= 0),
        (InfiniteSet::Integers, Value::Integer(_)) | (InfiniteSet::Strings, Value::String(_)) => {
            Ok(true)
        }
        _ => Err(not_member(element, set)?),
    }
}

fn contains_sequence(range: &Value, set: &Value, element: &Value) -> Answer<bool> {
    let Some(elements) = element.as_tuple() else {
        if let Some(answer) = model_member(element, set)? {
            return Ok(answer);
        }
        return Err(not_member(element, set)?);
    };
    for part in elements.iter() {
        if !range.contains(part)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn contains_lazy(lazy: &LazySet, set: &Value, element: &Value) -> Answer<bool> {
    match lazy {
        LazySet::PowerSet(base) => {
            if !element.is_enumerable() {
                return Err(error(format!(
                    "Attempted to check if the non-enumerable value\n{}\nis element of\n{}",
                    shown(element)?,
                    shown(set)?
                )));
            }
            for part in element.enumerate()? {
                if !base.contains(&part)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        LazySet::Functions { domain, range } => contains_function(domain, range, set, element),
        LazySet::Records { names, sets } => {
            let Some(record) = element.as_record()? else {
                if let Some(answer) = model_member(element, set)? {
                    return Ok(answer);
                }
                return Err(error(format!(
                    "Attempted to check if non-record\n{}\nis in the set of records:\n{}",
                    element.print()?,
                    shown(set)?
                )));
            };
            contains_record(names, sets, &record)
        }
        LazySet::Product(sets) => contains_tuple(sets, set, element),
        LazySet::Union(left, right) => Ok(left.contains(element)? || right.contains(element)?),
        LazySet::Intersection(left, right) => {
            Ok(left.contains(element)? && right.contains(element)?)
        }
        LazySet::Difference(left, right) => {
            Ok(left.contains(element)? && !right.contains(element)?)
        }
        LazySet::BigUnion(sets) => {
            if !sets.is_enumerable() {
                return Err(error(format!(
                    "Attempted to check if:\n {}\nis an element of the non-enumerable set:\n {}",
                    shown(element)?,
                    shown(set)?
                )));
            }
            for member_set in sets.enumerate()? {
                if member_set.contains(element)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }
}

fn contains_function(domain: &Value, range: &Value, set: &Value, element: &Value) -> Answer<bool> {
    let Some(function) = element.as_function()? else {
        if let Some(answer) = model_member(element, set)? {
            return Ok(answer);
        }
        return Err(error(format!(
            "Attempted to check if \n{}\nwhich is not a TLC function value, is in the set of functions:\n{}",
            element.print()?,
            shown(set)?
        )));
    };
    let same_domain = match function.domain() {
        FunctionDomain::Interval(interval) => Value::Interval(*interval).equals(domain)?,
        FunctionDomain::Listed(_) => {
            let function = function.normalized()?;
            let FunctionDomain::Listed(listed) = function.domain() else {
                return Ok(false);
            };
            let listed = Value::Set(Rc::new(SetValue {
                elements: listed.clone(),
                normalized: true,
            }));
            domain.equals(&listed)?
        }
    };
    if !same_domain {
        return Ok(false);
    }
    for value in function.values() {
        if !range.contains(value)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn contains_record(
    names: &[crate::text::Text],
    sets: &[Value],
    record: &Rc<RecordValue>,
) -> Answer<bool> {
    let record = record.normalized()?;
    if names.len() != record.names.len() {
        return Ok(false);
    }
    for ((name, set), (field, value)) in names
        .iter()
        .zip(sets)
        .zip(record.names.iter().zip(&record.values))
    {
        if name != field || !set.contains(value)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn contains_tuple(sets: &[Value], set: &Value, element: &Value) -> Answer<bool> {
    let not_tuple = || -> Answer<ValueError> {
        Ok(error(format!(
            "Attempted to check if non-tuple\n{}\nis in the set of tuples:\n{}",
            shown(element)?,
            shown(set)?
        )))
    };
    let Some(elements) = element.as_tuple() else {
        let Some(function) = element.as_function()? else {
            if let Some(answer) = model_member(element, set)? {
                return Ok(answer);
            }
            return Err(not_tuple()?);
        };
        if let FunctionDomain::Listed(domain) = function.domain()
            && domain.iter().any(|key| !matches!(key, Value::Integer(_)))
        {
            return Err(not_tuple()?);
        }
        return Ok(false);
    };
    if elements.len() != sets.len() {
        return Ok(false);
    }
    for (part, part_set) in elements.iter().zip(sets) {
        if !part_set.contains(part)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Every choice of one element from each list, the last list changing fastest, as TLC's
/// enumerators of products go.
fn choices(lists: &[Vec<Value>]) -> Vec<Vec<Value>> {
    let mut chosen = vec![Vec::new()];
    for list in lists {
        let mut grown = Vec::with_capacity(chosen.len() * list.len());
        for choice in &chosen {
            for element in list {
                let mut longer = choice.clone();
                longer.push(element.clone());
                grown.push(longer);
            }
        }
        chosen = grown;
    }
    chosen
}

fn enumerate_lazy(lazy: &LazySet, set: &Value) -> Answer<Vec<Value>> {
    match lazy {
        LazySet::PowerSet(base) => power_set(base),
        LazySet::Functions { domain, range } => functions(domain, range),
        LazySet::Records { names, sets } => records(names, sets),
        LazySet::Product(sets) => tuples(sets),
        LazySet::Union(left, right) => {
            if !left.is_enumerable() || !right.is_enumerable() {
                return Err(error(format!(
                    "Attempted to enumerate S \\cup T when S:\n{}\nand T:\n{}\nare not both enumerable",
                    shown(left)?,
                    shown(right)?
                )));
            }
            let mut elements = left.enumerate()?;
            elements.extend(right.enumerate()?);
            Ok(elements)
        }
        LazySet::Intersection(left, right) => {
            let (listed, other) = if left.is_enumerable() {
                (left, right)
            } else if right.is_enumerable() {
                (right, left)
            } else {
                return Err(error(format!(
                    "Attempted to enumerate S \\cap T when neither S:\n{}\nnor T:\n{}\nis enumerable",
                    shown(left)?,
                    shown(right)?
                )));
            };
            let mut kept = Vec::new();
            for element in listed.enumerate()? {
                if other.contains(&element)? {
                    kept.push(element);
                }
            }
            Ok(kept)
        }
        LazySet::Difference(left, right) => {
            if !left.is_enumerable() {
                return Err(error(format!(
                    "Attempted to enumerate S \\ T when S:\n{}\nis not enumerable.",
                    shown(left)?
                )));
            }
            let mut kept = Vec::new();
            for element in left.enumerate()? {
                if !right.contains(&element)? {
                    kept.push(element);
                }
            }
            Ok(kept)
        }
        LazySet::BigUnion(sets) => {
            if !sets.is_enumerable() {
                return Err(error(format!(
                    "Attempted to enumerate the nonenumerable set:\n{}",
                    shown(set)?
                )));
            }
            let mut elements = Vec::new();
            for member_set in sets.enumerate()? {
                if !member_set.is_enumerable() {
                    return Err(error(
                        "Attempted to enumerate UNION(s), but some element of s is nonenumerable."
                            .to_owned(),
                    ));
                }
                elements.extend(member_set.enumerate()?);
            }
            Ok(elements)
        }
    }
}

fn records(names: &[Text], sets: &[Value]) -> Answer<Vec<Value>> {
    let mut lists = Vec::with_capacity(sets.len());
    for (name, field_set) in names.iter().zip(sets) {
        if !field_set.is_enumerable() {
            return Err(error(format!(
                "Attempted to enumerate a set of the form [l1 : v1, ..., ln : vn],\nbut can't enumerate the value of the `{}' field:\n{}",
                name.content(),
                shown(field_set)?
            )));
        }
        let elements = field_set.enumerate()?;
        if elements.is_empty() {
            return Ok(Vec::new());
        }
        lists.push(elements);
    }
    let records = choices(&lists)
        .into_iter()
        .map(|values| Value::Record(Rc::new(RecordValue::new(names.to_vec(), values))))
        .collect();
    Ok(records)
}

fn tuples(sets: &[Value]) -> Answer<Vec<Value>> {
    let mut lists = Vec::with_capacity(sets.len());
    for (i, part_set) in sets.iter().enumerate() {
        if !part_set.is_enumerable() {
            return Err(error(format!(
                "Attempted to enumerate a set of the form s1 \\X s2 ... \\X sn,\nbut can't enumerate s{i}:\n{}",
                shown(part_set)?
            )));
        }
        let elements = part_set.enumerate()?;
        if elements.is_empty() {
            return Ok(Vec::new());
        }
        lists.push(elements);
    }
    Ok(choices(&lists)
        .into_iter()
        .map(|parts| Value::Tuple(parts.into()))
        .collect())
}

/// The subsets of a set by size, then in TLC's order of their elements: the normalized order of
/// a set of sets.
fn power_set(base: &Value) -> Answer<Vec<Value>> {
    let mut subsets = Vec::new();
    visit_subsets(base, |elements, indices| {
        let chosen = indices.iter().map(|&i| elements[i].clone()).collect();
        subsets.push(Value::Set(Rc::new(SetValue {
            elements: chosen,
            normalized: true,
        })));
        Ok(())
    })?;
    Ok(subsets)
}

pub(crate) fn visit_subsets(
    base: &Value,
    mut visit: impl FnMut(&[Value], &[usize]) -> Answer<()>,
) -> Answer<()> {
    let _ = base.size()?;
    let Some(listed) = base.enumerated()? else {
        return Err(error(format!(
            "Attempted to compute the value of an expression of form\nSUBSET S, but S is a non-enumerable value:\n{}",
            shown(base)?
        )));
    };
    let elements = &listed.elements;
    let count = elements.len();
    for size in 0..=count {
        let mut indices: Vec<usize> = (0..size).collect();
        loop {
            visit(elements, &indices)?;
            let Some(position) = (0..size).rev().find(|&i| indices[i] != i + count - size) else {
                break;
            };
            indices[position] += 1;
            for i in position + 1..size {
                indices[i] = indices[i - 1] + 1;
            }
        }
    }
    Ok(())
}

fn functions(domain: &Value, range: &Value) -> Answer<Vec<Value>> {
    let keys = if let Value::Interval(interval) = domain {
        interval.elements()
    } else {
        match domain.enumerated()? {
            Some(listed) => listed.elements.clone(),
            None => {
                return Err(error(format!(
                    "Attempted to enumerate a set of the form [D -> R],but the domain D:\n{}\ncannot be enumerated.",
                    shown(domain)?
                )));
            }
        }
    };
    if keys.is_empty() {
        let empty = match domain {
            Value::Interval(interval) => FunctionValue::over_interval(*interval, Vec::new()),
            _ => FunctionValue::over_listed(Vec::new(), Vec::new()),
        };
        return Ok(vec![Value::Function(Rc::new(empty))]);
    }
    if !range.is_enumerable() {
        return Err(error(format!(
            "Attempted to enumerate a set of the form [D -> R],but the range R:\n{}\ncannot be enumerated.",
            shown(range)?
        )));
    }
    let targets = range.enumerate()?;
    let lists = vec![targets; keys.len()];
    let mut listed = Vec::new();
    for values in choices(&lists) {
        let function = if let Value::Interval(interval) = domain {
            FunctionValue::over_interval(*interval, values)
        } else {
            let mut function = FunctionValue::over_listed(keys.clone(), values);
            function.normalized = true;
            function
        };
        listed.push(Value::Function(Rc::new(function)));
    }
    Ok(listed)
}

fn lazy_size(lazy: &LazySet, set: &Value) -> Answer<usize> {
    match lazy {
        LazySet::PowerSet(base) => {
            let size = base.size()?;
            if size >= 31 {
                return Err(error(format!(
                    "Overflow when computing the number of elements in:\n{}",
                    shown(set)?
                )));
            }
            Ok(1 << size)
        }
        LazySet::Functions { domain, range } => {
            if domain.is_empty_set()? {
                return Ok(1);
            }
            if range.is_empty_set()? {
                return Ok(0);
            }
            let range_size = range.size()?;
            if range_size == 1 {
                return Ok(1);
            }
            let domain_size = domain.size()?;
            let mut size: i64 = 1;
            for _ in 0..domain_size {
                size = size.saturating_mul(i64::try_from(range_size).unwrap_or(i64::MAX));
                if size > i64::from(i32::MAX) {
                    return Err(error(format!(
                        "Overflow when computing the number of elements in:\n{}",
                        shown(set)?
                    )));
                }
            }
            Ok(usize::try_from(size).unwrap_or(usize::MAX))
        }
        LazySet::Records { sets, .. } | LazySet::Product(sets) => {
            if set.is_empty_set()? {
                return Ok(0);
            }
            let mut count = 1usize;
            for component in sets {
                count = count.saturating_mul(component.size()?);
                if i32::try_from(count).is_err() {
                    return Err(error(format!(
                        "Overflow when computing the number of elements in {}",
                        shown(set)?
                    )));
                }
            }
            Ok(count)
        }
        _ => Ok(set.enumerated()?.map_or(0, |listed| listed.elements.len())),
    }
}
