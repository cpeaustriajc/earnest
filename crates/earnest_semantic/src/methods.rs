use super::terms::apply;
use super::types::{Binding, Scope, Type, Typed};
use super::{Lowerer, Lowering};
use earnest_ast::{Term, TermKind};
use earnest_diagnostics::Place;
use earnest_ir::{
    Expression, MapOperator, Math, Operator, Order, SequenceOperator, SetOperator, Shelf, Sweep,
};
use earnest_value::{IntType, Value};

#[derive(Clone, Copy)]
enum Takes {
    Nothing,
    Item,
    Key,
    KeyAndValue,
    Same,
    Number,
}

#[derive(Clone, Copy)]
enum Gives {
    Bool,
    Int,
    Same,
    OptionalItem,
    OptionalValue,
    KeySet,
}

struct Shelves {
    same: Type,
    item: Type,
    key: Type,
    value: Type,
}

type Signature = (Operator, Takes, Gives);

fn set_signature(name: &str) -> Option<Signature> {
    Some(match name {
        "has" => (Operator::Set(SetOperator::Has), Takes::Item, Gives::Bool),
        "add" => (Operator::Set(SetOperator::Add), Takes::Item, Gives::Same),
        "delete" => (Operator::Set(SetOperator::Delete), Takes::Item, Gives::Same),
        "union" => (Operator::Set(SetOperator::Union), Takes::Same, Gives::Same),
        "intersect" => (
            Operator::Set(SetOperator::Intersect),
            Takes::Same,
            Gives::Same,
        ),
        "subtract" => (
            Operator::Set(SetOperator::Subtract),
            Takes::Same,
            Gives::Same,
        ),
        "is_subset" => (
            Operator::Set(SetOperator::IsSubset),
            Takes::Same,
            Gives::Bool,
        ),
        "size" => (Operator::Set(SetOperator::Size), Takes::Nothing, Gives::Int),
        _ => return None,
    })
}

fn map_signature(name: &str) -> Option<Signature> {
    Some(match name {
        "has" => (Operator::Map(MapOperator::Has), Takes::Key, Gives::Bool),
        "get" => (
            Operator::Map(MapOperator::Get),
            Takes::Key,
            Gives::OptionalValue,
        ),
        "set" => (
            Operator::Map(MapOperator::Set),
            Takes::KeyAndValue,
            Gives::Same,
        ),
        "delete" => (Operator::Map(MapOperator::Delete), Takes::Key, Gives::Same),
        "size" => (Operator::Map(MapOperator::Size), Takes::Nothing, Gives::Int),
        "keys" => (
            Operator::Map(MapOperator::Keys),
            Takes::Nothing,
            Gives::KeySet,
        ),
        _ => return None,
    })
}

fn sequence_signature(name: &str) -> Option<Signature> {
    Some(match name {
        "size" => (
            Operator::Sequence(SequenceOperator::Size),
            Takes::Nothing,
            Gives::Int,
        ),
        "get" => (
            Operator::Sequence(SequenceOperator::Get),
            Takes::Number,
            Gives::OptionalItem,
        ),
        "first" => (
            Operator::Sequence(SequenceOperator::First),
            Takes::Nothing,
            Gives::OptionalItem,
        ),
        "last" => (
            Operator::Sequence(SequenceOperator::Last),
            Takes::Nothing,
            Gives::OptionalItem,
        ),
        "push" => (
            Operator::Sequence(SequenceOperator::Push),
            Takes::Item,
            Gives::Same,
        ),
        "shift" => (
            Operator::Sequence(SequenceOperator::Shift),
            Takes::Nothing,
            Gives::Same,
        ),
        "pop" => (
            Operator::Sequence(SequenceOperator::Pop),
            Takes::Nothing,
            Gives::Same,
        ),
        "includes" => (
            Operator::Sequence(SequenceOperator::Includes),
            Takes::Item,
            Gives::Bool,
        ),
        _ => return None,
    })
}

fn queue_signature(name: &str) -> Option<Signature> {
    Some(match name {
        "size" => (
            Operator::Sequence(SequenceOperator::Size),
            Takes::Nothing,
            Gives::Int,
        ),
        "head" => (
            Operator::Sequence(SequenceOperator::First),
            Takes::Nothing,
            Gives::OptionalItem,
        ),
        "send" => (
            Operator::Sequence(SequenceOperator::Push),
            Takes::Item,
            Gives::Same,
        ),
        "receive" => (
            Operator::Sequence(SequenceOperator::Shift),
            Takes::Nothing,
            Gives::Same,
        ),
        "includes" => (
            Operator::Sequence(SequenceOperator::Includes),
            Takes::Item,
            Gives::Bool,
        ),
        _ => return None,
    })
}

fn is(expression: Expression, wanted: Expression) -> Expression {
    apply(Operator::Equal, vec![expression, wanted])
}

fn int(number: i64) -> Expression {
    Expression::Const(Value::Int(number))
}

impl Lowerer<'_> {
    pub(super) fn method(
        &mut self,
        on: Typed,
        name: &str,
        arguments: &[Term],
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let call = Call {
            name,
            arguments,
            place,
        };
        match on.value_type.clone() {
            Type::Optional(inner) => self.on_optional(on.expression, *inner, &call, scope),
            Type::Set(item) => {
                let shelves = Shelves {
                    same: on.value_type,
                    item: *item,
                    key: Type::Unknown,
                    value: Type::Unknown,
                };
                self.on_shelf(
                    on.expression,
                    &shelves,
                    Shelf::Set,
                    set_signature(name),
                    &call,
                    scope,
                )
            }
            Type::Map(key, value) => {
                let shelves = Shelves {
                    same: on.value_type,
                    item: Type::Unknown,
                    key: *key,
                    value: *value,
                };
                self.on_map(on.expression, &shelves, &call, scope)
            }
            Type::Sequence(item) => {
                let shelves = Shelves {
                    same: on.value_type,
                    item: *item,
                    key: Type::Unknown,
                    value: Type::Unknown,
                };
                self.on_shelf(
                    on.expression,
                    &shelves,
                    Shelf::Sequence,
                    sequence_signature(name),
                    &call,
                    scope,
                )
            }
            Type::Queue(item, capacity) => {
                let shelves = Shelves {
                    same: on.value_type,
                    item: *item,
                    key: Type::Unknown,
                    value: Type::Unknown,
                };
                self.on_queue(on.expression, &shelves, capacity, &call, scope)
            }
            Type::Lock(Some(owner)) => self.on_owned_lock(on.expression, &owner, &call, scope),
            Type::Lock(None) => self.on_plain_lock(on.expression, &call),
            Type::Timer => self.on_timer(on.expression, &call),
            Type::Request => self.on_request(on.expression, &call),
            Type::Retry(most) => self.on_retry(on.expression, most, &call),
            Type::Unknown
            | Type::Null
            | Type::Bool
            | Type::Int(_)
            | Type::Text
            | Type::Variant(_)
            | Type::Record { .. } => Err(self.unknown(&on.value_type, &call)),
        }
    }

    fn unknown(&mut self, value_type: &Type, call: &Call<'_>) -> super::Stop {
        self.stop(
            call.place,
            &format!("`{}` on {}", call.name, value_type.kind()),
            "it is not one of the primitives of this kind of value, so the checker can't know \
             what it does: \"The primitives\" in the README lists what each kind of value can do",
        )
    }

    fn arity(&mut self, call: &Call<'_>, wanted: usize) -> Lowering<()> {
        if call.arguments.len() == wanted {
            return Ok(());
        }
        let given = match call.arguments.len() {
            1 => "1 argument".to_owned(),
            count => format!("{count} arguments"),
        };
        Err(self.stop(
            call.place,
            &format!("`{}` with {given}", call.name),
            &format!("this primitive takes {wanted}"),
        ))
    }

    fn argument(
        &mut self,
        call: &Call<'_>,
        index: usize,
        want: &Type,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let Some(term) = call.arguments.get(index) else {
            return Err(self.stop(
                call.place,
                &format!("`{}` with too few arguments", call.name),
                "an argument is missing",
            ));
        };
        let lowered = self.term(term, scope)?;
        let value_type = want.merged(&lowered.value_type);
        let expression = self.coerce(lowered, want, term.place)?;
        Ok(Typed::new(expression, value_type))
    }

    fn signed(
        &mut self,
        on: Expression,
        shelves: &Shelves,
        signature: Signature,
        call: &Call<'_>,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let (operator, takes, gives) = signature;
        let mut arguments = vec![on];
        let mut same = shelves.same.clone();
        let size = Type::Int(self.size_type());
        match takes {
            Takes::Nothing => self.arity(call, 0)?,
            Takes::Item | Takes::Key | Takes::Same | Takes::Number => {
                self.arity(call, 1)?;
                let want = match takes {
                    Takes::Item => &shelves.item,
                    Takes::Key => &shelves.key,
                    Takes::Number => &size,
                    Takes::Same | Takes::Nothing | Takes::KeyAndValue => &shelves.same,
                };
                let passed = self.argument(call, 0, want, scope)?;
                if matches!(takes, Takes::Item) {
                    same = with_item(&same, passed.value_type);
                } else if matches!(takes, Takes::Same) {
                    same = passed.value_type;
                }
                arguments.push(passed.expression);
            }
            Takes::KeyAndValue => {
                self.arity(call, 2)?;
                let key = self.argument(call, 0, &shelves.key, scope)?;
                let value = self.argument(call, 1, &shelves.value, scope)?;
                same = Type::Map(Box::new(key.value_type), Box::new(value.value_type));
                arguments.push(key.expression);
                arguments.push(value.expression);
            }
        }
        let value_type = match gives {
            Gives::Bool => Type::Bool,
            Gives::Int => size,
            Gives::Same => same,
            Gives::OptionalItem => self.found(&shelves.item, call)?,
            Gives::OptionalValue => self.found(&shelves.value, call)?,
            Gives::KeySet => Type::Set(Box::new(shelves.key.clone())),
        };
        Ok(Typed::new(apply(operator, arguments), value_type))
    }

    pub(super) fn size_type(&self) -> Option<IntType> {
        self.is_rust().then_some(IntType::Usize)
    }

    fn found(&mut self, held: &Type, call: &Call<'_>) -> Lowering<Type> {
        if self.is_rust() && held.can_be_null() {
            return Err(self.stop(
                call.place,
                &format!("`{}` on a collection of optional values", call.name),
                "in Rust it gives an optional value inside an optional value, such as \
                 `Some(None)`, which the checker can't tell from `None`",
            ));
        }
        Ok(held.clone().once_optional())
    }

    fn on_shelf(
        &mut self,
        on: Expression,
        shelves: &Shelves,
        kind: Shelf,
        signature: Option<Signature>,
        call: &Call<'_>,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        if let Some(found) = signature {
            return self.signed(on, shelves, found, call, scope);
        }
        let size = if kind == Shelf::Set {
            Operator::Set(SetOperator::Size)
        } else {
            Operator::Sequence(SequenceOperator::Size)
        };
        let sweep = match call.name {
            "is_empty" => {
                self.arity(call, 0)?;
                let empty = is(apply(size, vec![on]), int(0));
                return Ok(Typed::new(empty, Type::Bool));
            }
            "every" => Sweep::Every,
            "some" => Sweep::Some,
            "filter" => Sweep::Filter,
            _ => return Err(self.unknown(&shelves.same, call)),
        };
        self.arity(call, 1)?;
        let (slot, body) = self.test(call, &shelves.item, scope)?;
        let value_type = if sweep == Sweep::Filter {
            shelves.same.clone()
        } else {
            Type::Bool
        };
        Ok(Typed::new(
            Expression::Sweep {
                sweep,
                shelf: kind,
                slot,
                source: Box::new(on),
                body: Box::new(body),
            },
            value_type,
        ))
    }

    fn test(
        &mut self,
        call: &Call<'_>,
        item: &Type,
        scope: &mut Scope,
    ) -> Lowering<(usize, Expression)> {
        let lambda = call.arguments.first().and_then(|term| match &term.kind {
            TermKind::Lambda { parameters, body } => match parameters.as_slice() {
                [parameter] => Some((parameter, body)),
                _ => None,
            },
            _ => None,
        });
        let Some((parameter, body)) = lambda else {
            return Err(self.stop(
                call.place,
                &format!("`{}` without a one-parameter function", call.name),
                "pass a function of one item that gives true or false",
            ));
        };
        let slot = scope.slot();
        scope
            .names
            .push((parameter.clone(), Binding::Local(slot, item.clone())));
        let lowered = self.truth(body, scope);
        scope.names.pop();
        Ok((slot, lowered?))
    }

    fn on_map(
        &mut self,
        on: Expression,
        shelves: &Shelves,
        call: &Call<'_>,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        if let Some(found) = map_signature(call.name) {
            return self.signed(on, shelves, found, call, scope);
        }
        if call.name == "is_empty" {
            self.arity(call, 0)?;
            let empty = is(apply(Operator::Map(MapOperator::Size), vec![on]), int(0));
            return Ok(Typed::new(empty, Type::Bool));
        }
        Err(self.unknown(&shelves.same, call))
    }

    fn on_queue(
        &mut self,
        on: Expression,
        shelves: &Shelves,
        capacity: usize,
        call: &Call<'_>,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        if let Some(found) = queue_signature(call.name) {
            return self.signed(on, shelves, found, call, scope);
        }
        let full = i64::try_from(capacity).unwrap_or(i64::MAX);
        match call.name {
            "is_full" => {
                self.arity(call, 0)?;
                let size = apply(Operator::Sequence(SequenceOperator::Size), vec![on]);
                let at_capacity = apply(
                    Operator::Order(Order::GreaterOrEqual),
                    vec![size, int(full)],
                );
                Ok(Typed::new(at_capacity, Type::Bool))
            }
            "clear" => {
                self.arity(call, 0)?;
                Ok(Typed::new(
                    Expression::SequenceOf(Vec::new()),
                    shelves.same.clone(),
                ))
            }
            _ => self.on_shelf(on, shelves, Shelf::Sequence, None, call, scope),
        }
    }

    fn on_optional(
        &mut self,
        on: Expression,
        inner: Type,
        call: &Call<'_>,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let null = Expression::Const(Value::Null);
        match call.name {
            "is_none" => {
                self.arity(call, 0)?;
                Ok(Typed::new(is(on, null), Type::Bool))
            }
            "is_some" => {
                self.arity(call, 0)?;
                Ok(Typed::new(
                    apply(Operator::Differ, vec![on, null]),
                    Type::Bool,
                ))
            }
            "is_some_and" => {
                self.arity(call, 1)?;
                let (slot, body) = self.test(call, &inner, scope)?;
                let present = apply(Operator::Differ, vec![on.clone(), null]);
                let bound = Expression::Bind {
                    slot,
                    value: Box::new(apply(Operator::Unwrap, vec![on])),
                    body: Box::new(body),
                };
                Ok(Typed::new(
                    Expression::And(Box::new(present), Box::new(bound)),
                    Type::Bool,
                ))
            }
            _ => {
                let unwrapped = Typed::new(apply(Operator::Unwrap, vec![on]), inner);
                self.method(unwrapped, call.name, call.arguments, call.place, scope)
            }
        }
    }

    fn on_owned_lock(
        &mut self,
        on: Expression,
        owner: &Type,
        call: &Call<'_>,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let null = Expression::Const(Value::Null);
        let lock = Type::Lock(Some(Box::new(owner.clone())));
        let takes_owner = matches!(call.name, "is_held_by" | "acquire");
        if !takes_owner && !matches!(call.name, "is_free" | "is_held" | "holder" | "release") {
            return Err(self.unknown(&lock, call));
        }
        self.arity(call, usize::from(takes_owner))?;
        if takes_owner {
            let given = self.argument(call, 0, owner, scope)?;
            let held = apply(Operator::SomeOf, vec![given.expression]);
            return Ok(if call.name == "acquire" {
                Typed::new(held, lock)
            } else {
                Typed::new(is(on, held), Type::Bool)
            });
        }
        match call.name {
            "is_free" => Ok(Typed::new(is(on, null), Type::Bool)),
            "is_held" => Ok(Typed::new(
                apply(Operator::Differ, vec![on, null]),
                Type::Bool,
            )),
            "holder" => Ok(Typed::new(on, Type::optional(owner.clone()))),
            "release" => Ok(Typed::new(null, lock)),
            _ => Err(self.unknown(&lock, call)),
        }
    }

    fn on_plain_lock(&mut self, on: Expression, call: &Call<'_>) -> Lowering<Typed> {
        let lock = Type::Lock(None);
        let lowered = match call.name {
            "is_free" => Typed::new(apply(Operator::Not, vec![on]), Type::Bool),
            "is_held" => Typed::new(on, Type::Bool),
            "acquire" => Typed::new(Expression::Const(Value::Bool(true)), lock),
            "release" => Typed::new(Expression::Const(Value::Bool(false)), lock),
            _ => return Err(self.unknown(&lock, call)),
        };
        self.arity(call, 0)?;
        Ok(lowered)
    }

    fn stage(&mut self, name: &str) -> Expression {
        self.text(name).expression
    }

    fn on_timer(&mut self, on: Expression, call: &Call<'_>) -> Lowering<Typed> {
        let (stage, moves) = match call.name {
            "is_idle" => ("idle", false),
            "is_running" => ("running", false),
            "has_fired" => ("fired", false),
            "start" => ("running", true),
            "fire" => ("fired", true),
            "cancel" | "reset" => ("idle", true),
            _ => return Err(self.unknown(&Type::Timer, call)),
        };
        self.arity(call, 0)?;
        let wanted = self.stage(stage);
        Ok(if moves {
            Typed::new(wanted, Type::Timer)
        } else {
            Typed::new(is(on, wanted), Type::Bool)
        })
    }

    fn on_request(&mut self, on: Expression, call: &Call<'_>) -> Lowering<Typed> {
        let (stage, moves) = match call.name {
            "is_idle" => ("idle", false),
            "is_pending" => ("pending", false),
            "has_succeeded" => ("succeeded", false),
            "has_failed" => ("failed", false),
            "send" => ("pending", true),
            "succeed" => ("succeeded", true),
            "fail" => ("failed", true),
            "reset" => ("idle", true),
            "is_settled" => {
                self.arity(call, 0)?;
                let succeeded = is(on.clone(), self.stage("succeeded"));
                let failed = is(on, self.stage("failed"));
                return Ok(Typed::new(
                    Expression::Or(Box::new(succeeded), Box::new(failed)),
                    Type::Bool,
                ));
            }
            _ => return Err(self.unknown(&Type::Request, call)),
        };
        self.arity(call, 0)?;
        let wanted = self.stage(stage);
        Ok(if moves {
            Typed::new(wanted, Type::Request)
        } else {
            Typed::new(is(on, wanted), Type::Bool)
        })
    }

    fn on_retry(&mut self, on: Expression, most: i64, call: &Call<'_>) -> Lowering<Typed> {
        let retry = Type::Retry(most);
        let lowered = match call.name {
            "attempts" => Typed::new(on, Type::Int(self.size_type())),
            "can_retry" => Typed::new(
                apply(Operator::Order(Order::Less), vec![on, int(most)]),
                Type::Bool,
            ),
            "is_exhausted" => Typed::new(
                apply(Operator::Order(Order::GreaterOrEqual), vec![on, int(most)]),
                Type::Bool,
            ),
            "again" => Typed::new(apply(Operator::Math(Math::Add), vec![on, int(1)]), retry),
            "reset" => Typed::new(int(0), retry),
            _ => return Err(self.unknown(&retry, call)),
        };
        self.arity(call, 0)?;
        Ok(lowered)
    }
}

struct Call<'a> {
    name: &'a str,
    arguments: &'a [Term],
    place: Place,
}

fn with_item(same: &Type, given: Type) -> Type {
    match same {
        Type::Set(_) => Type::Set(Box::new(given)),
        Type::Sequence(_) => Type::Sequence(Box::new(given)),
        Type::Queue(_, capacity) => Type::Queue(Box::new(given), *capacity),
        Type::Unknown
        | Type::Null
        | Type::Bool
        | Type::Int(_)
        | Type::Text
        | Type::Variant(_)
        | Type::Optional(_)
        | Type::Record { .. }
        | Type::Map(_, _)
        | Type::Lock(_)
        | Type::Timer
        | Type::Request
        | Type::Retry(_) => same.clone(),
    }
}
