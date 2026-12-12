#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Precedence {
    pub(crate) low: u8,
    pub(crate) high: u8,
    pub(crate) left: bool,
}

const fn range(low: u8, high: u8) -> Precedence {
    Precedence {
        low,
        high,
        left: false,
    }
}

const fn left(low: u8, high: u8) -> Precedence {
    Precedence {
        low,
        high,
        left: true,
    }
}

const INFIX: &[(&str, Precedence)] = &[
    ("!!", range(9, 13)),
    ("/=", range(5, 5)),
    ("##", left(9, 13)),
    ("$", left(9, 13)),
    ("$$", left(9, 13)),
    ("%", range(10, 11)),
    ("%%", left(10, 11)),
    ("&", left(13, 13)),
    ("&&", left(13, 13)),
    ("\\oplus", left(10, 10)),
    ("\\ominus", left(11, 11)),
    ("\\odot", left(13, 13)),
    ("\\oslash", range(13, 13)),
    ("\\otimes", left(13, 13)),
    ("*", left(13, 13)),
    ("**", left(13, 13)),
    ("+", left(10, 10)),
    ("++", left(10, 10)),
    ("-", left(11, 11)),
    ("-+->", range(2, 2)),
    ("--", left(11, 11)),
    ("-|", range(5, 5)),
    ("..", range(9, 9)),
    ("...", range(9, 9)),
    ("/", range(13, 13)),
    ("//", range(13, 13)),
    ("/\\", left(3, 3)),
    ("::=", range(5, 5)),
    (":=", range(5, 5)),
    (":>", range(7, 7)),
    ("<", range(5, 5)),
    ("<:", range(7, 7)),
    ("<=>", range(2, 2)),
    ("=", range(5, 5)),
    ("<=", range(5, 5)),
    ("=|", range(5, 5)),
    ("=>", range(1, 1)),
    (">", range(5, 5)),
    (">=", range(5, 5)),
    ("??", left(9, 13)),
    ("@@", left(6, 6)),
    ("\\", range(8, 8)),
    ("\\/", left(3, 3)),
    ("^", range(14, 14)),
    ("^^", range(14, 14)),
    ("|", left(10, 11)),
    ("|-", range(5, 5)),
    ("|=", range(5, 5)),
    ("||", left(10, 11)),
    ("~>", range(2, 2)),
    ("\\approx", range(5, 5)),
    ("\\asymp", range(5, 5)),
    ("\\bigcirc", left(13, 13)),
    ("\\bullet", left(13, 13)),
    ("\\cap", left(8, 8)),
    ("\\cdot", left(5, 14)),
    ("\\circ", left(13, 13)),
    ("\\cong", range(5, 5)),
    ("\\cup", left(8, 8)),
    ("\\div", range(13, 13)),
    ("\\doteq", range(5, 5)),
    ("\\gg", range(5, 5)),
    ("\\in", range(5, 5)),
    ("\\notin", range(5, 5)),
    ("\\ll", range(5, 5)),
    ("\\prec", range(5, 5)),
    ("\\preceq", range(5, 5)),
    ("\\propto", range(5, 5)),
    ("\\sim", range(5, 5)),
    ("\\simeq", range(5, 5)),
    ("\\sqcap", left(9, 13)),
    ("\\sqcup", left(9, 13)),
    ("\\sqsubset", range(5, 5)),
    ("\\sqsupset", range(5, 5)),
    ("\\sqsubseteq", range(5, 5)),
    ("\\sqsupseteq", range(5, 5)),
    ("\\star", left(13, 13)),
    ("\\subset", range(5, 5)),
    ("\\subseteq", range(5, 5)),
    ("\\succ", range(5, 5)),
    ("\\succeq", range(5, 5)),
    ("\\supset", range(5, 5)),
    ("\\supseteq", range(5, 5)),
    ("\\uplus", left(9, 13)),
    ("\\wr", range(9, 14)),
    ("\\X", range(10, 13)),
];

const PREFIX: &[(&str, Precedence)] = &[
    ("~", range(4, 4)),
    ("[]", range(4, 15)),
    ("<>", range(4, 15)),
    ("-", range(12, 12)),
    ("-.", range(12, 12)),
];

const PREFIX_WORDS: &[(&str, Precedence)] = &[
    ("DOMAIN", range(9, 9)),
    ("ENABLED", range(4, 15)),
    ("UNCHANGED", range(4, 15)),
    ("SUBSET", range(8, 8)),
    ("UNION", range(8, 8)),
];

pub(crate) const POSTFIX: &[&str] = &["'", "^+", "^*", "^#"];

/// The one spelling of an operator that has several.
pub(crate) fn canonical(symbol: &'static str) -> &'static str {
    match symbol {
        "#" => "/=",
        "=<" => "<=",
        "(+)" => "\\oplus",
        "(-)" => "\\ominus",
        "(.)" => "\\odot",
        "(/)" => "\\oslash",
        "(\\X)" => "\\otimes",
        other => other,
    }
}

pub(crate) fn infix(symbol: &str) -> Option<Precedence> {
    INFIX
        .iter()
        .find(|(known, _)| *known == symbol)
        .map(|(_, precedence)| *precedence)
}

pub(crate) fn prefix(symbol: &str) -> Option<Precedence> {
    PREFIX
        .iter()
        .find(|(known, _)| *known == symbol)
        .map(|(_, precedence)| *precedence)
}

pub(crate) fn prefix_word(word: &str) -> Option<Precedence> {
    PREFIX_WORDS
        .iter()
        .find(|(known, _)| *known == word)
        .map(|(_, precedence)| *precedence)
}

pub(crate) const RESERVED: &[&str] = &[
    "ASSUME",
    "ASSUMPTION",
    "AXIOM",
    "CASE",
    "CHOOSE",
    "CONSTANT",
    "CONSTANTS",
    "DOMAIN",
    "ELSE",
    "ENABLED",
    "EXCEPT",
    "EXTENDS",
    "IF",
    "IN",
    "INSTANCE",
    "LET",
    "LOCAL",
    "MODULE",
    "OTHER",
    "SF_",
    "SUBSET",
    "THEN",
    "THEOREM",
    "UNCHANGED",
    "UNION",
    "VARIABLE",
    "VARIABLES",
    "WF_",
    "WITH",
    "LAMBDA",
    "RECURSIVE",
    "ACTION",
    "BY",
    "COROLLARY",
    "DEF",
    "DEFINE",
    "DEFS",
    "HAVE",
    "HIDE",
    "LEMMA",
    "NEW",
    "OBVIOUS",
    "OMITTED",
    "ONLY",
    "PICK",
    "PROOF",
    "PROPOSITION",
    "PROVE",
    "QED",
    "STATE",
    "SUFFICES",
    "TAKE",
    "TEMPORAL",
    "USE",
    "WITNESS",
];
