use super::expression::Sets;
use super::{Parse, Parser};
use crate::lexer::Kind;
use crate::{
    Assumed, Declared, Expression, ExpressionKind, Level, Name, Problem, Proof, ProofStep, Segment,
    Statement, StepBody, Usage,
};

const LEVEL_WORDS: &[&str] = &["CONSTANT", "VARIABLE", "STATE", "ACTION", "TEMPORAL"];

impl Parser {
    pub(crate) fn statement(&mut self) -> Parse<Statement> {
        if !self.is_word("ASSUME") {
            return Ok(Statement::Formula(self.expression()?));
        }
        self.bump();
        let mut assumptions = Vec::new();
        loop {
            assumptions.push(self.assumed()?);
            if !self.eat_operator(",") {
                break;
            }
        }
        self.expect_word("PROVE")?;
        let goal = self.expression()?;
        Ok(Statement::AssumeProve {
            assumptions,
            goal: Box::new(goal),
        })
    }

    fn assumed(&mut self) -> Parse<Assumed> {
        let level_word = LEVEL_WORDS.iter().any(|word| self.is_word(word));
        if self.is_word("NEW") || level_word {
            if self.eat_word("NEW") {
                for word in LEVEL_WORDS {
                    if self.eat_word(word) {
                        break;
                    }
                }
            } else {
                self.bump();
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
            let set = if self.eat_operator("\\in") {
                Some(self.expression()?)
            } else {
                None
            };
            return Ok(Assumed::New {
                declared: Declared { name, arity },
                set,
            });
        }
        if self.is_word("ASSUME") {
            return Ok(Assumed::Statement(self.statement()?));
        }
        if self.is_definition_start() {
            return Ok(Assumed::Definition(self.definition()?));
        }
        if self.is_identifier_at(0) && self.is_operator_at(1, "::") && self.is_word_at(2, "ASSUME")
        {
            self.bump();
            self.bump();
            return Ok(Assumed::Statement(self.statement()?));
        }
        Ok(Assumed::Statement(Statement::Formula(self.expression()?)))
    }

    pub(crate) fn proof_after(&mut self, parent: usize) -> Parse<Option<Proof>> {
        let explicit = self.eat_word("PROOF");
        if self.eat_word("OBVIOUS") {
            return Ok(Some(Proof::Obvious));
        }
        if self.eat_word("OMITTED") {
            return Ok(Some(Proof::Omitted));
        }
        if self.is_word("BY") {
            return Ok(Some(Proof::By(self.usage()?)));
        }
        let starts_steps = match self.kind() {
            Kind::Step(step) => match step.level {
                Level::Number(number) => number > parent,
                Level::Deeper => true,
                Level::Same => explicit,
            },
            _ => false,
        };
        if !starts_steps {
            if explicit {
                return self.fail("a proof after `PROOF`");
            }
            return Ok(None);
        }
        let level = match self.kind() {
            Kind::Step(step) => match step.level {
                Level::Number(number) => number,
                Level::Deeper | Level::Same => parent + 1,
            },
            _ => parent + 1,
        };
        let mut steps = Vec::new();
        loop {
            let step = self.step(level)?;
            let done = step.body == StepBody::Qed;
            steps.push(step);
            if done {
                return Ok(Some(Proof::Steps(steps)));
            }
        }
    }

    fn step(&mut self, level: usize) -> Parse<ProofStep> {
        let place = self.place();
        let Kind::Step(token) = self.kind().clone() else {
            return self.fail("a proof step");
        };
        match token.level {
            Level::Number(number) if number != level => {
                return Err(Problem::at(
                    format!("a step of level {number} where level {level} continues"),
                    place,
                ));
            }
            _ => {}
        }
        self.bump();
        let body = self.step_body()?;
        let proof = if matches!(
            body,
            StepBody::Assert(_)
                | StepBody::Suffices(_)
                | StepBody::Case(_)
                | StepBody::Pick { .. }
                | StepBody::Qed
        ) {
            self.proof_after(level)?
        } else {
            None
        };
        Ok(ProofStep {
            level: token.level,
            name: token.name,
            body,
            proof,
            place,
        })
    }

    fn step_body(&mut self) -> Parse<StepBody> {
        let Kind::Word(word) = self.kind().clone() else {
            return Ok(StepBody::Assert(self.statement()?));
        };
        let body = match word.as_str() {
            "QED" => {
                self.bump();
                StepBody::Qed
            }
            "SUFFICES" => {
                self.bump();
                StepBody::Suffices(self.statement()?)
            }
            "CASE" => {
                self.bump();
                StepBody::Case(self.expression()?)
            }
            "PICK" => {
                self.bump();
                let bounds = self.bounds(Sets::Optional)?;
                self.expect_operator(":")?;
                StepBody::Pick {
                    bounds,
                    body: self.expression()?,
                }
            }
            "HAVE" => {
                self.bump();
                StepBody::Have(self.expression()?)
            }
            "TAKE" => {
                self.bump();
                StepBody::Take(self.bounds(Sets::Optional)?)
            }
            "WITNESS" => {
                self.bump();
                let mut witnesses = vec![self.expression()?];
                while self.eat_operator(",") {
                    witnesses.push(self.expression()?);
                }
                StepBody::Witness(witnesses)
            }
            "USE" | "HIDE" => StepBody::Use(self.usage()?),
            "INSTANCE" => StepBody::Instance(self.instance()?),
            "DEFINE" => {
                self.bump();
                let mut definitions = vec![self.definition()?];
                while self.is_definition_start() {
                    definitions.push(self.definition()?);
                }
                StepBody::Define(definitions)
            }
            _ if self.is_definition_start() => {
                let mut definitions = vec![self.definition()?];
                while self.is_definition_start() {
                    definitions.push(self.definition()?);
                }
                StepBody::Define(definitions)
            }
            _ => StepBody::Assert(self.statement()?),
        };
        Ok(body)
    }

    pub(crate) fn usage(&mut self) -> Parse<Usage> {
        let mut usage = Usage {
            hide: matches!(self.bump().kind, Kind::Word(keyword) if keyword == "HIDE"),
            only: self.eat_word("ONLY"),
            ..Usage::default()
        };
        let at_definitions = self.is_word("DEF") || self.is_word("DEFS");
        if !at_definitions && self.starts_fact() {
            usage.facts.push(self.fact()?);
            while self.eat_operator(",") {
                usage.facts.push(self.fact()?);
            }
        }
        if self.eat_word("DEF") || self.eat_word("DEFS") {
            usage.definitions.push(self.definition_name()?);
            while self.eat_operator(",") {
                usage.definitions.push(self.definition_name()?);
            }
        }
        Ok(usage)
    }

    fn starts_fact(&self) -> bool {
        match self.kind() {
            Kind::Word(word) => {
                let keyword = crate::operators::RESERVED.contains(&word.as_str());
                word == "MODULE" || !keyword || is_expression_word(word)
            }
            Kind::Number(_) | Kind::Text(_) | Kind::Step(_) => true,
            Kind::Operator(symbol) => !matches!(*symbol, ")" | "]" | "}" | "," | "==" | ">>"),
            Kind::Dashes | Kind::ModuleEnd | Kind::Bad(_) | Kind::End => false,
        }
    }

    fn fact(&mut self) -> Parse<Expression> {
        if self.is_word("MODULE") {
            let place = self.bump().place;
            return Ok(Expression {
                kind: ExpressionKind::ModuleName(self.identifier()?),
                place,
            });
        }
        self.expression()
    }

    fn definition_name(&mut self) -> Parse<Expression> {
        let place = self.place();
        if self.is_word("MODULE") {
            return self.fact();
        }
        if let Some(symbol) = self.operator_symbol_at(0)
            && !self.is_identifier_at(0)
        {
            self.bump();
            return Ok(Expression {
                kind: ExpressionKind::Name(vec![Segment {
                    name: Name {
                        text: symbol.to_owned(),
                        place,
                    },
                    arguments: Vec::new(),
                }]),
                place,
            });
        }
        self.expression()
    }
}

fn is_expression_word(word: &str) -> bool {
    matches!(
        word,
        "IF" | "CASE"
            | "LET"
            | "CHOOSE"
            | "LAMBDA"
            | "WF_"
            | "SF_"
            | "DOMAIN"
            | "ENABLED"
            | "UNCHANGED"
            | "SUBSET"
            | "UNION"
    )
}
