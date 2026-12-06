use super::types::{Binding, Scope, Type, Typed, fitted, fitted_when_present, same_owner};
use super::{Lowerer, Lowering};
use earnest_ast::{
    Binary, HelperKind, Language, MOST_NESTING, Reach, Shape, TOO_DEEP, Term, TermKind, Unary,
};
use earnest_diagnostics::Place;
use earnest_ir::{Expression, Math, Operator, Order, Shelf, Sweep};
use earnest_value::{IntType, Symbol, Value};

pub(super) fn apply(operator: Operator, arguments: Vec<Expression>) -> Expression {
    Expression::Apply(operator, arguments)
}

fn snake_case(name: &str) -> String {
    let mut snake = String::with_capacity(name.len() + 2);
    for letter in name.chars() {
        if letter.is_ascii_uppercase() {
            snake.push('_');
            snake.push(letter.to_ascii_lowercase());
        } else {
            snake.push(letter);
        }
    }
    snake
}

fn can_be_null(value_type: &Type) -> bool {
    matches!(value_type, Type::Optional(_) | Type::Null)
}

fn is_null(expression: Expression) -> Expression {
    apply(
        Operator::Equal,
        vec![expression, Expression::Const(Value::Null)],
    )
}

impl Lowerer<'_> {
    pub(super) fn term(&mut self, term: &Term, scope: &mut Scope) -> Lowering<Typed> {
        if self.depth >= MOST_NESTING {
            return Err(self.stop(term.place, "a deeply nested expression", TOO_DEEP));
        }
        self.depth = self.depth.saturating_add(1);
        let lowered = self.term_of(term, scope);
        self.depth = self.depth.saturating_sub(1);
        lowered
    }

    fn term_of(&mut self, term: &Term, scope: &mut Scope) -> Lowering<Typed> {
        let place = term.place;
        match &term.kind {
            TermKind::Null => Ok(Typed::new(Expression::Const(Value::Null), Type::Null)),
            TermKind::Bool(flag) => Ok(Typed::new(
                Expression::Const(Value::Bool(*flag)),
                Type::Bool,
            )),
            TermKind::Int(number) => Ok(Typed::new(
                Expression::Const(Value::Int(*number)),
                Type::Int(None),
            )),
            TermKind::Text(text) => Ok(self.text(text)),
            TermKind::Variant { owner, name } => Ok(self.variant(owner, name)),
            TermKind::Name(name) => self.name(name, place, scope),
            TermKind::Member(target, name) => self.member(target, name, place, scope),
            TermKind::Call {
                target,
                method,
                arguments,
            } => {
                let on = self.term(target, scope)?;
                if self.is_rust() && method == "is_multiple_of" && arguments.len() == 1 {
                    return self.multiple_of(target, &on.value_type, &arguments[0], place, scope);
                }
                self.method(on, method, arguments, place, scope)
            }
            TermKind::Helper {
                kind,
                name,
                arguments,
            } => self.helper(*kind, name, arguments, place, scope),
            TermKind::Unary(unary, inner) => self.unary(*unary, inner, scope),
            TermKind::Binary(binary, left, right) => {
                self.binary(*binary, left, right, place, scope)
            }
            TermKind::Choose(test, yes, no) => self.choose(test, yes, no, place, scope),
            TermKind::Record { .. } => self.record_literal(term, scope),
            TermKind::SetOf(items) => self.listed(items, Shelf::Set, place, scope),
            TermKind::SequenceOf(items) => self.listed(items, Shelf::Sequence, place, scope),
            TermKind::MapOf(entries) => self.map_of(entries, place, scope),
            TermKind::Lambda { .. } => Err(self.stop(
                place,
                "a function used as a value",
                "a function can only be passed to every, some, filter, forall and exists",
            )),
            TermKind::Bind { name, value, body } => {
                let bound = self.bound(name, value, scope)?;
                let slot = scope.slot();
                scope
                    .names
                    .push((name.clone(), Binding::Local(slot, bound.value_type)));
                let inner = self.term(body, scope);
                scope.names.pop();
                let lowered = inner?;
                Ok(Typed::new(
                    Expression::Bind {
                        slot,
                        value: Box::new(bound.expression),
                        body: Box::new(lowered.expression),
                    },
                    lowered.value_type,
                ))
            }
            TermKind::Wrap(inner) => {
                let lowered = self.term(inner, scope)?;
                if matches!(lowered.value_type, Type::Optional(_) | Type::Null) {
                    return Err(self.stop(
                        place,
                        "an optional value inside an optional value",
                        "an optional value can't hold another optional value",
                    ));
                }
                Ok(Typed::new(
                    apply(Operator::SomeOf, vec![lowered.expression]),
                    Type::optional(lowered.value_type),
                ))
            }
            TermKind::Present(inner) => self.present(inner, place, scope),
            TermKind::Across {
                reach,
                shape,
                parameter,
                body,
            } => self.across(*reach, shape, parameter, body, scope),
            TermKind::Template(_) => Err(self.stop(
                place,
                "a template string",
                "text is built only in a view's state and group labels",
            )),
            TermKind::Unpack { .. } | TermKind::Updates(_) | TermKind::Convert { .. } => {
                self.derived(term, scope)
            }
            TermKind::Declared { shape, value } => {
                let declared = self.shape(shape)?.value_type;
                let lowered = self.term(value, scope)?;
                let expression = self.coerce(lowered, &declared, value.place)?;
                Ok(Typed::new(expression, declared))
            }
            _ => Err(self.unknown_syntax(place, "an expression")),
        }
    }

    fn derived(&mut self, term: &Term, scope: &mut Scope) -> Lowering<Typed> {
        let place = term.place;
        match &term.kind {
            TermKind::Unpack {
                value,
                name,
                present,
                absent,
                absent_first,
            } => {
                let eagerness = if *absent_first {
                    Absent::Eager
                } else {
                    Absent::Lazy
                };
                self.unpack((value, name, present, absent), eagerness, place, scope)
            }
            TermKind::Updates(_) => Err(self.stop(
                place,
                "the state used as a value",
                "a helper that returns `Self` can be given back by an action, or spread into \
                 its result with `..self.helper(..)`: it is not a value a rule, a condition or \
                 another helper can read",
            )),
            TermKind::Convert { value_type, value } => {
                self.convert(*value_type, value, place, scope)
            }
            _ => Err(self.unknown_syntax(place, "an expression")),
        }
    }

    fn optional_value(&mut self, value: &Term, scope: &mut Scope) -> Lowering<(Expression, Type)> {
        let lowered = self.term(value, scope)?;
        match lowered.value_type {
            Type::Optional(inside) => Ok((lowered.expression, *inside)),
            other => Err(self.stop(
                value.place,
                &format!("{} where an `Option` is needed", other.kind()),
                "`Some(x)`, `unwrap_or` and `map_or` are read on an `Option`: a field, an \
                 input or a helper's result that is declared `Option<T>`",
            )),
        }
    }

    fn unpack(
        &mut self,
        parts: (&Term, &str, &Term, &Term),
        eagerness: Absent,
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let (value, name, present, absent) = parts;
        let (held_value, inside) = self.optional_value(value, scope)?;
        let held = scope.slot();
        let eager = if eagerness == Absent::Eager {
            let given = self.term(absent, scope)?;
            let slot = scope.slot();
            Some((slot, given))
        } else {
            None
        };
        let slot = scope.slot();
        scope
            .names
            .push((name.to_owned(), Binding::Local(slot, inside)));
        let yes = self.term(present, scope);
        scope.names.pop();
        let yes = yes?;
        let no = match &eager {
            Some((kept, given)) => Typed::new(Expression::Local(*kept), given.value_type.clone()),
            None => self.term(absent, scope)?,
        };
        let (yes_expression, no_expression, value_type) = self.join(yes, no, place)?;
        let looked = Expression::Choose(
            Box::new(is_null(Expression::Local(held))),
            Box::new(no_expression),
            Box::new(Expression::Bind {
                slot,
                value: Box::new(apply(Operator::Unwrap, vec![Expression::Local(held)])),
                body: Box::new(yes_expression),
            }),
        );
        let inner = match eager {
            Some((kept, given)) => Expression::Bind {
                slot: kept,
                value: Box::new(given.expression),
                body: Box::new(looked),
            },
            None => looked,
        };
        Ok(Typed::new(
            Expression::Bind {
                slot: held,
                value: Box::new(held_value),
                body: Box::new(inner),
            },
            value_type,
        ))
    }

    pub(super) fn unpack_changes(
        &mut self,
        parts: (&Term, &str, &Term, &Term),
        scope: &mut Scope,
    ) -> Lowering<Vec<Option<Expression>>> {
        let (value, name, present, absent) = parts;
        let (held_value, inside) = self.optional_value(value, scope)?;
        let held = scope.slot();
        let slot = scope.slot();
        scope
            .names
            .push((name.to_owned(), Binding::Local(slot, inside)));
        let yes = self.changes(present, scope);
        scope.names.pop();
        let yes = yes?;
        let no = self.changes(absent, scope)?;
        Ok(yes
            .into_iter()
            .zip(no)
            .enumerate()
            .map(|(index, pair)| match pair {
                (None, None) => None,
                (yes_expression, no_expression) => {
                    let present_branch = Expression::Bind {
                        slot,
                        value: Box::new(apply(Operator::Unwrap, vec![Expression::Local(held)])),
                        body: Box::new(yes_expression.unwrap_or(Expression::Field(index))),
                    };
                    let looked = Expression::Choose(
                        Box::new(is_null(Expression::Local(held))),
                        Box::new(no_expression.unwrap_or(Expression::Field(index))),
                        Box::new(present_branch),
                    );
                    Some(Expression::Bind {
                        slot: held,
                        value: Box::new(held_value.clone()),
                        body: Box::new(looked),
                    })
                }
            })
            .collect())
    }

    fn convert(
        &mut self,
        value_type: IntType,
        value: &Term,
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let lowered = self.term(value, scope)?;
        let given = Type::Int(Some(value_type));
        match lowered.value_type {
            Type::Bool => Ok(Typed::new(
                Expression::Choose(
                    Box::new(lowered.expression),
                    Box::new(Expression::Const(Value::Int(1))),
                    Box::new(Expression::Const(Value::Int(0))),
                ),
                given,
            )),
            Type::Int(Some(from)) if value_type.has_from(from) => {
                Ok(Typed::new(lowered.expression, given))
            }
            Type::Int(Some(from)) => Err(self.stop(
                place,
                &format!("`{}::from` of a `{}`", value_type.name(), from.name()),
                &format!(
                    "Rust has no `From<{}>` for `{}`, because a `{}` can hold a number a `{}` \
                     can't: use a type that holds every `{}`, or keep the number in `{}`",
                    from.name(),
                    value_type.name(),
                    from.name(),
                    value_type.name(),
                    from.name(),
                    from.name(),
                ),
            )),
            Type::Int(None) => Err(self.stop(
                place,
                &format!(
                    "`{}::from` of a number of no stated type",
                    value_type.name()
                ),
                "Rust can't tell which `From` impl a bare number means: give the number the type \
                 it has, as in `1_u8`, or convert a field, an input or a helper's result",
            )),
            other => Err(self.stop(
                place,
                &format!("`{}::from` of {}", value_type.name(), other.kind()),
                "the checker reads `from` of a boolean, which is 0 or 1, and of a number of a \
                 narrower integer type, as `u16::from(small)` in place of `as`",
            )),
        }
    }

    fn unknown_syntax(&mut self, place: Place, feature: &str) -> super::Stop {
        self.stop(
            place,
            feature,
            "this version of the checker does not know it",
        )
    }

    pub(super) fn text(&mut self, text: &str) -> Typed {
        Typed::new(
            Expression::Const(Value::Str(self.symbols.intern(text))),
            Type::Text,
        )
    }

    pub(super) fn variant(&mut self, owner: &str, name: &str) -> Typed {
        Typed::new(
            Expression::Const(Value::Str(self.symbols.intern(name))),
            Type::Variant(owner.to_owned()),
        )
    }

    pub(super) fn truth(&mut self, term: &Term, scope: &mut Scope) -> Lowering<Expression> {
        let lowered = self.term(term, scope)?;
        self.coerce(lowered, &Type::Bool, term.place)
    }

    fn number_kind(&self) -> Numbers {
        if self.is_rust() {
            Numbers::Wide
        } else {
            Numbers::Javascript
        }
    }

    pub(super) fn is_rust(&self) -> bool {
        self.draft.language == Language::Rust
    }

    pub(super) fn bound(&mut self, name: &str, value: &Term, scope: &mut Scope) -> Lowering<Typed> {
        let bound = self.term(value, scope)?;
        if self.is_rust() && bound.value_type.has_a_number_without_a_type() {
            return Err(self.stop(
                value.place,
                &format!("`let {name}` with a number of no stated type"),
                &format!(
                    "the checker can't tell which integer type the number has, and Rust may \
                     pick another than it would: write the type after the name, as in \
                     `let {name}: u8 = 1;`"
                ),
            ));
        }
        Ok(bound)
    }

    fn mixed(&mut self, left: &Type, right: &Type, place: Place) -> Lowering<()> {
        let Some((first, second)) = left.mixes_integer_types(right) else {
            return Ok(());
        };
        Err(self.stop(
            place,
            &format!(
                "a `{}` number with a `{}` number",
                first.name(),
                second.name()
            ),
            "Rust does not mix integer types: both numbers must have one type",
        ))
    }

    fn numbers(
        &mut self,
        left: (&Term, Typed),
        right: (&Term, Typed),
        place: Place,
        fallback: Option<IntType>,
    ) -> Lowering<(Expression, Expression, Option<IntType>)> {
        let ((left_term, first), (right_term, second)) = (left, right);
        self.mixed(&first.value_type, &second.value_type, place)?;
        let value_type = first
            .value_type
            .int_type()
            .or_else(|| second.value_type.int_type())
            .or(fallback);
        let lower = self.coerce(first, &Type::Int(value_type), left_term.place)?;
        let upper = self.coerce(second, &Type::Int(value_type), right_term.place)?;
        Ok((lower, upper, value_type))
    }

    fn default_int_type(&self) -> Option<IntType> {
        self.is_rust().then_some(IntType::I32)
    }

    fn name(&mut self, name: &str, place: Place, scope: &mut Scope) -> Lowering<Typed> {
        match scope.find(name) {
            Some(Binding::Local(slot, value_type)) => {
                return Ok(Typed::new(Expression::Local(slot), value_type));
            }
            Some(Binding::State) => {
                return Err(self.stop(
                    place,
                    &format!("the whole state `{name}` used as a value"),
                    "read one of its fields, or pass it to a helper function",
                ));
            }
            Some(Binding::Inputs) => {
                return Err(self.stop(
                    place,
                    &format!("the whole input `{name}` used as a value"),
                    "read one of its fields",
                ));
            }
            None => {}
        }
        let draft = self.draft;
        let Some((_, constant)) = draft.constants.iter().find(|(known, _)| known == name) else {
            return Err(self.stop(
                place,
                &format!("`{name}`"),
                "the model file does not define this name, so the checker can't know its value: declare \
                 it as a top-level constant, or take it as a parameter",
            ));
        };
        let running = (None, name.to_owned());
        if self.in_flight.contains(&running) {
            return Err(self.stop(
                place,
                &format!("recursion in `{name}`"),
                "a constant can't be defined by itself",
            ));
        }
        let mut fresh = Scope::starting_at(scope.slots);
        self.in_flight.push(running);
        let lowered = self.term(constant, &mut fresh);
        self.in_flight.pop();
        scope.slots = fresh.slots;
        lowered
    }

    fn member(
        &mut self,
        target: &Term,
        name: &str,
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        if let TermKind::Name(owner) = &target.kind {
            match scope.find(owner) {
                Some(Binding::State) => return self.state_field(name, place),
                Some(Binding::Inputs) => {
                    return match scope.input(name) {
                        Some((slot, value_type)) => {
                            Ok(Typed::new(Expression::Local(slot), value_type))
                        }
                        None => Err(self.stop(
                            place,
                            &format!("the input `{name}`"),
                            "the action declares no input with this name",
                        )),
                    };
                }
                Some(Binding::Local(_, _)) | None => {}
            }
        }
        let on = self.term(target, scope)?;
        self.field_of(on, name, place, scope)
    }

    fn present(&mut self, inner: &Term, place: Place, scope: &mut Scope) -> Lowering<Typed> {
        let lowered = self.term(inner, scope)?;
        match lowered.value_type {
            Type::Optional(inside) => Ok(Typed::new(
                apply(Operator::Unwrap, vec![lowered.expression]),
                *inside,
            )),
            Type::Null => Err(self.stop(
                place,
                "m.some(null)",
                "`null` holds no value, so reading it is a fault in every state",
            )),
            other => Ok(Typed::new(lowered.expression, other)),
        }
    }

    fn state_field(&mut self, name: &str, place: Place) -> Lowering<Typed> {
        let found = self
            .fields
            .iter()
            .position(|(known, _)| known == name)
            .and_then(|index| {
                self.fields
                    .get(index)
                    .map(|(_, value_type)| (index, value_type.clone()))
            });
        match found {
            Some((index, value_type)) => Ok(Typed::new(Expression::Field(index), value_type)),
            None => Err(self.stop(
                place,
                &format!("the state field `{name}`"),
                "the model declares no field with this name",
            )),
        }
    }

    fn field_of(
        &mut self,
        on: Typed,
        name: &str,
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let (base, fields) = match on.value_type {
            Type::Record { fields, .. } => (on.expression, fields),
            Type::Optional(inner) => match *inner {
                Type::Record { fields, .. } => {
                    (apply(Operator::Unwrap, vec![on.expression]), fields)
                }
                other => {
                    let unwrapped = Typed::new(on.expression, Type::optional(other));
                    return self.method(unwrapped, &snake_case(name), &[], place, scope);
                }
            },
            other => {
                let primitive = Typed::new(on.expression, other);
                return self.method(primitive, &snake_case(name), &[], place, scope);
            }
        };
        let Some((_, value_type)) = fields.iter().find(|(known, _)| known == name) else {
            return Err(self.stop(
                place,
                &format!("the field `{name}`"),
                "the record has no field with this name",
            ));
        };
        let symbol = self.symbols.intern(name);
        Ok(Typed::new(
            Expression::Get(Box::new(base), symbol),
            value_type.clone(),
        ))
    }

    fn helper(
        &mut self,
        kind: HelperKind,
        name: &str,
        arguments: &[Term],
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let entered = self.enter_helper(kind, name, arguments, place, scope)?;
        let mut inner = entered.inner;
        self.in_flight.push(entered.running);
        let body = self.term(entered.body, &mut inner);
        self.in_flight.pop();
        scope.slots = inner.slots;
        let lowered = body?;
        let expression = bind_all(entered.bound, lowered.expression);
        Ok(Typed::new(expression, lowered.value_type))
    }

    pub(super) fn helper_changes(
        &mut self,
        kind: HelperKind,
        name: &str,
        arguments: &[Term],
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Vec<Option<Expression>>> {
        let entered = self.enter_helper(kind, name, arguments, place, scope)?;
        let mut inner = entered.inner;
        self.in_flight.push(entered.running);
        let updates = self.changes(entered.body, &mut inner);
        self.in_flight.pop();
        scope.slots = inner.slots;
        Ok(updates?
            .into_iter()
            .map(|update| update.map(|expression| bind_all(entered.bound.clone(), expression)))
            .collect())
    }

    fn multiple_of(
        &mut self,
        number: &Term,
        value_type: &Type,
        divisor: &Term,
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        if !matches!(value_type, Type::Int(Some(each)) if !each.is_signed()) {
            let feature = if let Type::Int(Some(each)) = value_type {
                format!("`is_multiple_of` on `{}`", each.name())
            } else {
                format!("`is_multiple_of` on {}", value_type.kind())
            };
            return Err(self.stop(
                place,
                &feature,
                "`is_multiple_of` is a method of the unsigned integer types only, and Rust \
                 refuses it on any other (E0599): write `n % d == 0` where `n` can't be negative",
            ));
        }
        let made = |kind: TermKind| Term::new(place, kind);
        let equals = |left: Term, right: Term| {
            made(TermKind::Binary(
                Binary::Equal,
                Box::new(left),
                Box::new(right),
            ))
        };
        let zero = || made(TermKind::Int(0));
        let remainder = made(TermKind::Binary(
            Binary::Remainder,
            Box::new(number.clone()),
            Box::new(divisor.clone()),
        ));
        let desugared = made(TermKind::Choose(
            Box::new(equals(divisor.clone(), zero())),
            Box::new(equals(number.clone(), zero())),
            Box::new(equals(remainder, zero())),
        ));
        self.term(&desugared, scope)
    }

    fn unary(&mut self, unary: Unary, inner: &Term, scope: &mut Scope) -> Lowering<Typed> {
        match unary {
            Unary::Not => {
                let lowered = self.truth(inner, scope)?;
                Ok(Typed::new(apply(Operator::Not, vec![lowered]), Type::Bool))
            }
            Unary::Negate => {
                let lowered = self.term(inner, scope)?;
                let value_type = lowered.value_type.int_type();
                let number = self.coerce(lowered, &Type::Int(value_type), inner.place)?;
                Ok(Typed::new(
                    in_type(
                        apply(Operator::Negate, vec![number]),
                        value_type,
                        self.number_kind(),
                    ),
                    Type::Int(value_type),
                ))
            }
            _ => Err(self.unknown_syntax(inner.place, "an operator")),
        }
    }

    fn binary(
        &mut self,
        binary: Binary,
        left: &Term,
        right: &Term,
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let operator = match binary {
            Binary::And | Binary::Or => {
                let first = Box::new(self.truth(left, scope)?);
                let second = Box::new(self.truth(right, scope)?);
                let expression = if binary == Binary::And {
                    Expression::And(first, second)
                } else {
                    Expression::Or(first, second)
                };
                return Ok(Typed::new(expression, Type::Bool));
            }
            Binary::Equal | Binary::Differ => {
                let first = self.term(left, scope)?;
                let second = self.term(right, scope)?;
                let operator = if binary == Binary::Equal {
                    Operator::Equal
                } else {
                    Operator::Differ
                };
                return self.equality(operator, first, second, place);
            }
            Binary::Less => return self.order(Order::Less, left, right, place, scope),
            Binary::LessOrEqual => {
                return self.order(Order::LessOrEqual, left, right, place, scope);
            }
            Binary::Greater => return self.order(Order::Greater, left, right, place, scope),
            Binary::GreaterOrEqual => {
                return self.order(Order::GreaterOrEqual, left, right, place, scope);
            }
            Binary::Add => Operator::Math(Math::Add),
            Binary::Subtract => Operator::Math(Math::Subtract),
            Binary::Multiply => Operator::Math(Math::Multiply),
            Binary::Remainder => Operator::Math(Math::TruncatedRemainder(None)),
            Binary::Divide => Operator::Math(Math::TruncatedDivide),
            _ => return Err(self.unknown_syntax(place, "an operator")),
        };
        let first = self.term(left, scope)?;
        let second = self.term(right, scope)?;
        let (lower, upper, value_type) =
            self.numbers((left, first), (right, second), place, None)?;
        let operator = match operator {
            Operator::Math(Math::TruncatedRemainder(_)) => {
                Operator::Math(Math::TruncatedRemainder(value_type))
            }
            other => other,
        };
        Ok(Typed::new(
            in_type(
                apply(operator, vec![lower, upper]),
                value_type,
                self.number_kind(),
            ),
            Type::Int(value_type),
        ))
    }

    fn order(
        &mut self,
        order: Order,
        left: &Term,
        right: &Term,
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let first = self.term(left, scope)?;
        let second = self.term(right, scope)?;
        if can_be_null(&first.value_type) && can_be_null(&second.value_type) {
            return Err(self.stop(
                place,
                "two optional values compared by order",
                "`<`, `<=`, `>` and `>=` compare numbers, and an optional value has no order: \
                 test that it is present, then compare the number it holds with a number (in \
                 Rust, `value.is_some_and(|number| number < 5)`)",
            ));
        }
        let fallback = self.default_int_type();
        let (lower, upper, _) = self.numbers((left, first), (right, second), place, fallback)?;
        Ok(Typed::new(
            apply(Operator::Order(order), vec![lower, upper]),
            Type::Bool,
        ))
    }

    pub(super) fn equality(
        &mut self,
        operator: Operator,
        left: Typed,
        right: Typed,
        place: Place,
    ) -> Lowering<Typed> {
        self.mixed(&left.value_type, &right.value_type, place)?;
        let never_null = |value_type: &Type| {
            !matches!(value_type, Type::Null | Type::Optional(_) | Type::Unknown)
        };
        let both = match (&left.value_type, &right.value_type) {
            (Type::Null, other) | (other, Type::Null) if never_null(other) => None,
            (first, second) => first.union(second),
        };
        let Some(joined) = both else {
            let feature = format!(
                "{} compared with {}",
                left.value_type.kind(),
                right.value_type.kind()
            );
            return Err(self.stop(
                place,
                &feature,
                "the two sides can never be equal, so the comparison is a mistake",
            ));
        };
        let value_type = match (joined, self.default_int_type()) {
            (Type::Int(None), Some(fallback)) => Type::Int(Some(fallback)),
            (kept, _) => kept,
        };
        let first = self.coerce(left, &value_type, place)?;
        let second = self.coerce(right, &value_type, place)?;
        Ok(Typed::new(apply(operator, vec![first, second]), Type::Bool))
    }

    fn choose(
        &mut self,
        test: &Term,
        yes: &Term,
        no: &Term,
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let tested = self.truth(test, scope)?;
        let first = self.term(yes, scope)?;
        let second = self.term(no, scope)?;
        let (first_expression, second_expression, value_type) = self.join(first, second, place)?;
        Ok(Typed::new(
            Expression::Choose(
                Box::new(tested),
                Box::new(first_expression),
                Box::new(second_expression),
            ),
            value_type,
        ))
    }

    pub(super) fn join(
        &mut self,
        left: Typed,
        right: Typed,
        place: Place,
    ) -> Lowering<(Expression, Expression, Type)> {
        self.mixed(&left.value_type, &right.value_type, place)?;
        let Some(value_type) = left.value_type.union(&right.value_type) else {
            let feature = format!(
                "a choice between {} and {}",
                left.value_type.kind(),
                right.value_type.kind()
            );
            return Err(self.stop(
                place,
                &feature,
                "both branches must give the same kind of value",
            ));
        };
        let first = self.coerce(left, &value_type, place)?;
        let second = self.coerce(right, &value_type, place)?;
        Ok((first, second, value_type))
    }

    fn record_literal(&mut self, term: &Term, scope: &mut Scope) -> Lowering<Typed> {
        let TermKind::Record {
            owner,
            base,
            fields,
        } = &term.kind
        else {
            return Err(self.stop(term.place, "a record", "this is not a record literal"));
        };
        self.record(owner.as_deref(), base.as_deref(), fields, term.place, scope)
    }

    fn record(
        &mut self,
        owner: Option<&str>,
        base: Option<&Term>,
        fields: &[(String, Term)],
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let mut expressions = Vec::with_capacity(fields.len());
        let mut types = Vec::with_capacity(fields.len());
        for (name, value) in fields {
            let lowered = self.term(value, scope)?;
            expressions.push((self.symbols.intern(name), lowered.expression));
            types.push((name.clone(), lowered.value_type));
        }
        let Some(spread) = base else {
            expressions.sort_by_key(|(symbol, _)| *symbol);
            return Ok(Typed::new(
                Expression::Record(expressions),
                Type::named(owner.map(str::to_owned), types),
            ));
        };
        let spread_in = self.term(spread, scope)?;
        let on = match spread_in.value_type {
            Type::Optional(inner) if matches!(*inner, Type::Record { .. }) => {
                Typed::new(apply(Operator::Unwrap, vec![spread_in.expression]), *inner)
            }
            other => Typed::new(spread_in.expression, other),
        };
        let Type::Record {
            owner: spread_owner,
            fields: mut known,
        } = on.value_type
        else {
            return Err(self.stop(
                place,
                &format!("a spread of {}", on.value_type.kind()),
                "only a record can be spread into a record",
            ));
        };
        let spread_owner_text = spread_owner.clone();
        if let (Some(built), Some(spread)) = (owner, spread_owner_text.as_deref())
            && built != spread
        {
            return Err(self.stop(
                place,
                &format!("a spread of a record of type `{spread}` into a `{built}`"),
                "two structs are two types, even with the same fields (E0308)",
            ));
        }
        let mut changes = Vec::with_capacity(expressions.len());
        for ((symbol, expression), (name, value_type)) in expressions.into_iter().zip(types) {
            let wanted = known
                .iter()
                .find(|(have, _)| *have == name)
                .map(|(_, wanted)| wanted.clone());
            if let Some(wanted_type) = wanted {
                let coerced =
                    self.coerce(Typed::new(expression, value_type), &wanted_type, place)?;
                changes.push((symbol, coerced));
            } else {
                known.push((name, value_type));
                changes.push((symbol, expression));
            }
        }
        Ok(Typed::new(
            Expression::With(Box::new(on.expression), changes),
            Type::named(owner.map(str::to_owned).or(spread_owner), known),
        ))
    }

    fn listed(
        &mut self,
        items: &[Term],
        kind: Shelf,
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let mut lowered = Vec::with_capacity(items.len());
        for item in items {
            lowered.push(self.term(item, scope)?);
        }
        let item_type = joined_type(lowered.iter().map(|typed| &typed.value_type));
        let mut expressions = Vec::with_capacity(lowered.len());
        for typed in lowered {
            expressions.push(self.coerce(typed, &item_type, place)?);
        }
        Ok(if kind == Shelf::Set {
            Typed::new(
                Expression::SetOf(expressions),
                Type::Set(Box::new(item_type)),
            )
        } else {
            Typed::new(
                Expression::SequenceOf(expressions),
                Type::Sequence(Box::new(item_type)),
            )
        })
    }

    fn map_of(
        &mut self,
        entries: &[(Term, Term)],
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let mut lowered = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            lowered.push((self.term(key, scope)?, self.term(value, scope)?));
        }
        let key_type = joined_type(lowered.iter().map(|(key, _)| &key.value_type));
        let value_type = joined_type(lowered.iter().map(|(_, value)| &value.value_type));
        let mut expressions = Vec::with_capacity(lowered.len());
        for (key, value) in lowered {
            expressions.push((
                self.coerce(key, &key_type, place)?,
                self.coerce(value, &value_type, place)?,
            ));
        }
        Ok(Typed::new(
            Expression::MapOf(expressions),
            Type::Map(Box::new(key_type), Box::new(value_type)),
        ))
    }

    fn across(
        &mut self,
        reach: Reach,
        shape: &Shape,
        parameter: &str,
        body: &Term,
        scope: &mut Scope,
    ) -> Lowering<Typed> {
        let sweep = match reach {
            Reach::Every => Sweep::Every,
            Reach::Some => Sweep::Some,
            _ => return Err(self.unknown_syntax(body.place, "a choice over a declaration")),
        };
        let shaped = self.shape(shape)?;
        let values = self.all_values(&shaped.domain, shape.place)?;
        let slot = scope.slot();
        scope.names.push((
            parameter.to_owned(),
            Binding::Local(slot, shaped.value_type),
        ));
        let inner = self.truth(body, scope);
        scope.names.pop();
        Ok(Typed::new(
            Expression::Sweep {
                sweep,
                shelf: Shelf::Set,
                slot,
                source: Box::new(Expression::Const(Value::sequence(values))),
                body: Box::new(inner?),
            },
            Type::Bool,
        ))
    }

    pub(super) fn coerce(
        &mut self,
        have: Typed,
        want: &Type,
        place: Place,
    ) -> Lowering<Expression> {
        if have.value_type.fits(want) {
            return self.typed_as(have, want, place);
        }
        match (have.expression, have.value_type, want) {
            (expression, Type::Optional(inner), wanted) if !matches!(wanted, Type::Optional(_)) => {
                self.coerce(
                    Typed::new(apply(Operator::Unwrap, vec![expression]), *inner),
                    wanted,
                    place,
                )
            }
            (expression, value_type, Type::Optional(inner))
                if !matches!(value_type, Type::Optional(_)) =>
            {
                let coerced = self.coerce(Typed::new(expression, value_type), inner, place)?;
                Ok(apply(Operator::SomeOf, vec![coerced]))
            }
            (expression, Type::Optional(inner), Type::Optional(wanted)) => {
                let present = Typed::new(apply(Operator::Unwrap, vec![expression.clone()]), *inner);
                let coerced = self.coerce(present, wanted, place)?;
                Ok(Expression::Choose(
                    Box::new(is_null(expression)),
                    Box::new(Expression::Const(Value::Null)),
                    Box::new(apply(Operator::SomeOf, vec![coerced])),
                ))
            }
            (
                Expression::Record(fields),
                Type::Record {
                    owner: have_owner,
                    fields: have_types,
                },
                Type::Record {
                    owner: want_owner,
                    fields: want_types,
                },
            ) if have_types.len() == want_types.len()
                && same_owner(have_owner.as_ref(), want_owner.as_ref()) =>
            {
                self.coerce_record(fields, &have_types, want_types, place)
            }
            (
                expression,
                Type::Record {
                    owner: have_owner,
                    fields: have_types,
                },
                Type::Record {
                    owner: want_owner,
                    fields: want_types,
                },
            ) if have_types.len() == want_types.len()
                && same_owner(have_owner.as_ref(), want_owner.as_ref()) =>
            {
                self.coerce_fields(expression, &have_types, want_types, place)
            }
            (Expression::SetOf(items), Type::Set(item), Type::Set(wanted)) => Ok(
                Expression::SetOf(self.coerce_each(items, &item, wanted, place)?),
            ),
            (
                Expression::SequenceOf(items),
                Type::Sequence(item),
                Type::Sequence(wanted) | Type::Queue(wanted, _),
            ) => Ok(Expression::SequenceOf(
                self.coerce_each(items, &item, wanted, place)?,
            )),
            (
                Expression::MapOf(entries),
                Type::Map(key, value),
                Type::Map(wanted_key, wanted_value),
            ) => {
                let mut coerced = Vec::with_capacity(entries.len());
                for (entry_key, entry_value) in entries {
                    coerced.push((
                        self.coerce(Typed::new(entry_key, (*key).clone()), wanted_key, place)?,
                        self.coerce(
                            Typed::new(entry_value, (*value).clone()),
                            wanted_value,
                            place,
                        )?,
                    ));
                }
                Ok(Expression::MapOf(coerced))
            }
            (_, value_type, wanted) => {
                let feature = format!(
                    "{} where {} is needed",
                    value_type.described(),
                    wanted.described()
                );
                Err(self.stop(
                    place,
                    &feature,
                    "the value has the wrong kind for this place",
                ))
            }
        }
    }

    fn typed_as(&mut self, have: Typed, want: &Type, place: Place) -> Lowering<Expression> {
        self.mixed(&have.value_type, want, place)?;
        Ok(match (&have.value_type, want) {
            (Type::Int(None), Type::Int(Some(value_type))) => fitted(have.expression, *value_type),
            (Type::Optional(inner), Type::Optional(wanted)) => match (&**inner, &**wanted) {
                (Type::Int(None), Type::Int(Some(value_type))) => {
                    fitted_when_present(have.expression, *value_type)
                }
                _ => have.expression,
            },
            _ => have.expression,
        })
    }

    fn coerce_fields(
        &mut self,
        record: Expression,
        have: &[(String, Type)],
        want: &[(String, Type)],
        place: Place,
    ) -> Lowering<Expression> {
        let mut changes = Vec::new();
        for (name, wanted_type) in want {
            let Some((_, had_type)) = have.iter().find(|(known, _)| known == name) else {
                return Err(self.stop(
                    place,
                    &format!("the record field `{name}`"),
                    "the record given here has no field with this name",
                ));
            };
            let symbol = self.symbols.intern(name);
            let read = Expression::Get(Box::new(record.clone()), symbol);
            let coerced = self.coerce(
                Typed::new(read.clone(), had_type.clone()),
                wanted_type,
                place,
            )?;
            if coerced != read {
                changes.push((symbol, coerced));
            }
        }
        Ok(if changes.is_empty() {
            record
        } else {
            Expression::With(Box::new(record), changes)
        })
    }

    fn coerce_each(
        &mut self,
        items: Vec<Expression>,
        have: &Type,
        want: &Type,
        place: Place,
    ) -> Lowering<Vec<Expression>> {
        let mut coerced = Vec::with_capacity(items.len());
        for item in items {
            coerced.push(self.coerce(Typed::new(item, have.clone()), want, place)?);
        }
        Ok(coerced)
    }

    fn coerce_record(
        &mut self,
        fields: Vec<(Symbol, Expression)>,
        have: &[(String, Type)],
        want: &[(String, Type)],
        place: Place,
    ) -> Lowering<Expression> {
        let mut coerced = Vec::with_capacity(fields.len());
        for (symbol, expression) in fields {
            let name = self.symbols.name(symbol).to_owned();
            let had = have.iter().find(|(known, _)| *known == name);
            let wanted = want.iter().find(|(known, _)| *known == name);
            let (Some((_, had_type)), Some((_, wanted_type))) = (had, wanted) else {
                return Err(self.stop(
                    place,
                    &format!("the record field `{name}`"),
                    "the record needed here has no field with this name",
                ));
            };
            let typed = Typed::new(expression, had_type.clone());
            coerced.push((symbol, self.coerce(typed, wanted_type, place)?));
        }
        Ok(Expression::Record(coerced))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Absent {
    Eager,
    Lazy,
}

struct Entered<'h> {
    body: &'h Term,
    inner: Scope,
    bound: Vec<(usize, Expression)>,
    running: (Option<HelperKind>, String),
}

fn bind_all(bound: Vec<(usize, Expression)>, body: Expression) -> Expression {
    bound
        .into_iter()
        .rev()
        .fold(body, |body_expression, (slot, value)| Expression::Bind {
            slot,
            value: Box::new(value),
            body: Box::new(body_expression),
        })
}

impl<'a> Lowerer<'a> {
    fn enter_helper(
        &mut self,
        kind: HelperKind,
        name: &str,
        arguments: &[Term],
        place: Place,
        scope: &mut Scope,
    ) -> Lowering<Entered<'a>> {
        let draft: &'a earnest_ast::Draft = self.draft;
        let known = draft
            .helpers
            .iter()
            .find(|helper| helper.kind == kind && helper.name == name);
        let Some(found) = known else {
            return Err(self.stop(
                place,
                &format!("a call to `{name}`"),
                "it is not a library primitive or a function defined in the model file",
            ));
        };
        let running = (Some(kind), name.to_owned());
        if self.in_flight.contains(&running) {
            return Err(self.stop(
                place,
                &format!("recursion in `{name}`"),
                "a helper function can't call itself",
            ));
        }
        if found.parameters.len() != arguments.len() {
            return Err(self.stop(
                place,
                &format!("a call to `{name}`"),
                "the number of arguments differs from the function's parameters",
            ));
        }
        let mut passed = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let whole_state = matches!(&argument.kind, TermKind::Name(owner)
                if matches!(scope.find(owner), Some(Binding::State)));
            passed.push(if whole_state {
                None
            } else {
                Some(self.term(argument, scope)?)
            });
        }
        let mut inner = Scope::starting_at(scope.slots);
        let mut bound = Vec::new();
        for (parameter, value) in found.parameters.iter().zip(passed) {
            match value {
                None => inner.names.push((parameter.clone(), Binding::State)),
                Some(lowered) => {
                    let slot = inner.slot();
                    inner
                        .names
                        .push((parameter.clone(), Binding::Local(slot, lowered.value_type)));
                    bound.push((slot, lowered.expression));
                }
            }
        }
        Ok(Entered {
            body: &found.body,
            inner,
            bound,
            running,
        })
    }
}

fn joined_type<'t>(types: impl Iterator<Item = &'t Type> + Clone) -> Type {
    let first_known = types
        .clone()
        .find(|value_type| !matches!(value_type, Type::Unknown | Type::Null))
        .cloned()
        .unwrap_or(Type::Unknown);
    types.fold(first_known, |joined, value_type| {
        joined.union(value_type).unwrap_or(joined)
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Numbers {
    Wide,
    Javascript,
}

fn in_type(expression: Expression, value_type: Option<IntType>, numbers: Numbers) -> Expression {
    match (value_type, numbers) {
        (Some(known), _) => apply(Operator::Fit(known), vec![expression]),
        (None, Numbers::Wide) => expression,
        (None, Numbers::Javascript) => apply(Operator::Safe, vec![expression]),
    }
}
