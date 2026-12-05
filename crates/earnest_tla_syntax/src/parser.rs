mod expr;
mod proof;
mod unit;

use crate::lexer::{Kind, Token};
use crate::{Name, Place, Problem};

pub(crate) type Parse<T> = Result<T, Problem>;

static FENCED: Kind = Kind::End;

/// How deep expressions may nest, so that a parse never runs out of stack on a thread of 2 MiB.
pub const MOST_NESTING: usize = 200;

pub(crate) struct Parser {
    tokens: Vec<Token>,
    at: usize,
    fences: Vec<usize>,
    depth: usize,
}

impl Parser {
    pub(crate) fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            at: 0,
            fences: Vec::new(),
            depth: 0,
        }
    }

    fn token(&self, ahead: usize) -> &Token {
        let last = self.tokens.len() - 1;
        let wanted = self.at + ahead;
        if wanted > last {
            return &self.tokens[last];
        }
        &self.tokens[wanted]
    }

    fn fenced(&self, token: &Token) -> bool {
        self.fences
            .last()
            .is_some_and(|fence| token.place.column <= *fence)
    }

    fn kind(&self) -> &Kind {
        self.kind_at(0)
    }

    fn kind_at(&self, ahead: usize) -> &Kind {
        let token = self.token(ahead);
        if self.fenced(token) {
            &FENCED
        } else {
            &token.kind
        }
    }

    fn raw(&self) -> &Token {
        self.token(0)
    }

    fn place(&self) -> Place {
        self.token(0).place
    }

    fn bump(&mut self) -> Token {
        let token = self.token(0).clone();
        if self.at < self.tokens.len() - 1 {
            self.at += 1;
        }
        token
    }

    fn is_op(&self, symbol: &str) -> bool {
        self.is_op_at(0, symbol)
    }

    fn is_op_at(&self, ahead: usize, symbol: &str) -> bool {
        matches!(self.kind_at(ahead), Kind::Op(found) if *found == symbol)
    }

    fn is_word(&self, word: &str) -> bool {
        self.is_word_at(0, word)
    }

    fn is_word_at(&self, ahead: usize, word: &str) -> bool {
        matches!(self.kind_at(ahead), Kind::Word(found) if found == word)
    }

    fn eat_op(&mut self, symbol: &str) -> bool {
        let found = self.is_op(symbol);
        if found {
            self.bump();
        }
        found
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let found = self.is_word(word);
        if found {
            self.bump();
        }
        found
    }

    fn expect_op(&mut self, symbol: &str) -> Parse<()> {
        if self.eat_op(symbol) {
            Ok(())
        } else {
            self.fail(&format!("`{symbol}`"))
        }
    }

    fn expect_word(&mut self, word: &str) -> Parse<()> {
        if self.eat_word(word) {
            Ok(())
        } else {
            self.fail(&format!("`{word}`"))
        }
    }

    fn fail<T>(&self, wanted: &str) -> Parse<T> {
        let found = match self.kind() {
            Kind::Word(word) => format!("`{word}`"),
            Kind::Number(number) => format!("the number `{number}`"),
            Kind::Text(_) => "a string".to_owned(),
            Kind::Op(symbol) => format!("`{symbol}`"),
            Kind::Step(_) => "a proof step".to_owned(),
            Kind::Dashes => "a line of dashes".to_owned(),
            Kind::ModuleEnd => "the end of the module".to_owned(),
            Kind::Bad(why) => return Err(Problem::at(why.clone(), self.place())),
            Kind::End => "the end of the expression".to_owned(),
        };
        Err(Problem::at(
            format!("expected {wanted}, found {found}"),
            self.place(),
        ))
    }

    fn identifier(&mut self) -> Parse<Name> {
        match self.kind() {
            Kind::Word(word) if !crate::ops::RESERVED.contains(&word.as_str()) => {
                let text = word.clone();
                let place = self.bump().place;
                Ok(Name { text, place })
            }
            _ => self.fail("an identifier"),
        }
    }

    fn is_identifier_at(&self, ahead: usize) -> bool {
        matches!(self.kind_at(ahead), Kind::Word(word) if !crate::ops::RESERVED.contains(&word.as_str()))
    }

    fn attempt<T>(&mut self, parse: impl FnOnce(&mut Self) -> Parse<Option<T>>) -> Option<T> {
        let at = self.at;
        let fences = self.fences.len();
        if let Ok(Some(found)) = parse(self) {
            return Some(found);
        }
        self.at = at;
        self.fences.truncate(fences);
        None
    }

    fn operator_symbol_at(&self, ahead: usize) -> Option<&'static str> {
        match self.kind_at(ahead) {
            Kind::Op(symbol) => {
                let symbol = crate::ops::canonical(symbol);
                let infix = crate::ops::infix(symbol).is_some();
                let prefix = crate::ops::prefix(symbol).is_some() || symbol == "-.";
                let postfix = crate::ops::POSTFIX.contains(&symbol);
                if infix || prefix || postfix {
                    Some(symbol)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}
