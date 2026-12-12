use super::{Parse, Parser};
use crate::lexer::Kind;
use crate::operators::{self, Precedence};
use crate::{
    Bound, Change, Expression, ExpressionKind, Name, Problem, Quantifier, Segment, Selector,
};

type Outer = Option<(Precedence, &'static str)>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ArgumentContext {
    List,
    Substitution,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Calls {
    Allowed,
    Forbidden,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sets {
    Required,
    Optional,
}

fn boxed(expression: Expression) -> Box<Expression> {
    Box::new(expression)
}

impl Parser {
    pub(crate) fn expression(&mut self) -> Parse<Expression> {
        let start = self.place();
        let expression = self.expression_within(None)?;
        self.spans.push((start, self.tokens[self.at - 1].end));
        Ok(expression)
    }

    fn infix_here(&self) -> Option<(&'static str, Precedence)> {
        match self.kind() {
            Kind::Operator(symbol) => {
                let symbol = operators::canonical(symbol);
                operators::infix(symbol).map(|precedence| (symbol, precedence))
            }
            _ => None,
        }
    }

    fn expression_within(&mut self, outer: Outer) -> Parse<Expression> {
        if self.depth >= super::MOST_NESTING {
            return Err(Problem::at(
                format!("expressions nest more than {} deep", super::MOST_NESTING),
                self.place(),
            ));
        }
        self.depth += 1;
        let parsed = self.expression_chain(outer);
        self.depth -= 1;
        parsed
    }

    fn expression_chain(&mut self, outer: Outer) -> Parse<Expression> {
        let mut left = self.operand()?;
        while let Some((symbol, precedence)) = self.infix_here() {
            if let Some((outer, outer_symbol)) = outer
                && precedence.low <= outer.high
            {
                let looser = precedence.high < outer.low;
                let chained = symbol == outer_symbol && (outer.left || symbol == "\\X");
                if looser || chained {
                    break;
                }
                return Err(Problem::at(
                    format!(
                        "`{outer_symbol}` and `{symbol}` need parentheses to say which applies first"
                    ),
                    self.place(),
                ));
            }
            let left_end = self.tokens[self.at - 1].end;
            let token = self.bump();
            let name = Name {
                text: symbol.to_owned(),
                place: token.place,
            };
            let right = self.expression_within(Some((precedence, symbol)))?;
            if symbol == r"\/" {
                self.disjunct_ends.push((left.place, left_end));
                self.disjunct_ends
                    .push((right.place, self.tokens[self.at - 1].end));
            }
            let place = left.place;
            let kind = if symbol == "\\X" {
                match left.kind {
                    ExpressionKind::Product(mut factors) => {
                        factors.push(right);
                        ExpressionKind::Product(factors)
                    }
                    other => {
                        ExpressionKind::Product(vec![Expression { kind: other, place }, right])
                    }
                }
            } else {
                ExpressionKind::Infix(name, boxed(left), boxed(right))
            };
            left = Expression { kind, place };
        }
        Ok(left)
    }

    fn operand(&mut self) -> Parse<Expression> {
        let place = self.place();
        if self.is_operator("/\\") || self.is_operator("\\/") {
            return self.bullets();
        }
        let prefix = match self.kind() {
            Kind::Operator(symbol) => {
                operators::prefix(symbol).map(|precedence| (*symbol, precedence))
            }
            Kind::Word(word) => operators::prefix_word(word).map(|precedence| {
                let symbol: &'static str = match word.as_str() {
                    "DOMAIN" => "DOMAIN",
                    "ENABLED" => "ENABLED",
                    "UNCHANGED" => "UNCHANGED",
                    "SUBSET" => "SUBSET",
                    _ => "UNION",
                };
                (symbol, precedence)
            }),
            _ => None,
        };
        if let Some((symbol, precedence)) = prefix {
            self.bump();
            let operand = self.expression_within(Some((precedence, symbol)))?;
            let text = if symbol == "-" { "-." } else { symbol };
            return Ok(Expression {
                kind: ExpressionKind::Prefix(
                    Name {
                        text: text.to_owned(),
                        place,
                    },
                    boxed(operand),
                ),
                place,
            });
        }
        let mut expression = self.primary()?;
        loop {
            let place = self.place();
            if self.is_operator("[") {
                self.bump();
                let arguments = self.comma_list("]")?;
                let at = expression.place;
                expression = Expression {
                    kind: ExpressionKind::Apply(boxed(expression), arguments),
                    place: at,
                };
                continue;
            }
            if self.at_field_access() {
                self.bump();
                let field = self.field_name()?;
                let at = expression.place;
                expression = Expression {
                    kind: ExpressionKind::Field(boxed(expression), field),
                    place: at,
                };
                continue;
            }
            if let Kind::Operator(symbol) = self.kind()
                && operators::POSTFIX.contains(symbol)
            {
                let text = (*symbol).to_owned();
                self.bump();
                let at = expression.place;
                expression = Expression {
                    kind: ExpressionKind::Postfix(Name { text, place }, boxed(expression)),
                    place: at,
                };
                continue;
            }
            return Ok(expression);
        }
    }

    fn at_field_access(&self) -> bool {
        let field_follows = matches!(self.kind_at(1), Kind::Word(_));
        self.is_operator(".") && field_follows
    }

    fn field_name(&mut self) -> Parse<Name> {
        match self.kind() {
            Kind::Word(word) => {
                let text = word.clone();
                let place = self.bump().place;
                Ok(Name { text, place })
            }
            _ => self.fail("a field name"),
        }
    }

    fn bullets(&mut self) -> Parse<Expression> {
        let first = self.raw().clone();
        let conjunction = matches!(first.kind, Kind::Operator("/\\"));
        let column = first.place.column;
        let mut items = Vec::new();
        loop {
            self.bump();
            self.fences.push(column);
            let item = self.expression();
            self.fences.pop();
            items.push(item?);
            let next = self.raw();
            let same = next.kind == first.kind && next.place.column == column;
            let outside = self.fences.last().is_some_and(|fence| column <= *fence);
            if !same || outside {
                break;
            }
        }
        Ok(Expression {
            kind: ExpressionKind::Bullets(conjunction, items),
            place: first.place,
        })
    }

    pub(crate) fn comma_list(&mut self, close: &str) -> Parse<Vec<Expression>> {
        let mut items = vec![self.argument(ArgumentContext::List)?];
        while self.eat_operator(",") {
            items.push(self.argument(ArgumentContext::List)?);
        }
        self.expect_operator(close)?;
        Ok(items)
    }

    pub(super) fn argument(&mut self, context: ArgumentContext) -> Parse<Expression> {
        let boundary = context == ArgumentContext::Substitution && self.ends_substitution();
        let operand_follows = matches!(
            self.kind_at(1),
            Kind::Word(_)
                | Kind::Number(_)
                | Kind::Text(_)
                | Kind::Operator("(" | "{" | "[" | "<<")
        );
        let operator = match self.kind() {
            Kind::Word(word)
                if operators::prefix_word(word).is_some()
                    && (boundary || matches!(self.kind_at(1), Kind::Operator("," | ")"))) =>
            {
                Some(word.clone())
            }
            _ if boundary || !operand_follows => self.operator_symbol_at(0).map(str::to_owned),
            _ => None,
        };
        if let Some(symbol) = operator {
            let place = self.bump().place;
            return Ok(Expression {
                kind: ExpressionKind::Name(vec![Segment {
                    name: Name {
                        text: symbol,
                        place,
                    },
                    arguments: Vec::new(),
                }]),
                place,
            });
        }
        if self.is_word("LAMBDA") {
            return self.lambda();
        }
        self.expression()
    }

    fn lambda(&mut self) -> Parse<Expression> {
        let place = self.bump().place;
        let mut names = vec![self.identifier()?];
        while self.eat_operator(",") {
            names.push(self.identifier()?);
        }
        self.expect_operator(":")?;
        let body = self.expression()?;
        Ok(Expression {
            kind: ExpressionKind::Lambda(names, boxed(body)),
            place,
        })
    }

    fn primary(&mut self) -> Parse<Expression> {
        let place = self.place();
        let kind = match self.kind().clone() {
            Kind::Number(number) => {
                self.bump();
                ExpressionKind::Number(number)
            }
            Kind::Text(text) => {
                self.bump();
                ExpressionKind::Text(text)
            }
            Kind::Step(step) => {
                self.bump();
                ExpressionKind::StepName {
                    level: step.level,
                    name: step.name,
                    selectors: if self.eat_operator("!") {
                        self.segments(Calls::Allowed)?
                    } else {
                        Vec::new()
                    },
                }
            }
            Kind::Operator("@") => {
                self.bump();
                ExpressionKind::Old
            }
            Kind::Operator("(") => {
                self.bump();
                let inner = self.expression()?;
                self.expect_operator(")")?;
                ExpressionKind::Parens(boxed(inner))
            }
            Kind::Operator(symbol) if self.operator_called_like_a_function(symbol) => {
                return self.name_or_label(Calls::Allowed);
            }
            Kind::Operator("{") => return self.braces(),
            Kind::Operator("[") => return self.brackets(),
            Kind::Operator("<<") => return self.angles(),
            Kind::Operator(symbol @ ("\\A" | "\\E" | "\\AA" | "\\EE")) => {
                self.quantified(symbol)?
            }
            Kind::Word(word) => match word.as_str() {
                "IF" => self.if_then_else()?,
                "CASE" => return self.case(),
                "LET" => self.let_in()?,
                "CHOOSE" => self.choose()?,
                "LAMBDA" => return self.lambda(),
                "WF_" | "SF_" => self.fairness()?,
                "MODULE" => {
                    self.bump();
                    ExpressionKind::ModuleName(self.identifier()?)
                }
                _ if operators::RESERVED.contains(&word.as_str()) => {
                    return self.fail("an expression");
                }
                _ => return self.name_or_label(Calls::Allowed),
            },
            _ => return self.fail("an expression"),
        };
        Ok(Expression { kind, place })
    }

    fn operator_called_like_a_function(&self, symbol: &'static str) -> bool {
        let infix = operators::infix(operators::canonical(symbol)).is_some();
        let postfix = symbol != "'" && operators::POSTFIX.contains(&symbol);
        (infix || postfix) && self.is_operator_at(1, "(")
    }

    fn quantified(&mut self, symbol: &str) -> Parse<ExpressionKind> {
        self.bump();
        let quantifier = match symbol {
            "\\A" => Quantifier::Forall,
            "\\E" => Quantifier::Exists,
            "\\AA" => Quantifier::TemporalForall,
            _ => Quantifier::TemporalExists,
        };
        let bounds = self.bounds(Sets::Optional)?;
        self.expect_operator(":")?;
        let body = self.expression()?;
        Ok(ExpressionKind::Quantified(quantifier, bounds, boxed(body)))
    }

    fn if_then_else(&mut self) -> Parse<ExpressionKind> {
        self.bump();
        let condition = self.expression()?;
        self.expect_word("THEN")?;
        let then = self.expression()?;
        self.expect_word("ELSE")?;
        let otherwise = self.expression()?;
        Ok(ExpressionKind::If(
            boxed(condition),
            boxed(then),
            boxed(otherwise),
        ))
    }

    fn let_in(&mut self) -> Parse<ExpressionKind> {
        self.bump();
        let mut units = Vec::new();
        while !self.is_word("IN") {
            units.push(self.let_unit()?);
        }
        self.bump();
        let body = self.expression()?;
        Ok(ExpressionKind::Let(units, boxed(body)))
    }

    fn choose(&mut self) -> Parse<ExpressionKind> {
        let place = self.bump().place;
        let mut bounds = self.bounds(Sets::Optional)?;
        let one_bound = bounds.len() == 1;
        let binds_one_name = one_bound && bounds[0].names.len() == 1;
        let binds_one_tuple = one_bound && bounds[0].tuple;
        if !binds_one_name && !binds_one_tuple {
            return Err(Problem::at("CHOOSE binds one name or one tuple", place));
        }
        self.expect_operator(":")?;
        let body = self.expression()?;
        Ok(ExpressionKind::Choose(
            Box::new(bounds.remove(0)),
            boxed(body),
        ))
    }

    fn fairness(&mut self) -> Parse<ExpressionKind> {
        let start = self.place();
        let strong = self.is_word("SF_");
        self.bump();
        let subscript = self.subscript()?;
        self.expect_operator("(")?;
        let action = self.expression()?;
        self.expect_operator(")")?;
        self.fairness_ends
            .push((start, self.tokens[self.at - 1].end));
        Ok(ExpressionKind::Fair(
            strong,
            boxed(subscript),
            boxed(action),
        ))
    }

    fn case(&mut self) -> Parse<Expression> {
        let place = self.bump().place;
        let mut arms = Vec::new();
        let mut other = None;
        loop {
            if self.eat_word("OTHER") {
                self.expect_operator("->")?;
                other = Some(boxed(self.expression()?));
                break;
            }
            let condition = self.expression()?;
            self.expect_operator("->")?;
            let value = self.expression()?;
            arms.push((condition, value));
            if !self.eat_operator("[]") {
                break;
            }
        }
        Ok(Expression {
            kind: ExpressionKind::Case(arms, other),
            place,
        })
    }

    fn segments(&mut self, calls: Calls) -> Parse<Vec<Segment>> {
        let mut segments = Vec::new();
        loop {
            let name = self.segment_name()?;
            let arguments = if calls == Calls::Allowed && self.is_operator("(") {
                self.bump();
                self.comma_list(")")?
            } else {
                Vec::new()
            };
            segments.push(Segment { name, arguments });
            if !self.eat_operator("!") {
                break;
            }
        }
        Ok(segments)
    }

    fn name_or_label(&mut self, calls: Calls) -> Parse<Expression> {
        let place = self.place();
        let mut segments = self.segments(calls)?;
        if segments.len() == 1 && self.is_operator("::") {
            self.bump();
            let Segment { name, arguments } = segments.remove(0);
            let parameters = arguments
                .into_iter()
                .map(|argument| match argument.kind {
                    ExpressionKind::Name(mut path)
                        if path.len() == 1 && path[0].arguments.is_empty() =>
                    {
                        Ok(path.remove(0).name)
                    }
                    _ => Err(Problem::at(
                        "a label's parameters are names",
                        argument.place,
                    )),
                })
                .collect::<Parse<Vec<_>>>()?;
            let body = self.expression()?;
            return Ok(Expression {
                kind: ExpressionKind::Label(name, parameters, boxed(body)),
                place,
            });
        }
        Ok(Expression {
            kind: ExpressionKind::Name(segments),
            place,
        })
    }

    fn segment_name(&mut self) -> Parse<Name> {
        let place = self.place();
        let text = match self.kind() {
            Kind::Word(word) if !operators::RESERVED.contains(&word.as_str()) => word.clone(),
            Kind::Number(number) => number.clone(),
            Kind::Operator(symbol @ ("<<" | ">>" | ":" | "@")) => (*symbol).to_owned(),
            Kind::Operator("(") => {
                return Ok(Name {
                    text: String::new(),
                    place,
                });
            }
            _ => match self.operator_symbol_at(0) {
                Some(symbol) => symbol.to_owned(),
                None => return self.fail("a name"),
            },
        };
        self.bump();
        Ok(Name { text, place })
    }

    fn subscript(&mut self) -> Parse<Expression> {
        let place = self.place();
        if self.is_operator("<<") {
            return self.angles();
        }
        if self.eat_operator("(") {
            let inner = self.expression()?;
            self.expect_operator(")")?;
            return Ok(Expression {
                kind: ExpressionKind::Parens(boxed(inner)),
                place,
            });
        }
        let mut expression = self.name_or_label(Calls::Forbidden)?;
        while self.is_operator("[") || self.at_field_access() {
            if self.eat_operator("[") {
                let arguments = self.comma_list("]")?;
                let at = expression.place;
                expression = Expression {
                    kind: ExpressionKind::Apply(boxed(expression), arguments),
                    place: at,
                };
            } else {
                self.bump();
                let field = self.field_name()?;
                let at = expression.place;
                expression = Expression {
                    kind: ExpressionKind::Field(boxed(expression), field),
                    place: at,
                };
            }
        }
        Ok(expression)
    }

    fn angles(&mut self) -> Parse<Expression> {
        let place = self.bump().place;
        let mut items = Vec::new();
        if !self.is_operator(">>") && !self.is_operator(">>_") {
            items.push(self.expression()?);
            while self.eat_operator(",") {
                items.push(self.expression()?);
            }
        }
        if self.eat_operator(">>_") {
            if items.len() != 1 {
                return Err(Problem::at("`<<A>>_v` holds one action", place));
            }
            let subscript = self.subscript()?;
            return Ok(Expression {
                kind: ExpressionKind::Angle(boxed(items.remove(0)), boxed(subscript)),
                place,
            });
        }
        self.expect_operator(">>")?;
        Ok(Expression {
            kind: ExpressionKind::Tuple(items),
            place,
        })
    }

    fn braces(&mut self) -> Parse<Expression> {
        let place = self.bump().place;
        if self.eat_operator("}") {
            return Ok(Expression {
                kind: ExpressionKind::SetOf(Vec::new()),
                place,
            });
        }
        if let Some(kind) = self.attempt(|parser| {
            let Some(bound) = parser.one_bound()? else {
                return Ok(None);
            };
            if !parser.eat_operator(":") {
                return Ok(None);
            }
            let body = parser.expression()?;
            parser.expect_operator("}")?;
            Ok(Some(ExpressionKind::Filter(Box::new(bound), boxed(body))))
        }) {
            return Ok(Expression { kind, place });
        }
        let first = self.expression()?;
        if self.eat_operator(":") {
            let bounds = self.bounds(Sets::Required)?;
            self.expect_operator("}")?;
            return Ok(Expression {
                kind: ExpressionKind::Image(boxed(first), bounds),
                place,
            });
        }
        let mut items = vec![first];
        while self.eat_operator(",") {
            items.push(self.expression()?);
        }
        self.expect_operator("}")?;
        Ok(Expression {
            kind: ExpressionKind::SetOf(items),
            place,
        })
    }

    fn one_bound(&mut self) -> Parse<Option<Bound>> {
        let (names, tuple) = if self.is_operator("<<") {
            (self.tuple_names()?, true)
        } else if self.is_identifier_at(0) {
            (vec![self.identifier()?], false)
        } else {
            return Ok(None);
        };
        if !self.eat_operator("\\in") {
            return Ok(None);
        }
        let set = self.expression()?;
        Ok(Some(Bound {
            names,
            tuple,
            set: Some(set),
        }))
    }

    fn tuple_names(&mut self) -> Parse<Vec<Name>> {
        self.expect_operator("<<")?;
        let mut names = vec![self.identifier()?];
        while self.eat_operator(",") {
            names.push(self.identifier()?);
        }
        self.expect_operator(">>")?;
        Ok(names)
    }

    pub(crate) fn bounds(&mut self, sets: Sets) -> Parse<Vec<Bound>> {
        let mut bounds = Vec::new();
        loop {
            let place = self.place();
            let (names, tuple) = if self.is_operator("<<") {
                (self.tuple_names()?, true)
            } else {
                let mut names = vec![self.identifier()?];
                while self.is_operator(",") && self.is_identifier_at(1) {
                    self.bump();
                    names.push(self.identifier()?);
                }
                (names, false)
            };
            let set = if self.eat_operator("\\in") {
                Some(self.expression()?)
            } else if sets == Sets::Required || tuple {
                return Err(Problem::at("expected `\\in` and a set", place));
            } else {
                None
            };
            bounds.push(Bound { names, tuple, set });
            if !self.eat_operator(",") {
                return Ok(bounds);
            }
        }
    }

    fn brackets(&mut self) -> Parse<Expression> {
        let place = self.bump().place;
        let starts_with_field = matches!(self.kind(), Kind::Word(_));
        let record = starts_with_field && self.is_operator_at(1, "|->");
        let record_set = starts_with_field && self.is_operator_at(1, ":");
        if record || record_set {
            let separator = if record { "|->" } else { ":" };
            let mut fields = Vec::new();
            loop {
                let name = self.field_name()?;
                self.expect_operator(separator)?;
                fields.push((name, self.expression()?));
                if !self.eat_operator(",") {
                    break;
                }
            }
            self.expect_operator("]")?;
            let kind = if record {
                ExpressionKind::Record(fields)
            } else {
                ExpressionKind::Records(fields)
            };
            return Ok(Expression { kind, place });
        }
        if let Some(kind) = self.attempt(|parser| {
            let bounds = parser.bounds(Sets::Required)?;
            if !parser.eat_operator("|->") {
                return Ok(None);
            }
            let body = parser.expression()?;
            parser.expect_operator("]")?;
            Ok(Some(ExpressionKind::Function(bounds, boxed(body))))
        }) {
            return Ok(Expression { kind, place });
        }
        let first = self.expression()?;
        if self.eat_operator("->") {
            let range = self.expression()?;
            self.expect_operator("]")?;
            return Ok(Expression {
                kind: ExpressionKind::Functions(boxed(first), boxed(range)),
                place,
            });
        }
        if self.eat_word("EXCEPT") {
            let mut changes = Vec::new();
            loop {
                changes.push(self.change()?);
                if !self.eat_operator(",") {
                    break;
                }
            }
            self.expect_operator("]")?;
            return Ok(Expression {
                kind: ExpressionKind::Except(boxed(first), changes),
                place,
            });
        }
        if self.eat_operator("]_") {
            let subscript = self.subscript()?;
            return Ok(Expression {
                kind: ExpressionKind::Square(boxed(first), boxed(subscript)),
                place,
            });
        }
        self.fail("`->`, `EXCEPT` or `]_`")
    }

    fn change(&mut self) -> Parse<Change> {
        self.expect_operator("!")?;
        let mut path = Vec::new();
        loop {
            if self.eat_operator(".") {
                path.push(Selector::Field(self.field_name()?));
            } else if self.eat_operator("[") {
                path.push(Selector::Index(self.comma_list("]")?));
            } else {
                break;
            }
        }
        if path.is_empty() {
            return self.fail("`.` or `[` after `!`");
        }
        self.expect_operator("=")?;
        let value = self.expression()?;
        Ok(Change { path, value })
    }
}
