use crate::lexer::{Kind, Token, config_tokens};
use crate::{Place, Problem};

const KEYWORDS: &[&str] = &[
    "CONSTANT",
    "CONSTANTS",
    "CONSTRAINT",
    "CONSTRAINTS",
    "ACTION_CONSTRAINT",
    "ACTION_CONSTRAINTS",
    "INVARIANT",
    "INVARIANTS",
    "INIT",
    "NEXT",
    "VIEW",
    "SYMMETRY",
    "SPECIFICATION",
    "PROPERTY",
    "PROPERTIES",
    "ALIAS",
    "POSTCONDITION",
    "POSTCONDITIONS",
    "_PERIODIC",
    "_RL_REWARD",
    "_POSSIBLE",
    "CHECK_DEADLOCK",
];

/// What a TLC configuration file (`.cfg`) says, read as TLC 1.8.0 reads it.
///
/// Names are kept as TLC keeps them: as the text of one token each. A list such as
/// `INVARIANT` takes every token up to the next keyword, so `INVARIANT A, B` lists `A`, `,` and
/// `B`, as TLC does; whether each names a definition is checked against the module later.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Config {
    /// `INIT`.
    pub init: Option<String>,
    /// `NEXT`.
    pub next: Option<String>,
    /// `SPECIFICATION`.
    pub specification: Option<String>,
    /// `VIEW`.
    pub view: Option<String>,
    /// `SYMMETRY`.
    pub symmetry: Option<String>,
    /// `ALIAS`.
    pub alias: Option<String>,
    /// `_PERIODIC`.
    pub periodic: Option<String>,
    /// `_RL_REWARD`.
    pub reward: Option<String>,
    /// `CHECK_DEADLOCK TRUE` or `FALSE`; TLC checks for deadlock when it is not written.
    pub check_deadlock: Option<bool>,
    /// Each `name = value` and `F(a, b) = value` of a `CONSTANT` section, in order.
    pub constants: Vec<Constant>,
    /// Each `name <- definition` of a `CONSTANT` section, in order.
    pub overrides: Vec<Override>,
    /// `INVARIANT` and `INVARIANTS`.
    pub invariants: Vec<String>,
    /// `PROPERTY` and `PROPERTIES`.
    pub properties: Vec<String>,
    /// `CONSTRAINT` and `CONSTRAINTS`.
    pub constraints: Vec<String>,
    /// `ACTION_CONSTRAINT` and `ACTION_CONSTRAINTS`.
    pub action_constraints: Vec<String>,
    /// `POSTCONDITION` and `POSTCONDITIONS`.
    pub postconditions: Vec<String>,
    /// `_POSSIBLE`.
    pub possible: Vec<String>,
}

/// `name = value`, `F(a, b) = value` or `name = [Module] value`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constant {
    /// The constant, with `!` between the parts of a name such as `M!N`.
    pub name: String,
    /// The arguments of `F(a, b)`, empty for a plain constant.
    pub arguments: Vec<ConfigValue>,
    /// Its value.
    pub value: ConfigValue,
    /// The module named in `[Module]`, when the value is for that module only.
    pub module: Option<String>,
    /// Where the line starts.
    pub place: Place,
}

/// `name <- definition` or `name <- [Module] definition`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Override {
    /// The constant or operator replaced.
    pub name: String,
    /// The definition that replaces it.
    pub with: String,
    /// The module named in `[Module]`, when the replacement is for that module only.
    pub module: Option<String>,
    /// Where the line starts.
    pub place: Place,
}

/// A value written in a configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfigValue {
    /// A number, which TLC holds in 32 bits.
    Integer(i32),
    /// A string.
    Text(String),
    /// `TRUE` or `FALSE`.
    Bool(bool),
    /// `{a, b}`, in the order written.
    Set(Vec<ConfigValue>),
    /// Any other token: a model value, equal only to itself.
    Model(String),
}

/// Reads a TLC configuration file.
///
/// # Errors
///
/// Gives a [`Problem`] where TLC refuses the file: text that is not a TLA+ token, a token where
/// a keyword must start a section, `INIT`, `NEXT`, `SPECIFICATION`, `VIEW`, `SYMMETRY`, `ALIAS`
/// or `CHECK_DEADLOCK` written twice or with nothing after it, a constant with neither `=` nor
/// `<-`, a number outside 32 bits, a string with an escape, or a set that is not closed.
pub fn parse_config(text: &str) -> Result<Config, Problem> {
    let mut reader = Reader {
        tokens: config_tokens(text),
        at: 0,
    };
    let mut config = Config::default();
    while !reader.at_end() {
        reader.section(&mut config)?;
    }
    Ok(config)
}

struct Reader {
    tokens: Vec<Token>,
    at: usize,
}

impl Reader {
    fn token(&self) -> &Token {
        let last = self.tokens.len() - 1;
        if self.at > last {
            return &self.tokens[last];
        }
        &self.tokens[self.at]
    }

    fn at_end(&self) -> bool {
        matches!(self.token().kind, Kind::End)
    }

    fn image(&self) -> Result<String, Problem> {
        let token = self.token();
        Ok(match &token.kind {
            Kind::Word(word) => word.clone(),
            Kind::Number(number) => number.clone(),
            Kind::Text(text) => format!("\"{text}\""),
            Kind::Operator(symbol) => (*symbol).to_owned(),
            Kind::Step(_) => "<step>".to_owned(),
            Kind::Dashes => "----".to_owned(),
            Kind::ModuleEnd => "====".to_owned(),
            Kind::Bad(why) => return Err(Problem::at(why.clone(), token.place)),
            Kind::End => String::new(),
        })
    }

    fn next(&mut self) -> Result<String, Problem> {
        self.at += 1;
        self.image()
    }

    fn is_keyword(&self) -> Result<bool, Problem> {
        Ok(!self.at_end() && KEYWORDS.contains(&self.image()?.as_str()))
    }

    fn one_name(&mut self, keyword: &str, slot: &mut Option<String>) -> Result<(), Problem> {
        let place = self.token().place;
        let name = self.next()?;
        if self.at_end() {
            return Err(Problem::at(format!("`{keyword}` names nothing"), place));
        }
        if slot.replace(name).is_some() {
            return Err(Problem::at(format!("`{keyword}` is written twice"), place));
        }
        self.next()?;
        Ok(())
    }

    fn names(&mut self, list: &mut Vec<String>) -> Result<(), Problem> {
        loop {
            let name = self.next()?;
            if self.at_end() || self.is_keyword()? {
                return Ok(());
            }
            list.push(name);
        }
    }

    fn section(&mut self, config: &mut Config) -> Result<(), Problem> {
        let place = self.token().place;
        let keyword = self.image()?;
        match keyword.as_str() {
            "INIT" => self.one_name("INIT", &mut config.init),
            "NEXT" => self.one_name("NEXT", &mut config.next),
            "SPECIFICATION" => self.one_name("SPECIFICATION", &mut config.specification),
            "VIEW" => self.one_name("VIEW", &mut config.view),
            "SYMMETRY" => self.one_name("SYMMETRY", &mut config.symmetry),
            "ALIAS" => self.one_name("ALIAS", &mut config.alias),
            "_PERIODIC" => self.one_name("_PERIODIC", &mut config.periodic),
            "_RL_REWARD" => self.one_name("_RL_REWARD", &mut config.reward),
            "INVARIANT" | "INVARIANTS" => self.names(&mut config.invariants),
            "PROPERTY" | "PROPERTIES" => self.names(&mut config.properties),
            "CONSTRAINT" | "CONSTRAINTS" => self.names(&mut config.constraints),
            "ACTION_CONSTRAINT" | "ACTION_CONSTRAINTS" => {
                self.names(&mut config.action_constraints)
            }
            "POSTCONDITION" | "POSTCONDITIONS" => self.names(&mut config.postconditions),
            "_POSSIBLE" => self.names(&mut config.possible),
            "CHECK_DEADLOCK" => {
                let value = match self.next()?.as_str() {
                    _ if self.at_end() => {
                        return Err(Problem::at("`CHECK_DEADLOCK` names nothing", place));
                    }
                    "TRUE" => true,
                    "FALSE" => false,
                    _ => {
                        return Err(Problem::at(
                            "`CHECK_DEADLOCK` takes `TRUE` or `FALSE`",
                            self.token().place,
                        ));
                    }
                };
                if config.check_deadlock.replace(value).is_some() {
                    return Err(Problem::at("`CHECK_DEADLOCK` is written twice", place));
                }
                self.next()?;
                Ok(())
            }
            "CONSTANT" | "CONSTANTS" => self.constants(config),
            _ => Err(Problem::at(
                format!("expected a keyword, found `{keyword}`"),
                place,
            )),
        }
    }

    fn constants(&mut self, config: &mut Config) -> Result<(), Problem> {
        loop {
            let mut name = self.next()?;
            let place = self.token().place;
            if self.at_end() || self.is_keyword()? {
                return Ok(());
            }
            let mut found = self.next()?;
            while found == "!" {
                let part = self.next()?;
                name = format!("{name}!{part}");
                found = self.next()?;
            }
            if found == "<-" {
                let mut with = self.next()?;
                let mut module = None;
                if with == "[" {
                    module = Some(self.next()?);
                    if self.at_end() {
                        return Err(Problem::at("`<-[` names no module", self.token().place));
                    }
                    if self.next()? != "]" {
                        return Err(Problem::at("expected `]`", self.token().place));
                    }
                    with = self.next()?;
                }
                if self.at_end() {
                    return Err(Problem::at("`<-` names nothing", self.token().place));
                }
                config.overrides.push(Override {
                    name,
                    with,
                    module,
                    place,
                });
                continue;
            }
            let mut arguments = Vec::new();
            if found == "(" {
                loop {
                    self.at += 1;
                    arguments.push(self.value()?);
                    found = self.next()?;
                    if found != "," {
                        break;
                    }
                }
                if found != ")" {
                    return Err(Problem::at("expected `)`", self.token().place));
                }
                found = self.next()?;
            }
            if found != "=" {
                return Err(Problem::at("expected `=` or `<-`", self.token().place));
            }
            let mut module = None;
            if self.next()? == "[" {
                module = Some(self.next()?);
                if self.at_end() {
                    return Err(Problem::at("`=[` names no module", self.token().place));
                }
                if self.next()? != "]" {
                    return Err(Problem::at("expected `]`", self.token().place));
                }
                self.at += 1;
            }
            let value = self.value()?;
            config.constants.push(Constant {
                name,
                arguments,
                value,
                module,
                place,
            });
        }
    }

    fn value(&mut self) -> Result<ConfigValue, Problem> {
        let place = self.token().place;
        match &self.token().kind {
            Kind::Number(number) if number.contains('.') => Ok(ConfigValue::Model(number.clone())),
            Kind::Number(number) => number
                .parse::<i32>()
                .map(ConfigValue::Integer)
                .map_err(|_| Problem::at(format!("`{number}` is not a number TLC holds"), place)),
            Kind::Text(text) => Ok(ConfigValue::Text(text.clone())),
            Kind::Word(word) if word == "TRUE" => Ok(ConfigValue::Bool(true)),
            Kind::Word(word) if word == "FALSE" => Ok(ConfigValue::Bool(false)),
            Kind::Operator("{") => {
                let mut items = Vec::new();
                if self.next()? != "}" {
                    loop {
                        items.push(self.value()?);
                        if self.next()? != "," {
                            break;
                        }
                        self.at += 1;
                    }
                    if self.image()? != "}" {
                        return Err(Problem::at("expected `}`", self.token().place));
                    }
                }
                Ok(ConfigValue::Set(items))
            }
            Kind::End => Err(Problem::at("expected a value", place)),
            _ => Ok(ConfigValue::Model(self.image()?)),
        }
    }
}
