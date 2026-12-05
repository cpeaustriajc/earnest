use super::{Parse, Parser};
use crate::lexer::Kind;
use crate::ops::{self, Precedence};
use crate::{Bound, Change, Expr, ExprKind, Name, Problem, Quantifier, Segment, Selector};

type Outer = Option<(Precedence, &'static str)>;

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

fn boxed(expr: Expr) -> Box<Expr> {
    Box::new(expr)
}

impl Parser {
    pub(crate) fn expr(&mut self) -> Parse<Expr> {
        self.expr_within(None)
    }

    fn infix_here(&self) -> Option<(&'static str, Precedence)> {
        match self.kind() {
            Kind::Op(symbol) => {
                let symbol = ops::canonical(symbol);
                ops::infix(symbol).map(|precedence| (symbol, precedence))
            }
            _ => None,
        }
    }

    fn expr_within(&mut self, outer: Outer) -> Parse<Expr> {
        if self.depth >= super::MOST_NESTING {
            return Err(Problem::at(
                format!("expressions nest more than {} deep", super::MOST_NESTING),
                self.place(),
            ));
        }
        self.depth += 1;
        let parsed = self.expr_chain(outer);
        self.depth -= 1;
        parsed
    }

    fn expr_chain(&mut self, outer: Outer) -> Parse<Expr> {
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
            let token = self.bump();
            let name = Name {
                text: symbol.to_owned(),
                place: token.place,
            };
            let right = self.expr_within(Some((precedence, symbol)))?;
            let place = left.place;
            let kind = if symbol == "\\X" {
                match left.kind {
                    ExprKind::Product(mut factors) => {
                        factors.push(right);
                        ExprKind::Product(factors)
                    }
                    other => ExprKind::Product(vec![Expr { kind: other, place }, right]),
                }
            } else {
                ExprKind::Infix(name, boxed(left), boxed(right))
            };
            left = Expr { kind, place };
        }
        Ok(left)
    }

    fn operand(&mut self) -> Parse<Expr> {
        let place = self.place();
        if self.is_op("/\\") || self.is_op("\\/") {
            return self.bullets();
        }
        let prefix = match self.kind() {
            Kind::Op(symbol) => ops::prefix(symbol).map(|precedence| (*symbol, precedence)),
            Kind::Word(word) => ops::prefix_word(word).map(|precedence| {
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
            let operand = self.expr_within(Some((precedence, symbol)))?;
            let text = if symbol == "-" { "-." } else { symbol };
            return Ok(Expr {
                kind: ExprKind::Prefix(
                    Name {
                        text: text.to_owned(),
                        place,
                    },
                    boxed(operand),
                ),
                place,
            });
        }
        let mut expr = self.primary()?;
        loop {
            let place = self.place();
            if self.is_op("[") {
                self.bump();
                let arguments = self.comma_list("]")?;
                let at = expr.place;
                expr = Expr {
                    kind: ExprKind::Apply(boxed(expr), arguments),
                    place: at,
                };
                continue;
            }
            if self.at_field_access() {
                self.bump();
                let field = self.field_name()?;
                let at = expr.place;
                expr = Expr {
                    kind: ExprKind::Field(boxed(expr), field),
                    place: at,
                };
                continue;
            }
            if let Kind::Op(symbol) = self.kind()
                && ops::POSTFIX.contains(symbol)
            {
                let text = (*symbol).to_owned();
                self.bump();
                let at = expr.place;
                expr = Expr {
                    kind: ExprKind::Postfix(Name { text, place }, boxed(expr)),
                    place: at,
                };
                continue;
            }
            return Ok(expr);
        }
    }

    fn at_field_access(&self) -> bool {
        let field_follows = matches!(self.kind_at(1), Kind::Word(_));
        self.is_op(".") && field_follows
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

    fn bullets(&mut self) -> Parse<Expr> {
        let first = self.raw().clone();
        let conjunction = matches!(first.kind, Kind::Op("/\\"));
        let column = first.place.column;
        let mut items = Vec::new();
        loop {
            self.bump();
            self.fences.push(column);
            let item = self.expr();
            self.fences.pop();
            items.push(item?);
            let next = self.raw();
            let same = next.kind == first.kind && next.place.column == column;
            let outside = self.fences.last().is_some_and(|fence| column <= *fence);
            if !same || outside {
                break;
            }
        }
        Ok(Expr {
            kind: ExprKind::Bullets(conjunction, items),
            place: first.place,
        })
    }

    pub(crate) fn comma_list(&mut self, close: &str) -> Parse<Vec<Expr>> {
        let mut items = vec![self.argument()?];
        while self.eat_op(",") {
            items.push(self.argument()?);
        }
        self.expect_op(close)?;
        Ok(items)
    }

    pub(crate) fn argument(&mut self) -> Parse<Expr> {
        let operand_follows = matches!(
            self.kind_at(1),
            Kind::Word(_) | Kind::Number(_) | Kind::Text(_) | Kind::Op("(" | "{" | "[" | "<<")
        );
        if let Some(symbol) = self.operator_symbol_at(0)
            && !operand_follows
        {
            let place = self.bump().place;
            return Ok(Expr {
                kind: ExprKind::Name(vec![Segment {
                    name: Name {
                        text: symbol.to_owned(),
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
        self.expr()
    }

    fn lambda(&mut self) -> Parse<Expr> {
        let place = self.bump().place;
        let mut names = vec![self.identifier()?];
        while self.eat_op(",") {
            names.push(self.identifier()?);
        }
        self.expect_op(":")?;
        let body = self.expr()?;
        Ok(Expr {
            kind: ExprKind::Lambda(names, boxed(body)),
            place,
        })
    }

    fn primary(&mut self) -> Parse<Expr> {
        let place = self.place();
        let kind = match self.kind().clone() {
            Kind::Number(number) => {
                self.bump();
                ExprKind::Number(number)
            }
            Kind::Text(text) => {
                self.bump();
                ExprKind::Text(text)
            }
            Kind::Step(step) => {
                self.bump();
                ExprKind::StepName {
                    level: step.level,
                    name: step.name,
                }
            }
            Kind::Op("@") => {
                self.bump();
                ExprKind::Old
            }
            Kind::Op("(") => {
                self.bump();
                let inner = self.expr()?;
                self.expect_op(")")?;
                ExprKind::Parens(boxed(inner))
            }
            Kind::Op(symbol) if self.infix_called_like_a_function(symbol) => {
                return self.name_or_label(Calls::Allowed);
            }
            Kind::Op("{") => return self.braces(),
            Kind::Op("[") => return self.brackets(),
            Kind::Op("<<") => return self.angles(),
            Kind::Op(symbol @ ("\\A" | "\\E" | "\\AA" | "\\EE")) => self.quantified(symbol)?,
            Kind::Word(word) => match word.as_str() {
                "IF" => self.if_then_else()?,
                "CASE" => return self.case(),
                "LET" => self.let_in()?,
                "CHOOSE" => self.choose()?,
                "LAMBDA" => return self.lambda(),
                "WF_" | "SF_" => self.fairness()?,
                "MODULE" => {
                    self.bump();
                    ExprKind::ModuleName(self.identifier()?)
                }
                _ if ops::RESERVED.contains(&word.as_str()) => return self.fail("an expression"),
                _ => return self.name_or_label(Calls::Allowed),
            },
            _ => return self.fail("an expression"),
        };
        Ok(Expr { kind, place })
    }

    fn infix_called_like_a_function(&self, symbol: &'static str) -> bool {
        let infix = ops::infix(ops::canonical(symbol)).is_some();
        infix && self.is_op_at(1, "(")
    }

    fn quantified(&mut self, symbol: &str) -> Parse<ExprKind> {
        self.bump();
        let quantifier = match symbol {
            "\\A" => Quantifier::Forall,
            "\\E" => Quantifier::Exists,
            "\\AA" => Quantifier::TemporalForall,
            _ => Quantifier::TemporalExists,
        };
        let bounds = self.bounds(Sets::Optional)?;
        self.expect_op(":")?;
        let body = self.expr()?;
        Ok(ExprKind::Quantified(quantifier, bounds, boxed(body)))
    }

    fn if_then_else(&mut self) -> Parse<ExprKind> {
        self.bump();
        let condition = self.expr()?;
        self.expect_word("THEN")?;
        let then = self.expr()?;
        self.expect_word("ELSE")?;
        let otherwise = self.expr()?;
        Ok(ExprKind::If(
            boxed(condition),
            boxed(then),
            boxed(otherwise),
        ))
    }

    fn let_in(&mut self) -> Parse<ExprKind> {
        self.bump();
        let mut units = Vec::new();
        while !self.is_word("IN") {
            units.push(self.let_unit()?);
        }
        self.bump();
        let body = self.expr()?;
        Ok(ExprKind::Let(units, boxed(body)))
    }

    fn choose(&mut self) -> Parse<ExprKind> {
        let place = self.bump().place;
        let mut bounds = self.bounds(Sets::Optional)?;
        let one_bound = bounds.len() == 1;
        let binds_one_name = one_bound && bounds[0].names.len() == 1;
        let binds_one_tuple = one_bound && bounds[0].tuple;
        if !binds_one_name && !binds_one_tuple {
            return Err(Problem::at("CHOOSE binds one name or one tuple", place));
        }
        self.expect_op(":")?;
        let body = self.expr()?;
        Ok(ExprKind::Choose(Box::new(bounds.remove(0)), boxed(body)))
    }

    fn fairness(&mut self) -> Parse<ExprKind> {
        let strong = self.is_word("SF_");
        self.bump();
        let subscript = self.subscript()?;
        self.expect_op("(")?;
        let action = self.expr()?;
        self.expect_op(")")?;
        Ok(ExprKind::Fair(strong, boxed(subscript), boxed(action)))
    }

    fn case(&mut self) -> Parse<Expr> {
        let place = self.bump().place;
        let mut arms = Vec::new();
        let mut other = None;
        loop {
            if self.eat_word("OTHER") {
                self.expect_op("->")?;
                other = Some(boxed(self.expr()?));
                break;
            }
            let condition = self.expr()?;
            self.expect_op("->")?;
            let value = self.expr()?;
            arms.push((condition, value));
            if !self.eat_op("[]") {
                break;
            }
        }
        Ok(Expr {
            kind: ExprKind::Case(arms, other),
            place,
        })
    }

    fn name_or_label(&mut self, calls: Calls) -> Parse<Expr> {
        let place = self.place();
        let mut segments = Vec::new();
        loop {
            let name = self.segment_name()?;
            let arguments = if calls == Calls::Allowed && self.is_op("(") {
                self.bump();
                self.comma_list(")")?
            } else {
                Vec::new()
            };
            segments.push(Segment { name, arguments });
            if !self.eat_op("!") {
                break;
            }
        }
        if segments.len() == 1 && self.is_op("::") {
            self.bump();
            let Segment { name, arguments } = segments.remove(0);
            let parameters = arguments
                .into_iter()
                .map(|argument| match argument.kind {
                    ExprKind::Name(mut path) if path.len() == 1 && path[0].arguments.is_empty() => {
                        Ok(path.remove(0).name)
                    }
                    _ => Err(Problem::at(
                        "a label's parameters are names",
                        argument.place,
                    )),
                })
                .collect::<Parse<Vec<_>>>()?;
            let body = self.expr()?;
            return Ok(Expr {
                kind: ExprKind::Label(name, parameters, boxed(body)),
                place,
            });
        }
        Ok(Expr {
            kind: ExprKind::Name(segments),
            place,
        })
    }

    fn segment_name(&mut self) -> Parse<Name> {
        let place = self.place();
        let text = match self.kind() {
            Kind::Word(word) if !ops::RESERVED.contains(&word.as_str()) => word.clone(),
            Kind::Number(number) => number.clone(),
            Kind::Op(symbol @ ("<<" | ">>" | ":" | "@")) => (*symbol).to_owned(),
            Kind::Op("(") => {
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

    fn subscript(&mut self) -> Parse<Expr> {
        let place = self.place();
        if self.is_op("<<") {
            return self.angles();
        }
        if self.eat_op("(") {
            let inner = self.expr()?;
            self.expect_op(")")?;
            return Ok(Expr {
                kind: ExprKind::Parens(boxed(inner)),
                place,
            });
        }
        let mut expr = self.name_or_label(Calls::Forbidden)?;
        while self.is_op("[") || self.at_field_access() {
            if self.eat_op("[") {
                let arguments = self.comma_list("]")?;
                let at = expr.place;
                expr = Expr {
                    kind: ExprKind::Apply(boxed(expr), arguments),
                    place: at,
                };
            } else {
                self.bump();
                let field = self.field_name()?;
                let at = expr.place;
                expr = Expr {
                    kind: ExprKind::Field(boxed(expr), field),
                    place: at,
                };
            }
        }
        Ok(expr)
    }

    fn angles(&mut self) -> Parse<Expr> {
        let place = self.bump().place;
        let mut items = Vec::new();
        if !self.is_op(">>") && !self.is_op(">>_") {
            items.push(self.expr()?);
            while self.eat_op(",") {
                items.push(self.expr()?);
            }
        }
        if self.eat_op(">>_") {
            if items.len() != 1 {
                return Err(Problem::at("`<<A>>_v` holds one action", place));
            }
            let subscript = self.subscript()?;
            return Ok(Expr {
                kind: ExprKind::Angle(boxed(items.remove(0)), boxed(subscript)),
                place,
            });
        }
        self.expect_op(">>")?;
        Ok(Expr {
            kind: ExprKind::Tuple(items),
            place,
        })
    }

    fn braces(&mut self) -> Parse<Expr> {
        let place = self.bump().place;
        if self.eat_op("}") {
            return Ok(Expr {
                kind: ExprKind::SetOf(Vec::new()),
                place,
            });
        }
        if let Some(kind) = self.attempt(|parser| {
            let Some(bound) = parser.one_bound()? else {
                return Ok(None);
            };
            if !parser.eat_op(":") {
                return Ok(None);
            }
            let body = parser.expr()?;
            parser.expect_op("}")?;
            Ok(Some(ExprKind::Filter(Box::new(bound), boxed(body))))
        }) {
            return Ok(Expr { kind, place });
        }
        let first = self.expr()?;
        if self.eat_op(":") {
            let bounds = self.bounds(Sets::Required)?;
            self.expect_op("}")?;
            return Ok(Expr {
                kind: ExprKind::Image(boxed(first), bounds),
                place,
            });
        }
        let mut items = vec![first];
        while self.eat_op(",") {
            items.push(self.expr()?);
        }
        self.expect_op("}")?;
        Ok(Expr {
            kind: ExprKind::SetOf(items),
            place,
        })
    }

    fn one_bound(&mut self) -> Parse<Option<Bound>> {
        let (names, tuple) = if self.is_op("<<") {
            (self.tuple_names()?, true)
        } else if self.is_identifier_at(0) {
            (vec![self.identifier()?], false)
        } else {
            return Ok(None);
        };
        if !self.eat_op("\\in") {
            return Ok(None);
        }
        let set = self.expr()?;
        Ok(Some(Bound {
            names,
            tuple,
            set: Some(set),
        }))
    }

    fn tuple_names(&mut self) -> Parse<Vec<Name>> {
        self.expect_op("<<")?;
        let mut names = vec![self.identifier()?];
        while self.eat_op(",") {
            names.push(self.identifier()?);
        }
        self.expect_op(">>")?;
        Ok(names)
    }

    pub(crate) fn bounds(&mut self, sets: Sets) -> Parse<Vec<Bound>> {
        let mut bounds = Vec::new();
        loop {
            let place = self.place();
            let (names, tuple) = if self.is_op("<<") {
                (self.tuple_names()?, true)
            } else {
                let mut names = vec![self.identifier()?];
                while self.is_op(",") && self.is_identifier_at(1) {
                    self.bump();
                    names.push(self.identifier()?);
                }
                (names, false)
            };
            let set = if self.eat_op("\\in") {
                Some(self.expr()?)
            } else if sets == Sets::Required || tuple {
                return Err(Problem::at("expected `\\in` and a set", place));
            } else {
                None
            };
            bounds.push(Bound { names, tuple, set });
            if !self.eat_op(",") {
                return Ok(bounds);
            }
        }
    }

    fn brackets(&mut self) -> Parse<Expr> {
        let place = self.bump().place;
        let starts_with_field = matches!(self.kind(), Kind::Word(_));
        let record = starts_with_field && self.is_op_at(1, "|->");
        let record_set = starts_with_field && self.is_op_at(1, ":");
        if record || record_set {
            let separator = if record { "|->" } else { ":" };
            let mut fields = Vec::new();
            loop {
                let name = self.field_name()?;
                self.expect_op(separator)?;
                fields.push((name, self.expr()?));
                if !self.eat_op(",") {
                    break;
                }
            }
            self.expect_op("]")?;
            let kind = if record {
                ExprKind::Record(fields)
            } else {
                ExprKind::Records(fields)
            };
            return Ok(Expr { kind, place });
        }
        if let Some(kind) = self.attempt(|parser| {
            let bounds = parser.bounds(Sets::Required)?;
            if !parser.eat_op("|->") {
                return Ok(None);
            }
            let body = parser.expr()?;
            parser.expect_op("]")?;
            Ok(Some(ExprKind::Function(bounds, boxed(body))))
        }) {
            return Ok(Expr { kind, place });
        }
        let first = self.expr()?;
        if self.eat_op("->") {
            let range = self.expr()?;
            self.expect_op("]")?;
            return Ok(Expr {
                kind: ExprKind::Functions(boxed(first), boxed(range)),
                place,
            });
        }
        if self.eat_word("EXCEPT") {
            let mut changes = Vec::new();
            loop {
                changes.push(self.change()?);
                if !self.eat_op(",") {
                    break;
                }
            }
            self.expect_op("]")?;
            return Ok(Expr {
                kind: ExprKind::Except(boxed(first), changes),
                place,
            });
        }
        if self.eat_op("]_") {
            let subscript = self.subscript()?;
            return Ok(Expr {
                kind: ExprKind::Square(boxed(first), boxed(subscript)),
                place,
            });
        }
        self.fail("`->`, `EXCEPT` or `]_`")
    }

    fn change(&mut self) -> Parse<Change> {
        self.expect_op("!")?;
        let mut path = Vec::new();
        loop {
            if self.eat_op(".") {
                path.push(Selector::Field(self.field_name()?));
            } else if self.eat_op("[") {
                path.push(Selector::Index(self.comma_list("]")?));
            } else {
                break;
            }
        }
        if path.is_empty() {
            return self.fail("`.` or `[` after `!`");
        }
        self.expect_op("=")?;
        let value = self.expr()?;
        Ok(Change { path, value })
    }
}
