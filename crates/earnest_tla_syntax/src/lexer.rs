use crate::Place;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Word(String),
    Number(String),
    Text(String),
    Operator(&'static str),
    Step(Step),
    Dashes,
    ModuleEnd,
    Bad(String),
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub(crate) level: crate::Level,
    pub(crate) name: String,
    pub(crate) dot: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub(crate) kind: Kind,
    pub(crate) place: Place,
    pub(crate) end: Place,
}

const SYMBOLS: &[&str] = &[
    "-+->", "<=>", "|->", "...", "::=", "(+)", "(-)", "(.)", "(/)", "(\\X)", "==", "=>", "=<",
    "<=", ">=", "/=", "~>", "->", "<-", "::", ":=", ":>", "<:", "|-", "|=", "-|", "=|", "/\\",
    "\\/", "[]", "<>", "<<", ">>", "^+", "^*", "^#", "^^", "++", "--", "**", "//", "..", "%%",
    "&&", "||", "$$", "??", "!!", "@@", "##", "-.", "|", "&", "$", "?", "%", "^", "+", "-", "*",
    "/", "<", ">", "=", "~", "'", ".", ",", ":", "(", ")", "[", "]", "{", "}", "!", "@", "#", "_",
];

const NAMED: &[(&str, &str)] = &[
    ("A", "\\A"),
    ("E", "\\E"),
    ("forall", "\\A"),
    ("exists", "\\E"),
    ("AA", "\\AA"),
    ("EE", "\\EE"),
    ("in", "\\in"),
    ("notin", "\\notin"),
    ("cup", "\\cup"),
    ("union", "\\cup"),
    ("cap", "\\cap"),
    ("intersect", "\\cap"),
    ("subseteq", "\\subseteq"),
    ("subset", "\\subset"),
    ("supseteq", "\\supseteq"),
    ("supset", "\\supset"),
    ("sqsubseteq", "\\sqsubseteq"),
    ("sqsupseteq", "\\sqsupseteq"),
    ("sqsubset", "\\sqsubset"),
    ("sqsupset", "\\sqsupset"),
    ("sqcap", "\\sqcap"),
    ("sqcup", "\\sqcup"),
    ("oplus", "\\oplus"),
    ("ominus", "\\ominus"),
    ("odot", "\\odot"),
    ("otimes", "\\otimes"),
    ("oslash", "\\oslash"),
    ("uplus", "\\uplus"),
    ("div", "\\div"),
    ("cdot", "\\cdot"),
    ("o", "\\circ"),
    ("circ", "\\circ"),
    ("bullet", "\\bullet"),
    ("star", "\\star"),
    ("bigcirc", "\\bigcirc"),
    ("X", "\\X"),
    ("times", "\\X"),
    ("lnot", "~"),
    ("neg", "~"),
    ("land", "/\\"),
    ("lor", "\\/"),
    ("equiv", "<=>"),
    ("leq", "<="),
    ("geq", ">="),
    ("ll", "\\ll"),
    ("gg", "\\gg"),
    ("prec", "\\prec"),
    ("succ", "\\succ"),
    ("preceq", "\\preceq"),
    ("succeq", "\\succeq"),
    ("sim", "\\sim"),
    ("simeq", "\\simeq"),
    ("approx", "\\approx"),
    ("cong", "\\cong"),
    ("doteq", "\\doteq"),
    ("propto", "\\propto"),
    ("wr", "\\wr"),
    ("asymp", "\\asymp"),
];

const UNICODE: &[(char, &str)] = &[
    ('∈', "\\in"),
    ('∉', "\\notin"),
    ('∀', "\\A"),
    ('∃', "\\E"),
    ('∧', "/\\"),
    ('∨', "\\/"),
    ('¬', "~"),
    ('⇒', "=>"),
    ('≡', "<=>"),
    ('⇔', "<=>"),
    ('′', "'"),
    ('≜', "=="),
    ('≠', "/="),
    ('≤', "<="),
    ('≥', ">="),
    ('∪', "\\cup"),
    ('∩', "\\cap"),
    ('⊆', "\\subseteq"),
    ('⊂', "\\subset"),
    ('⊇', "\\supseteq"),
    ('⊃', "\\supset"),
    ('×', "\\X"),
    ('→', "->"),
    ('←', "<-"),
    ('↦', "|->"),
    ('⟨', "<<"),
    ('⟩', ">>"),
    ('□', "[]"),
    ('◇', "<>"),
    ('⇝', "~>"),
    ('∘', "\\circ"),
    ('⊕', "\\oplus"),
    ('⊖', "\\ominus"),
    ('⊗', "\\otimes"),
    ('⊙', "\\odot"),
    ('⊎', "\\uplus"),
    ('÷', "\\div"),
    ('⊢', "|-"),
    ('⊨', "|="),
    ('≺', "\\prec"),
    ('≻', "\\succ"),
    ('⪯', "\\preceq"),
    ('⪰', "\\succeq"),
    ('≼', "\\preceq"),
    ('≽', "\\succeq"),
    ('⊑', "\\sqsubseteq"),
    ('⊒', "\\sqsupseteq"),
    ('⊓', "\\sqcap"),
    ('⊔', "\\sqcup"),
    ('≈', "\\approx"),
    ('≅', "\\cong"),
    ('≐', "\\doteq"),
    ('∼', "\\sim"),
    ('≃', "\\simeq"),
    ('≪', "\\ll"),
    ('≫', "\\gg"),
    ('∝', "\\propto"),
    ('≀', "\\wr"),
    ('≍', "\\asymp"),
    ('⋆', "\\star"),
    ('∙', "\\bullet"),
    ('◯', "\\bigcirc"),
    ('…', "..."),
    ('‥', ".."),
];

const TAB_STOP: usize = 8;

struct Cursor {
    chars: Vec<char>,
    escapes: bool,
    at: usize,
    line: usize,
    column: usize,
}

impl Cursor {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn place(&self) -> Place {
        Place {
            line: self.line,
            column: self.column,
        }
    }

    fn bump(&mut self) -> Option<char> {
        let next = self.peek(0)?;
        self.at += 1;
        if next == '\n' {
            self.line += 1;
            self.column = 1;
        } else if next == '\t' {
            self.column = (self.column - 1) / TAB_STOP * TAB_STOP + TAB_STOP + 1;
        } else {
            self.column += 1;
        }
        Some(next)
    }

    fn bump_many(&mut self, count: usize) {
        for _ in 0..count {
            self.bump();
        }
    }

    fn starts_with(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(index, wanted)| self.peek(index) == Some(wanted))
    }

    fn run_of(&self, wanted: char) -> usize {
        let mut count = 0;
        while self.peek(count) == Some(wanted) {
            count += 1;
        }
        count
    }
}

fn is_word_char(next: char) -> bool {
    next.is_ascii_alphanumeric() || next == '_'
}

fn module_start(chars: &[char], from: usize) -> usize {
    let mut at = from;
    while at < chars.len() {
        if chars[at..].starts_with(&['-', '-', '-', '-']) {
            let mut after = at;
            while chars.get(after) == Some(&'-') {
                after += 1;
            }
            while chars.get(after).is_some_and(|next| next.is_whitespace()) {
                after += 1;
            }
            if chars[after..].starts_with(&['M', 'O', 'D', 'U', 'L', 'E']) {
                return at;
            }
            at = after.max(at + 1);
        } else {
            at += 1;
        }
    }
    chars.len()
}

/// Splits a TLA+ file into tokens: those of each module written at the top of the file, from
/// its `---- MODULE` line to its `====` line, and none of the text around them.
pub(crate) fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let start = module_start(&chars, 0);
    let mut cursor = Cursor {
        chars,
        escapes: true,
        at: 0,
        line: 1,
        column: 1,
    };
    cursor.bump_many(start);
    let mut out: Vec<Token> = Vec::new();
    let mut depth = 0_usize;
    loop {
        skip_blank(&mut cursor);
        let place = cursor.place();
        let Some(first) = cursor.peek(0) else {
            out.push(Token {
                kind: Kind::End,
                place,
                end: place,
            });
            return out;
        };
        let kind = next_kind(&mut cursor, first);
        let is_module_word = matches!(&kind, Kind::Word(word) if word == "MODULE");
        let after_dashes = out.last().is_some_and(|last| last.kind == Kind::Dashes);
        let opens = is_module_word && after_dashes;
        let closes = kind == Kind::ModuleEnd;
        out.push(Token {
            kind,
            place,
            end: Place {
                line: cursor.line,
                column: cursor.column.saturating_sub(1),
            },
        });
        if opens {
            depth += 1;
        } else if closes && depth > 0 {
            depth -= 1;
            if depth == 0 {
                let next = module_start(&cursor.chars, cursor.at);
                cursor.bump_many(next - cursor.at);
            }
        }
    }
}

fn skip_blank(cursor: &mut Cursor) {
    loop {
        match cursor.peek(0) {
            Some(next) if next.is_whitespace() => {
                cursor.bump();
            }
            Some('\\') if cursor.peek(1) == Some('*') => {
                while cursor.peek(0).is_some_and(|next| next != '\n') {
                    cursor.bump();
                }
            }
            Some('(') if cursor.peek(1) == Some('*') => {
                cursor.bump_many(2);
                let mut depth = 1;
                while depth > 0 {
                    if cursor.starts_with("(*") {
                        cursor.bump_many(2);
                        depth += 1;
                    } else if cursor.starts_with("*)") {
                        cursor.bump_many(2);
                        depth -= 1;
                    } else if cursor.bump().is_none() {
                        return;
                    }
                }
            }
            _ => return,
        }
    }
}

fn next_kind(cursor: &mut Cursor, first: char) -> Kind {
    if first == '-' && cursor.run_of('-') >= 4 {
        let run = cursor.run_of('-');
        cursor.bump_many(run);
        return Kind::Dashes;
    }
    if first == '=' && cursor.run_of('=') >= 4 {
        let run = cursor.run_of('=');
        cursor.bump_many(run);
        return Kind::ModuleEnd;
    }
    if first == '"' {
        return text(cursor);
    }
    if is_word_char(first) {
        return word(cursor);
    }
    if first == '\\' {
        return backslash(cursor);
    }
    if first == '<'
        && let Some(step) = step(cursor)
    {
        return step;
    }
    if first == ']' && cursor.peek(1) == Some('_') {
        cursor.bump_many(2);
        return Kind::Operator("]_");
    }
    if first == '>' && cursor.starts_with(">>_") {
        cursor.bump_many(3);
        return Kind::Operator(">>_");
    }
    if let Some(symbol) = SYMBOLS.iter().find(|symbol| cursor.starts_with(symbol)) {
        cursor.bump_many(symbol.chars().count());
        return Kind::Operator(symbol);
    }
    if let Some((_, symbol)) = UNICODE.iter().find(|(letter, _)| *letter == first) {
        cursor.bump();
        return Kind::Operator(symbol);
    }
    cursor.bump();
    Kind::Bad(format!("the character `{first}` can't start a token"))
}

fn text(cursor: &mut Cursor) -> Kind {
    cursor.bump();
    let mut value = String::new();
    loop {
        match cursor.bump() {
            None | Some('\n') => return Kind::Bad("a string has no closing quote".to_owned()),
            Some('"') => return Kind::Text(value),
            Some('\\') if !cursor.escapes => {
                return Kind::Bad("a string in a configuration has no escapes".to_owned());
            }
            Some('\\') => match cursor.bump() {
                Some('"') => value.push('"'),
                Some('\\') => value.push('\\'),
                Some('n') => value.push('\n'),
                Some('t') => value.push('\t'),
                Some('r') => value.push('\r'),
                Some('f') => value.push('\u{c}'),
                _ => return Kind::Bad("a string has an escape TLA+ doesn't know".to_owned()),
            },
            Some(next) => value.push(next),
        }
    }
}

fn word(cursor: &mut Cursor) -> Kind {
    let mut value = String::new();
    while let Some(next) = cursor.peek(0).filter(|next| is_word_char(*next)) {
        let fairness = value == "WF" || value == "SF";
        if fairness && next == '_' {
            cursor.bump();
            value.push('_');
            return Kind::Word(value);
        }
        value.push(next);
        cursor.bump();
    }
    if value.chars().all(|next| next == '_') {
        cursor.at -= value.len() - 1;
        cursor.column -= value.len() - 1;
        return Kind::Operator("_");
    }
    if value.chars().all(|next| next.is_ascii_digit()) {
        let point = cursor.peek(0) == Some('.');
        let digit_after_point = cursor.peek(1).is_some_and(|next| next.is_ascii_digit());
        if point && digit_after_point {
            cursor.bump();
            value.push('.');
            while let Some(next) = cursor.peek(0).filter(char::is_ascii_digit) {
                value.push(next);
                cursor.bump();
            }
        }
        return Kind::Number(value);
    }
    Kind::Word(value)
}

fn backslash(cursor: &mut Cursor) -> Kind {
    if cursor.peek(1) == Some('/') {
        cursor.bump_many(2);
        return Kind::Operator("\\/");
    }
    let mut name = String::new();
    while let Some(next) = cursor
        .peek(1 + name.len())
        .filter(char::is_ascii_alphabetic)
    {
        name.push(next);
    }
    let digits_after = |cursor: &Cursor, radix: u32| {
        let mut count = 0;
        while cursor
            .peek(2 + count)
            .is_some_and(|next| next.is_digit(radix))
        {
            count += 1;
        }
        count
    };
    for (prefix, radix) in [('b', 2), ('o', 8), ('h', 16)] {
        let has_prefix = name.starts_with(prefix) || name.starts_with(prefix.to_ascii_uppercase());
        if has_prefix {
            let count = digits_after(cursor, radix);
            let word_goes_on = cursor.peek(2 + count).is_some_and(is_word_char);
            if count > 0 && !word_goes_on {
                let value: String = (0..count).filter_map(|at| cursor.peek(2 + at)).collect();
                cursor.bump_many(2 + count);
                return Kind::Number(format!("\\{prefix}{value}"));
            }
        }
    }
    if let Some((_, symbol)) = NAMED.iter().find(|(known, _)| *known == name) {
        cursor.bump_many(1 + name.len());
        return Kind::Operator(symbol);
    }
    if name.is_empty() {
        cursor.bump();
        return Kind::Operator("\\");
    }
    cursor.bump_many(1 + name.len());
    Kind::Bad(format!("`\\{name}` is not a TLA+ operator"))
}

fn step(cursor: &mut Cursor) -> Option<Kind> {
    let mut at = 1;
    let level = match cursor.peek(1)? {
        '*' => {
            at += 1;
            crate::Level::Same
        }
        '+' => {
            at += 1;
            crate::Level::Deeper
        }
        digit if digit.is_ascii_digit() => {
            let mut number = 0_usize;
            while let Some(digit) = cursor.peek(at).and_then(|next| next.to_digit(10)) {
                number = number
                    .checked_mul(10)?
                    .checked_add(usize::try_from(digit).ok()?)?;
                at += 1;
            }
            crate::Level::Number(number)
        }
        _ => return None,
    };
    if cursor.peek(at) != Some('>') {
        return None;
    }
    at += 1;
    let mut name = String::new();
    while let Some(next) = cursor.peek(at).filter(|next| is_word_char(*next)) {
        name.push(next);
        at += 1;
    }
    let mut dot = false;
    while cursor.peek(at) == Some('.') && cursor.peek(at + 1) != Some('.') {
        dot = true;
        at += 1;
    }
    cursor.bump_many(at);
    Some(Kind::Step(Step { level, name, dot }))
}

/// Splits a TLC configuration file into tokens, as TLC reads it: the whole file, with TLA+'s
/// tokens and comments, and strings without escapes.
pub(crate) fn config_tokens(text: &str) -> Vec<Token> {
    let mut cursor = Cursor {
        chars: text.chars().collect(),
        escapes: false,
        at: 0,
        line: 1,
        column: 1,
    };
    let mut out = Vec::new();
    loop {
        skip_blank(&mut cursor);
        let place = cursor.place();
        let Some(first) = cursor.peek(0) else {
            out.push(Token {
                kind: Kind::End,
                place,
                end: place,
            });
            return out;
        };
        let kind = next_kind(&mut cursor, first);
        out.push(Token {
            kind,
            place,
            end: Place {
                line: cursor.line,
                column: cursor.column.saturating_sub(1),
            },
        });
    }
}
