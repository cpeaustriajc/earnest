use crate::json::{Expression as Quint, Scheme};
use crate::reader::{Read, Reader, endless};
use earnest_ir::{
    Expression, MapOperator, Math, Operator, Order, SequenceOperator, SetOperator, Shelf, Sweep,
};
use earnest_value::{MOST_VALUES_LISTED, Symbol, Value};
use std::collections::BTreeSet;

pub(crate) const TAG: &str = "tag";
pub(crate) const VALUE: &str = "value";
pub(crate) const ANY_OTHER_TAG: &str = "_";
const MOST_POWERSET_ITEMS: u32 = MOST_VALUES_LISTED.ilog2();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Data {
    Apply(Operator, usize),
    Record,
    Field,
    With,
    Tuple,
    Item,
    Tuples,
    Variant,
    Match,
    Set,
    List,
    Map,
    In,
    Contains,
    Subset,
    Sweep(Sweep, Shelf),
    SetMap,
    Fold(Shelf),
    Flatten,
    Powerset,
    IsFinite,
    SetBy,
    MapBy,
    SetToMap,
    Indices,
    UpTo,
    Only,
    FieldNames,
    FoldRight,
}

pub(crate) fn data_builtin(opcode: &str) -> Option<Data> {
    let set = |operator| Data::Apply(Operator::Set(operator), 2);
    let found = match opcode {
        "Rec" => Data::Record,
        "field" => Data::Field,
        "with" => Data::With,
        "Tup" => Data::Tuple,
        "item" => Data::Item,
        "tuples" => Data::Tuples,
        "variant" => Data::Variant,
        "matchVariant" => Data::Match,
        "Set" => Data::Set,
        "List" => Data::List,
        "Map" => Data::Map,
        "contains" => Data::Contains,
        "in" => Data::In,
        "union" => set(SetOperator::Union),
        "intersect" => set(SetOperator::Intersect),
        "exclude" => set(SetOperator::Subtract),
        "subseteq" => Data::Subset,
        "size" => Data::Apply(Operator::Set(SetOperator::Size), 1),
        "filter" => Data::Sweep(Sweep::Filter, Shelf::Set),
        "exists" => Data::Sweep(Sweep::Some, Shelf::Set),
        "forall" => Data::Sweep(Sweep::Every, Shelf::Set),
        "select" => Data::Sweep(Sweep::Filter, Shelf::Sequence),
        "map" => Data::SetMap,
        "fold" => Data::Fold(Shelf::Set),
        "foldl" => Data::Fold(Shelf::Sequence),
        "flatten" => Data::Flatten,
        "powerset" => Data::Powerset,
        "isFinite" => Data::IsFinite,
        "to" => Data::Apply(Operator::Interval, 2),
        "get" => Data::Apply(Operator::Map(MapOperator::MustGet), 2),
        "keys" => Data::Apply(Operator::Map(MapOperator::Keys), 1),
        "put" => Data::Apply(Operator::Map(MapOperator::Set), 3),
        "set" => Data::Apply(Operator::Map(MapOperator::Replace), 3),
        "setBy" => Data::SetBy,
        "mapBy" => Data::MapBy,
        "setToMap" => Data::SetToMap,
        "append" => Data::Apply(Operator::Sequence(SequenceOperator::Push), 2),
        "concat" => Data::Apply(Operator::Sequence(SequenceOperator::Concat), 2),
        "head" => Data::Apply(Operator::Sequence(SequenceOperator::Head), 1),
        "tail" => Data::Apply(Operator::Sequence(SequenceOperator::Tail), 1),
        "length" => Data::Apply(Operator::Sequence(SequenceOperator::Size), 1),
        "nth" => Data::Apply(Operator::Sequence(SequenceOperator::Nth), 2),
        "indices" => Data::Indices,
        "getOnlyElement" => Data::Only,
        "fieldNames" => Data::FieldNames,
        "foldr" => Data::FoldRight,
        "replaceAt" => Data::Apply(Operator::Sequence(SequenceOperator::ReplaceAt), 3),
        "slice" => Data::Apply(Operator::Sequence(SequenceOperator::Slice), 3),
        "range" => Data::UpTo,
        "ipow" => Data::Apply(Operator::Power, 2),
        _ => return None,
    };
    Some(found)
}

const ENDLESS_NAMES: [&str; 2] = ["Nat", "Int"];
const NATURALS: &str = "Nat";
const ONLY_KEY: i64 = 1;
const RECORD: &str = "rec";
const ROW: &str = "row";
const NO_MORE_FIELDS: &str = "empty";

fn member(name: &str, item: Expression) -> Expression {
    if name == NATURALS {
        apply(
            Operator::Order(Order::GreaterOrEqual),
            vec![item, Expression::Const(Value::Int(0))],
        )
    } else {
        apply(Operator::Equal, vec![item.clone(), item])
    }
}

fn closed_fields(scheme: &Scheme) -> Option<Vec<&str>> {
    let row = scheme.shape.fields.as_ref()?;
    let closed = scheme.shape.kind == RECORD
        && row.kind == ROW
        && row
            .other
            .as_ref()
            .is_none_or(|other| other.kind == NO_MORE_FIELDS);
    closed.then(|| row.fields.iter().map(|field| field.name.as_str()).collect())
}

fn boxed(expression: Expression) -> Box<Expression> {
    Box::new(expression)
}

fn apply(operator: Operator, arguments: Vec<Expression>) -> Expression {
    Expression::Apply(operator, arguments)
}

fn empty_set() -> Expression {
    Expression::Const(Value::set(BTreeSet::new()))
}

fn empty_map() -> Expression {
    Expression::Const(Value::map(std::collections::BTreeMap::new()))
}

fn powerset(items: &BTreeSet<Value>) -> BTreeSet<Value> {
    let mut all = vec![BTreeSet::new()];
    for item in items {
        let with_item: Vec<BTreeSet<Value>> = all
            .iter()
            .map(|subset| {
                let mut larger = subset.clone();
                larger.insert(item.clone());
                larger
            })
            .collect();
        all.extend(with_item);
    }
    all.into_iter().map(Value::set).collect()
}

struct Carried {
    total: usize,
    item: usize,
}

impl Carried {
    fn total(&self) -> Expression {
        Expression::Local(self.total)
    }

    fn item(&self) -> Expression {
        Expression::Local(self.item)
    }
}

impl<'a> Reader<'a> {
    pub(crate) fn text(&mut self, text: &str) -> Symbol {
        self.symbols.intern(text)
    }

    fn fresh(&mut self) -> usize {
        let slot = self.slots;
        self.slots = self.slots.saturating_add(1);
        slot
    }

    fn label(&mut self, argument: &Quint, opcode: &str) -> Read<Symbol> {
        match argument {
            Quint::Str { value } => Ok(self.text(value)),
            _ => self.refuse(
                &format!("`{opcode}`"),
                "a field name or a tag that is not written out",
            ),
        }
    }

    fn position(&mut self, number: usize) -> Symbol {
        self.text(&format!("_{number}"))
    }

    fn lambda(
        &self,
        expression: &'a Quint,
        wanted: usize,
        opcode: &str,
    ) -> Read<(Vec<u64>, &'a Quint)> {
        let found = match expression {
            Quint::Lambda {
                parameters,
                expression,
            } => Some((parameters.as_slice(), &**expression)),
            Quint::Name { id, .. } if self.given_lambda(*id).is_some() => self.given_lambda(*id),
            Quint::Name { id, name } => {
                let definition = self.operator(self.entry(*id, name)?, name)?;
                match &definition.expression {
                    Quint::Lambda {
                        parameters,
                        expression,
                    } => Some((parameters.as_slice(), &**expression)),
                    _ => None,
                }
            }
            _ => None,
        };
        match found {
            Some((parameters, body)) if parameters.len() == wanted => Ok((
                parameters.iter().map(|parameter| parameter.id).collect(),
                body,
            )),
            _ => self.refuse(
                &format!("`{opcode}`"),
                &format!("its operator does not take {wanted} arguments"),
            ),
        }
    }

    fn under(
        &mut self,
        lambda: (Vec<u64>, &'a Quint),
        values: Vec<Expression>,
    ) -> Read<Expression> {
        let (ids, body) = lambda;
        self.with_values(ids.into_iter().zip(values).collect(), |reader| {
            reader.pure(body)
        })
    }

    fn carried(&mut self) -> Carried {
        Carried {
            total: self.fresh(),
            item: self.fresh(),
        }
    }

    fn folded(
        carried: &Carried,
        source: Expression,
        start: Expression,
        body: Expression,
    ) -> Expression {
        Self::folded_as(Shelf::Set, carried, source, start, body)
    }

    fn folded_as(
        shelf: Shelf,
        carried: &Carried,
        source: Expression,
        start: Expression,
        body: Expression,
    ) -> Expression {
        Expression::Fold {
            shelf,
            source: boxed(source),
            start: boxed(start),
            total: carried.total,
            item: carried.item,
            body: boxed(body),
        }
    }

    fn given(&self, opcode: &str, arguments: &[Quint], wanted: usize) -> Read<()> {
        if arguments.len() == wanted {
            return Ok(());
        }
        self.refuse(
            &format!("`{opcode}`"),
            &format!("it is given {} arguments", arguments.len()),
        )
    }

    pub(crate) fn data(
        &mut self,
        data: Data,
        opcode: &str,
        arguments: &'a [Quint],
    ) -> Read<Expression> {
        if let Some(read) = self.endless_member(opcode, arguments) {
            return read;
        }
        self.built(data, opcode, arguments)
    }

    fn endless_name(&self, expression: &Quint) -> Option<&'a str> {
        let Quint::Name { id, name } = expression else {
            return None;
        };
        let known =
            endless(name).and_then(|_| self.is_builtin_set(*id, name).then_some(name.as_str()))?;
        ENDLESS_NAMES.iter().copied().find(|each| *each == known)
    }

    fn endless_member(&mut self, opcode: &str, arguments: &'a [Quint]) -> Option<Read<Expression>> {
        let (item, set, every) = match (opcode, arguments) {
            ("in", [item, set]) | ("contains", [set, item]) => (item, set, false),
            ("subseteq", [item, set]) => (item, set, true),
            _ => return None,
        };
        let name = self.endless_name(set)?;
        Some(self.pure(item).map(|read| {
            if every {
                let slot = self.fresh();
                Expression::Sweep {
                    sweep: Sweep::Every,
                    shelf: Shelf::Set,
                    slot,
                    source: boxed(read),
                    body: boxed(member(name, Expression::Local(slot))),
                }
            } else {
                member(name, read)
            }
        }))
    }

    fn built(&mut self, data: Data, opcode: &str, arguments: &'a [Quint]) -> Read<Expression> {
        match data {
            Data::Apply(operator, wanted) => {
                self.given(opcode, arguments, wanted)?;
                Ok(apply(operator, self.each(arguments)?))
            }
            Data::Record => self.record(arguments, opcode),
            Data::Field => {
                self.given(opcode, arguments, 2)?;
                let record = self.pure(&arguments[0])?;
                let name = self.label(&arguments[1], opcode)?;
                Ok(Expression::Get(boxed(record), name))
            }
            Data::With => {
                self.given(opcode, arguments, 3)?;
                let record = self.pure(&arguments[0])?;
                let name = self.label(&arguments[1], opcode)?;
                let value = self.pure(&arguments[2])?;
                Ok(Expression::With(boxed(record), vec![(name, value)]))
            }
            Data::Tuple => {
                let items = self.each(arguments)?;
                Ok(self.tuple(items))
            }
            Data::Item => {
                self.given(opcode, arguments, 2)?;
                let tuple = self.pure(&arguments[0])?;
                let Quint::Int { value } = &arguments[1] else {
                    return self.refuse("`item`", "a tuple position that is not written out");
                };
                let Some(position) = value.as_u64().and_then(|at| usize::try_from(at).ok()) else {
                    return self.refuse("`item`", "a tuple position below 1");
                };
                let name = self.position(position);
                Ok(Expression::Get(boxed(tuple), name))
            }
            Data::Tuples => {
                let sets = self.each(arguments)?;
                Ok(self.tuples(sets))
            }
            Data::Variant => {
                self.given(opcode, arguments, 2)?;
                let tag = self.label(&arguments[0], opcode)?;
                let value = self.pure(&arguments[1])?;
                let (tag_name, value_name) = (self.text(TAG), self.text(VALUE));
                Ok(Expression::Record(vec![
                    (tag_name, Expression::Const(Value::Str(tag))),
                    (value_name, value),
                ]))
            }
            Data::Match => self.matched(arguments),
            Data::Set => Ok(Expression::SetOf(self.each(arguments)?)),
            Data::List => Ok(Expression::SequenceOf(self.each(arguments)?)),
            Data::Map => self.map_of(arguments),
            Data::In => {
                self.given(opcode, arguments, 2)?;
                self.member(&arguments[0], &arguments[1])
            }
            Data::Contains => {
                self.given(opcode, arguments, 2)?;
                self.member(&arguments[1], &arguments[0])
            }
            Data::Subset => {
                self.given(opcode, arguments, 2)?;
                self.subset(&arguments[0], &arguments[1])
            }
            Data::UpTo => {
                self.given(opcode, arguments, 2)?;
                self.up_to(&arguments[0], &arguments[1])
            }
            computed => self.computed(computed, opcode, arguments),
        }
    }

    fn computed(&mut self, data: Data, opcode: &str, arguments: &'a [Quint]) -> Read<Expression> {
        match data {
            Data::Sweep(sweep, kept_as) => {
                self.given(opcode, arguments, 2)?;
                let source = self.pure(&arguments[0])?;
                let lambda = self.lambda(&arguments[1], 1, opcode)?;
                let slot = self.fresh();
                let body = self.under(lambda, vec![Expression::Local(slot)])?;
                Ok(Expression::Sweep {
                    sweep,
                    shelf: kept_as,
                    slot,
                    source: boxed(source),
                    body: boxed(body),
                })
            }
            Data::SetMap | Data::MapBy => {
                self.given(opcode, arguments, 2)?;
                let source = self.pure(&arguments[0])?;
                let lambda = self.lambda(&arguments[1], 1, opcode)?;
                let carried = self.carried();
                let image = self.under(lambda, vec![carried.item()])?;
                let (start, body) = if data == Data::SetMap {
                    let added = apply(
                        Operator::Set(SetOperator::Add),
                        vec![carried.total(), image],
                    );
                    (empty_set(), added)
                } else {
                    let put = vec![carried.total(), carried.item(), image];
                    (empty_map(), apply(Operator::Map(MapOperator::Set), put))
                };
                Ok(Self::folded(&carried, source, start, body))
            }
            Data::Fold(kept_as) => {
                self.given(opcode, arguments, 3)?;
                let source = self.pure(&arguments[0])?;
                let start = self.pure(&arguments[1])?;
                let lambda = self.lambda(&arguments[2], 2, opcode)?;
                let carried = self.carried();
                let body = self.under(lambda, vec![carried.total(), carried.item()])?;
                let (walked_as, items) = match kept_as {
                    Shelf::Set => (Shelf::Sequence, self.in_tlc_order(source)),
                    _ => (kept_as, source),
                };
                Ok(Self::folded_as(walked_as, &carried, items, start, body))
            }
            Data::Flatten => {
                self.given(opcode, arguments, 1)?;
                let source = self.pure(&arguments[0])?;
                let carried = self.carried();
                let body = apply(
                    Operator::Set(SetOperator::Union),
                    vec![carried.total(), carried.item()],
                );
                Ok(Self::folded(&carried, source, empty_set(), body))
            }
            Data::SetToMap => {
                self.given(opcode, arguments, 1)?;
                let source = self.pure(&arguments[0])?;
                let carried = self.carried();
                let (key, value) = (self.position(1), self.position(2));
                let body = apply(
                    Operator::Map(MapOperator::Once),
                    vec![
                        carried.total(),
                        Expression::Get(boxed(carried.item()), key),
                        Expression::Get(boxed(carried.item()), value),
                    ],
                );
                Ok(Self::folded(&carried, source, empty_map(), body))
            }
            Data::Powerset => self.powerset(opcode, arguments),
            Data::Only => self.only(opcode, arguments),
            Data::FieldNames => self.field_names(opcode, arguments),
            Data::FoldRight => self.fold_right(opcode, arguments),
            Data::IsFinite => {
                self.given(opcode, arguments, 1)?;
                let source = self.pure(&arguments[0])?;
                Ok(apply(Operator::Equal, vec![source.clone(), source]))
            }
            Data::SetBy => self.set_by(opcode, arguments),
            Data::Indices => {
                self.given(opcode, arguments, 1)?;
                let list = self.pure(&arguments[0])?;
                let size = apply(Operator::Sequence(SequenceOperator::Size), vec![list]);
                let highest = apply(
                    Operator::Math(Math::Subtract),
                    vec![size, Expression::Const(Value::Int(1))],
                );
                Ok(apply(
                    Operator::Interval,
                    vec![Expression::Const(Value::Int(0)), highest],
                ))
            }
            _ => self.built(data, opcode, arguments),
        }
    }

    fn bound_ends(&mut self, range: &'a Quint) -> Read<Option<([usize; 2], Vec<Expression>)>> {
        let Quint::App {
            opcode, arguments, ..
        } = range
        else {
            return Ok(None);
        };
        if opcode != "to" || arguments.len() != 2 {
            return Ok(None);
        }
        let ends = self.each(arguments)?;
        Ok(Some(([self.fresh(), self.fresh()], ends)))
    }

    fn within(ends: [usize; 2], item: Expression) -> Expression {
        let [low, high] = ends;
        let order = |order, left, right| apply(Operator::Order(order), vec![left, right]);
        Expression::And(
            boxed(order(
                Order::LessOrEqual,
                Expression::Local(low),
                item.clone(),
            )),
            boxed(order(Order::LessOrEqual, item, Expression::Local(high))),
        )
    }

    fn bound(ends: [usize; 2], values: Vec<Expression>, body: Expression) -> Expression {
        ends.into_iter()
            .zip(values)
            .rev()
            .fold(body, |body, (slot, value)| Expression::Bind {
                slot,
                value: boxed(value),
                body: boxed(body),
            })
    }

    fn member(&mut self, item: &'a Quint, set: &'a Quint) -> Read<Expression> {
        let item = self.pure(item)?;
        let Some((ends, values)) = self.bound_ends(set)? else {
            let set = self.pure(set)?;
            return Ok(apply(Operator::Set(SetOperator::Has), vec![set, item]));
        };
        let slot = self.fresh();
        let test = Self::within(ends, Expression::Local(slot));
        Ok(Expression::Bind {
            slot,
            value: boxed(item),
            body: boxed(Self::bound(ends, values, test)),
        })
    }

    fn subset(&mut self, items: &'a Quint, set: &'a Quint) -> Read<Expression> {
        let items = self.pure(items)?;
        let Some((ends, values)) = self.bound_ends(set)? else {
            let set = self.pure(set)?;
            return Ok(apply(
                Operator::Set(SetOperator::IsSubset),
                vec![items, set],
            ));
        };
        let slot = self.fresh();
        let every = Expression::Sweep {
            sweep: Sweep::Every,
            shelf: Shelf::Set,
            slot,
            source: boxed(items),
            body: boxed(Self::within(ends, Expression::Local(slot))),
        };
        Ok(Self::bound(ends, values, every))
    }

    fn up_to(&mut self, start: &'a Quint, end: &'a Quint) -> Read<Expression> {
        let values = vec![self.pure(start)?, self.pure(end)?];
        let ends = [self.fresh(), self.fresh()];
        let [low, high] = ends.map(Expression::Local);
        let counts_up = apply(
            Operator::Order(Order::Less),
            vec![low.clone(), high.clone()],
        );
        let chosen = Expression::Choose(
            boxed(counts_up),
            boxed(apply(Operator::Ascending, vec![low, high])),
            boxed(Expression::SequenceOf(Vec::new())),
        );
        Ok(Self::bound(ends, values, chosen))
    }

    fn powerset(&mut self, opcode: &str, arguments: &'a [Quint]) -> Read<Expression> {
        self.given(opcode, arguments, 1)?;
        let source = self.pure(&arguments[0])?;
        match self.constant(&source)? {
            Some(Value::Set(items))
                if u32::try_from(items.len()).is_ok_and(|count| count <= MOST_POWERSET_ITEMS) =>
            {
                Ok(Expression::Const(Value::set(powerset(&items))))
            }
            Some(Value::Set(_)) => self.refuse(
                "`powerset`",
                &format!(
                    "the powerset of a set of more than {MOST_POWERSET_ITEMS} items, which has \
                     more subsets than the checker lists: take the powerset of a smaller set"
                ),
            ),
            _ => self.refuse(
                "`powerset`",
                "`powerset` is read only of a set that does not change, worked out when \
                         the file is read",
            ),
        }
    }

    fn fold_right(&mut self, opcode: &str, arguments: &'a [Quint]) -> Read<Expression> {
        self.given(opcode, arguments, 3)?;
        let source = self.pure(&arguments[0])?;
        let start = self.pure(&arguments[1])?;
        let lambda = self.lambda(&arguments[2], 2, opcode)?;
        let flipped = self.carried();
        let reversed = apply(
            Operator::Sequence(SequenceOperator::Concat),
            vec![
                Expression::SequenceOf(vec![flipped.item()]),
                flipped.total(),
            ],
        );
        let backwards = Self::folded_as(
            Shelf::Sequence,
            &flipped,
            source,
            Expression::SequenceOf(Vec::new()),
            reversed,
        );
        let carried = self.carried();
        let body = self.under(lambda, vec![carried.item(), carried.total()])?;
        Ok(Self::folded_as(
            Shelf::Sequence,
            &carried,
            backwards,
            start,
            body,
        ))
    }

    fn only(&mut self, opcode: &str, arguments: &'a [Quint]) -> Read<Expression> {
        self.given(opcode, arguments, 1)?;
        let source = self.pure(&arguments[0])?;
        let slot = self.fresh();
        let carried = self.carried();
        let key = Expression::Const(Value::Int(ONLY_KEY));
        let keyed = apply(
            Operator::Map(MapOperator::Set),
            vec![carried.total(), key, carried.item()],
        );
        let by_size = Self::folded(&carried, Expression::Local(slot), empty_map(), keyed);
        let size = apply(
            Operator::Set(SetOperator::Size),
            vec![Expression::Local(slot)],
        );
        Ok(Expression::Bind {
            slot,
            value: boxed(source),
            body: boxed(apply(
                Operator::Map(MapOperator::MustGet),
                vec![by_size, size],
            )),
        })
    }

    fn field_names(&mut self, opcode: &str, arguments: &'a [Quint]) -> Read<Expression> {
        self.given(opcode, arguments, 1)?;
        let typed = match &arguments[0] {
            Quint::Name { id, .. } | Quint::App { id, .. } => self.type_of(*id),
            _ => None,
        };
        let names = match typed.and_then(closed_fields) {
            Some(names) => names.into_iter().map(|name| self.text(name)).collect(),
            None => self.read_field_names(&arguments[0])?,
        };
        Ok(Expression::Const(Value::set(
            names.into_iter().map(Value::Str).collect(),
        )))
    }

    fn read_field_names(&mut self, record: &'a Quint) -> Read<Vec<Symbol>> {
        let read = self.pure(record)?;
        let read = self.settled(&read);
        let typed = match &read {
            Expression::Record(fields) => {
                return Ok(fields.iter().map(|(name, _)| *name).collect());
            }
            Expression::Field(position) => self
                .variable_id(*position)
                .and_then(|id| self.type_of(id))
                .and_then(closed_fields),
            _ => None,
        };
        if let Some(names) = typed {
            return Ok(names.into_iter().map(|name| self.text(name)).collect());
        }
        match self.constant(&read)? {
            Some(Value::Record(fields)) => Ok(fields.iter().map(|(name, _)| *name).collect()),
            _ => self.refuse(
                "`fieldNames`",
                "the field names of a record whose type the compiled file leaves open, such as \
                 the parameter of a definition that takes any record: give the parameter a \
                 record type, such as `r: { a: int, b: str }`",
            ),
        }
    }

    fn set_by(&mut self, opcode: &str, arguments: &'a [Quint]) -> Read<Expression> {
        self.given(opcode, arguments, 3)?;
        let map = self.pure(&arguments[0])?;
        let key = self.pure(&arguments[1])?;
        let lambda = self.lambda(&arguments[2], 1, opcode)?;
        let slot = self.fresh();
        let changed = self.under(lambda, vec![Expression::Local(slot)])?;
        let old = apply(
            Operator::Map(MapOperator::MustGet),
            vec![map.clone(), key.clone()],
        );
        Ok(Expression::Bind {
            slot,
            value: boxed(old),
            body: boxed(apply(
                Operator::Map(MapOperator::Set),
                vec![map, key, changed],
            )),
        })
    }

    fn each(&mut self, arguments: &'a [Quint]) -> Read<Vec<Expression>> {
        arguments.iter().map(|each| self.pure(each)).collect()
    }

    fn record(&mut self, arguments: &'a [Quint], opcode: &str) -> Read<Expression> {
        let mut fields = Vec::with_capacity(arguments.len() / 2);
        for pair in arguments.chunks(2) {
            let [name, value] = pair else {
                return self.refuse("`Rec`", "a field without a value");
            };
            let name = self.label(name, opcode)?;
            fields.push((name, self.pure(value)?));
        }
        Ok(Expression::Record(fields))
    }

    fn tuple(&mut self, items: Vec<Expression>) -> Expression {
        let fields = items
            .into_iter()
            .enumerate()
            .map(|(index, item)| (self.position(index.saturating_add(1)), item))
            .collect();
        Expression::Record(fields)
    }

    fn tuples(&mut self, sets: Vec<Expression>) -> Expression {
        let mut picked = Vec::with_capacity(sets.len());
        let mut folds = Vec::with_capacity(sets.len());
        for set in sets {
            let carried = self.carried();
            picked.push(carried.item());
            folds.push((carried, set));
        }
        let mut inner = None;
        let one = self.tuple(picked);
        for (carried, set) in folds.into_iter().rev() {
            let body = match inner.take() {
                None => apply(
                    Operator::Set(SetOperator::Add),
                    vec![carried.total(), one.clone()],
                ),
                Some(deeper) => apply(
                    Operator::Set(SetOperator::Union),
                    vec![carried.total(), deeper],
                ),
            };
            inner = Some(Self::folded(&carried, set, empty_set(), body));
        }
        inner.unwrap_or_else(|| {
            Expression::Const(Value::set(BTreeSet::from([Value::record(vec![])])))
        })
    }

    fn map_of(&mut self, arguments: &'a [Quint]) -> Read<Expression> {
        let (key, value) = (self.position(1), self.position(2));
        let mut entries = Vec::with_capacity(arguments.len());
        for pair in self.each(arguments)? {
            let entry = match pair {
                Expression::Record(fields) if fields.len() == 2 => {
                    let mut parts = fields.into_iter().map(|(_, part)| part);
                    match (parts.next(), parts.next()) {
                        (Some(first), Some(second)) => (first, second),
                        _ => return self.refuse("`Map`", "a pair without two parts"),
                    }
                }
                other => (
                    Expression::Get(boxed(other.clone()), key),
                    Expression::Get(boxed(other), value),
                ),
            };
            entries.push(entry);
        }
        Ok(Expression::MapOf(entries))
    }

    fn matched(&mut self, arguments: &'a [Quint]) -> Read<Expression> {
        let Some((subject, cases)) = arguments.split_first() else {
            return self.refuse("`match`", "a `match` without a value");
        };
        let subject = self.pure(subject)?;
        let slot = self.fresh();
        let (tag_name, value_name) = (self.text(TAG), self.text(VALUE));
        let tag = Expression::Get(boxed(Expression::Local(slot)), tag_name);
        let value = Expression::Get(boxed(Expression::Local(slot)), value_name);
        let no_case = apply(
            Operator::Map(MapOperator::MustGet),
            vec![empty_map(), tag.clone()],
        );
        let mut read = Vec::with_capacity(cases.len() / 2);
        for case in cases.chunks(2) {
            let [Quint::Str { value: name }, lambda] = case else {
                return self.refuse("`match`", "a case that is not a tag and an operator");
            };
            let lambda = self.lambda(lambda, 1, "match")?;
            let body = self.under(lambda, vec![value.clone()])?;
            let tested = (name != ANY_OTHER_TAG).then(|| self.text(name));
            read.push((tested, body));
        }
        let mut chosen = no_case;
        for (tested, body) in read.into_iter().rev() {
            chosen = match tested {
                None => body,
                Some(name) => Expression::Choose(
                    boxed(apply(
                        Operator::Equal,
                        vec![tag.clone(), Expression::Const(Value::Str(name))],
                    )),
                    boxed(body),
                    boxed(chosen),
                ),
            };
        }
        Ok(Expression::Bind {
            slot,
            value: boxed(subject),
            body: boxed(chosen),
        })
    }
}
