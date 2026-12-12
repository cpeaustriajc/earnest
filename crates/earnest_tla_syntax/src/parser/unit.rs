use super::expression::{ArgumentContext, Sets};
use super::{Parse, Parser};
use crate::lexer::Kind;
use crate::{
    Assumption, Declared, Defined, Definition, Instance, Module, Name, Problem, Theorem, Unit,
};

const THEOREMS: &[&str] = &["THEOREM", "LEMMA", "PROPOSITION", "COROLLARY"];
const ASSUMPTIONS: &[&str] = &["ASSUME", "ASSUMPTION", "AXIOM"];

impl Parser {
    pub(crate) fn modules(&mut self) -> Parse<Vec<Module>> {
        let mut modules = vec![self.module()?];
        while !matches!(self.kind(), Kind::End) {
            modules.push(self.module()?);
        }
        Ok(modules)
    }

    fn module(&mut self) -> Parse<Module> {
        if !matches!(self.kind(), Kind::Dashes) {
            return self.fail("`---- MODULE`");
        }
        self.bump();
        self.expect_word("MODULE")?;
        let name = self.identifier()?;
        if !matches!(self.kind(), Kind::Dashes) {
            return self.fail("a line of dashes after the module's name");
        }
        self.bump();
        let mut extends = Vec::new();
        if self.eat_word("EXTENDS") {
            extends.push(self.identifier()?);
            while self.eat_operator(",") {
                extends.push(self.identifier()?);
            }
        }
        let span_start = self.spans.len();
        let fairness_start = self.fairness_ends.len();
        let disjunct_start = self.disjunct_ends.len();
        let mut units = Vec::new();
        loop {
            match self.kind() {
                Kind::ModuleEnd => {
                    self.bump();
                    return Ok(Module {
                        name,
                        extends,
                        units,
                        spans: self.spans.split_off(span_start).into_iter().collect(),
                        fairness_ends: self
                            .fairness_ends
                            .split_off(fairness_start)
                            .into_iter()
                            .collect(),
                        disjunct_ends: self
                            .disjunct_ends
                            .split_off(disjunct_start)
                            .into_iter()
                            .rev()
                            .collect(),
                    });
                }
                Kind::Dashes if self.is_word_at(1, "MODULE") => {
                    units.push(Unit::Module(self.module()?));
                }
                Kind::Dashes => {
                    self.bump();
                }
                _ => units.extend(self.unit()?),
            }
        }
    }

    fn unit(&mut self) -> Parse<Vec<Unit>> {
        let local = self.eat_word("LOCAL");
        let Kind::Word(word) = self.kind().clone() else {
            let definition = self.definition()?;
            return Ok(vec![Unit::Definition(Definition {
                local,
                ..definition
            })]);
        };
        let keyword = crate::operators::RESERVED.contains(&word.as_str());
        let local_allowed = word == "INSTANCE" || !keyword;
        if local && !local_allowed {
            return self.fail("a definition or an instance after `LOCAL`");
        }
        let unit = match word.as_str() {
            "VARIABLE" | "VARIABLES" => {
                self.bump();
                let mut names = vec![self.identifier()?];
                while self.eat_operator(",") {
                    names.push(self.identifier()?);
                }
                Unit::Variables(names)
            }
            "CONSTANT" | "CONSTANTS" => {
                self.bump();
                Unit::Constants(self.declarations()?)
            }
            "RECURSIVE" => {
                self.bump();
                Unit::Recursive(self.declarations()?)
            }
            "INSTANCE" => Unit::Instance(Instance {
                local,
                ..self.instance()?
            }),
            "USE" | "HIDE" => Unit::Use(self.usage()?),
            _ if ASSUMPTIONS.contains(&word.as_str()) => {
                self.bump();
                let name = self.name_before_definition()?;
                let body = self.expression()?;
                Unit::Assume(Assumption {
                    name,
                    body,
                    axiom: word == "AXIOM",
                })
            }
            _ if THEOREMS.contains(&word.as_str()) => {
                self.bump();
                let name = self.name_before_definition()?;
                let body = self.statement()?;
                let proof = self.proof_after(0)?;
                Unit::Theorem(Theorem { name, body, proof })
            }
            _ => {
                let definition = self.definition()?;
                Unit::Definition(Definition {
                    local,
                    ..definition
                })
            }
        };
        Ok(vec![unit])
    }

    fn name_before_definition(&mut self) -> Parse<Option<crate::Name>> {
        if self.is_identifier_at(0) && self.is_operator_at(1, "==") {
            let name = self.identifier()?;
            self.bump();
            return Ok(Some(name));
        }
        Ok(None)
    }

    pub(crate) fn let_unit(&mut self) -> Parse<Unit> {
        if self.eat_word("RECURSIVE") {
            return Ok(Unit::Recursive(self.declarations()?));
        }
        Ok(Unit::Definition(self.definition()?))
    }

    pub(crate) fn is_definition_start(&self) -> bool {
        let at_name = self.is_identifier_at(0);
        if at_name {
            if self.is_operator_at(1, "==") {
                return true;
            }
            for (open, close) in [("(", ")"), ("[", "]")] {
                if self.is_operator_at(1, open) {
                    return self.closing_then_defines(1, open, close);
                }
            }
            let operator_next = self.operator_symbol_at(1).is_some();
            let postfix_definition = operator_next && self.is_operator_at(2, "==");
            let infix_definition =
                operator_next && self.is_identifier_at(2) && self.is_operator_at(3, "==");
            if postfix_definition || infix_definition {
                return true;
            }
        }
        let operator_first = self.operator_symbol_at(0).is_some();
        operator_first && self.is_identifier_at(1) && self.is_operator_at(2, "==")
    }

    fn closing_then_defines(&self, start: usize, open: &str, close: &str) -> bool {
        let mut depth = 0_usize;
        let mut ahead = start;
        loop {
            match self.kind_at(ahead) {
                Kind::Operator(symbol) if *symbol == open => depth += 1,
                Kind::Operator(symbol) if *symbol == close => {
                    depth -= 1;
                    if depth == 0 {
                        return self.is_operator_at(ahead + 1, "==");
                    }
                }
                Kind::End | Kind::ModuleEnd | Kind::Dashes => return false,
                _ => {}
            }
            ahead += 1;
        }
    }

    pub(crate) fn definition(&mut self) -> Parse<Definition> {
        let place = self.place();
        let (name, parameters) = if self.is_identifier_at(0) {
            if self.is_identifier_at(2)
                && self.is_operator_at(3, "==")
                && let Some(symbol) = self.operator_symbol_at(1)
            {
                let left = self.identifier()?;
                let at = self.bump().place;
                let right = self.identifier()?;
                (
                    Name {
                        text: symbol.to_owned(),
                        place: at,
                    },
                    vec![plain(left), plain(right)],
                )
            } else if self.is_operator_at(2, "==")
                && let Some(symbol) = self.operator_symbol_at(1)
            {
                let operand = self.identifier()?;
                let at = self.bump().place;
                (
                    Name {
                        text: symbol.to_owned(),
                        place: at,
                    },
                    vec![plain(operand)],
                )
            } else {
                let name = self.identifier()?;
                if self.eat_operator("[") {
                    let bounds = self.bounds(Sets::Required)?;
                    self.expect_operator("]")?;
                    self.expect_operator("==")?;
                    let body = self.expression()?;
                    return Ok(Definition {
                        local: false,
                        name,
                        body: Defined::Function { bounds, body },
                    });
                }
                let mut parameters = Vec::new();
                if self.eat_operator("(") {
                    parameters.push(self.declared()?);
                    while self.eat_operator(",") {
                        parameters.push(self.declared()?);
                    }
                    self.expect_operator(")")?;
                }
                (name, parameters)
            }
        } else if let Some(symbol) = self.operator_symbol_at(0) {
            let at = self.bump().place;
            let operand = self.identifier()?;
            let text = if symbol == "-" { "-." } else { symbol };
            (
                Name {
                    text: text.to_owned(),
                    place: at,
                },
                vec![plain(operand)],
            )
        } else {
            return self.fail("a definition");
        };
        if !self.eat_operator("==") {
            return Err(Problem::at(
                format!("expected `==` in the definition of `{}`", name.text),
                place,
            ));
        }
        if self.is_word("INSTANCE") {
            let instance = self.instance()?;
            return Ok(Definition {
                local: false,
                name,
                body: Defined::Instance {
                    parameters,
                    instance,
                },
            });
        }
        let body = self.expression()?;
        Ok(Definition {
            local: false,
            name,
            body: Defined::Operator { parameters, body },
        })
    }

    pub(super) fn ends_substitution(&mut self) -> bool {
        self.at += 1;
        let boundary = match self.kind() {
            Kind::ModuleEnd | Kind::End | Kind::Dashes | Kind::Step(_) => true,
            Kind::Word(word)
                if ASSUMPTIONS.contains(&word.as_str()) || THEOREMS.contains(&word.as_str()) =>
            {
                true
            }
            Kind::Word(word)
                if matches!(
                    word.as_str(),
                    "IN" | "LOCAL"
                        | "VARIABLE"
                        | "VARIABLES"
                        | "CONSTANT"
                        | "CONSTANTS"
                        | "RECURSIVE"
                        | "INSTANCE"
                        | "USE"
                        | "HIDE"
                ) =>
            {
                true
            }
            _ => self.is_definition_start(),
        };
        self.at -= 1;
        boundary
    }

    pub(crate) fn instance(&mut self) -> Parse<Instance> {
        self.expect_word("INSTANCE")?;
        let module = self.identifier()?;
        let mut substitutions = Vec::new();
        if self.eat_word("WITH") {
            loop {
                let place = self.place();
                let name = match self.operator_symbol_at(0) {
                    Some(symbol) if !self.is_identifier_at(0) => {
                        self.bump();
                        Name {
                            text: symbol.to_owned(),
                            place,
                        }
                    }
                    _ => self.identifier()?,
                };
                self.expect_operator("<-")?;
                let value = self.argument(ArgumentContext::Substitution)?;
                substitutions.push((name, value));
                if !self.eat_operator(",") {
                    break;
                }
            }
        }
        Ok(Instance {
            local: false,
            module,
            substitutions,
        })
    }

    pub(crate) fn declarations(&mut self) -> Parse<Vec<Declared>> {
        let mut declared = vec![self.declared()?];
        while self.eat_operator(",") {
            declared.push(self.declared()?);
        }
        Ok(declared)
    }

    fn declared(&mut self) -> Parse<Declared> {
        if self.is_operator("_") {
            self.bump();
            let place = self.place();
            let Some(symbol) = self.operator_symbol_at(0) else {
                return self.fail("an operator after `_`");
            };
            self.bump();
            let arity = if self.eat_operator("_") { 2 } else { 1 };
            return Ok(Declared {
                name: Name {
                    text: symbol.to_owned(),
                    place,
                },
                arity,
            });
        }
        if let Some(symbol) = self.operator_symbol_at(0)
            && self.is_operator_at(1, "_")
        {
            let place = self.bump().place;
            self.bump();
            let text = if symbol == "-" { "-." } else { symbol };
            return Ok(Declared {
                name: Name {
                    text: text.to_owned(),
                    place,
                },
                arity: 1,
            });
        }
        let name = self.identifier()?;
        let mut arity = 0;
        if self.eat_operator("(") {
            loop {
                self.expect_operator("_")?;
                arity += 1;
                if !self.eat_operator(",") {
                    break;
                }
            }
            self.expect_operator(")")?;
        }
        Ok(Declared { name, arity })
    }
}

fn plain(name: Name) -> Declared {
    Declared { name, arity: 0 }
}
