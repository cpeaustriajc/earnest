use earnest_ir::{Math, Operator, Order};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Builtin {
    Unary(Operator),
    Binary(Operator),
    And,
    Or,
    Implies,
    Iff,
    Ite,
    ActionAll,
    ActionAny,
    Assign,
    OneOf,
    Range,
}

pub(crate) fn builtin(opcode: &str) -> Option<Builtin> {
    let found = match opcode {
        "not" => Builtin::Unary(Operator::Not),
        "assert" => Builtin::Unary(Operator::Assert),
        "iuminus" => Builtin::Unary(Operator::Negate),
        "iadd" => Builtin::Binary(Operator::Math(Math::Add)),
        "isub" => Builtin::Binary(Operator::Math(Math::Subtract)),
        "imul" => Builtin::Binary(Operator::Math(Math::Multiply)),
        "idiv" => Builtin::Binary(Operator::Math(Math::Divide)),
        "imod" => Builtin::Binary(Operator::Math(Math::Remainder)),
        "ilt" => Builtin::Binary(Operator::Order(Order::Less)),
        "ilte" => Builtin::Binary(Operator::Order(Order::LessOrEqual)),
        "igt" => Builtin::Binary(Operator::Order(Order::Greater)),
        "igte" => Builtin::Binary(Operator::Order(Order::GreaterOrEqual)),
        "eq" => Builtin::Binary(Operator::Equal),
        "neq" => Builtin::Binary(Operator::Differ),
        "and" => Builtin::And,
        "or" => Builtin::Or,
        "implies" => Builtin::Implies,
        "iff" => Builtin::Iff,
        "ite" => Builtin::Ite,
        "actionAll" => Builtin::ActionAll,
        "actionAny" => Builtin::ActionAny,
        "assign" => Builtin::Assign,
        "oneOf" => Builtin::OneOf,
        "to" => Builtin::Range,
        _ => return None,
    };
    Some(found)
}

const NOT_READ: [(&str, &str); 6] = [
    (
        "chooseSome",
        "`chooseSome`, whose choice Quint's backends make differently, is not read: pick \
         every item with `nondet x = S.oneOf()`, or write `S.getOnlyElement()` for a set of one",
    ),
    (
        "allLists",
        "the set of every list over a set, which has no end, is not read: build the list in \
         steps with `append`",
    ),
    (
        "allListsUpTo",
        "the set of every list over a set is not read: build the list in steps with \
         `append`, picking each item with `nondet x = S.oneOf()`",
    ),
    (
        "setOfMaps",
        "the set of every map between two sets is not read: pick each value with \
         `nondet v = S.oneOf()` and build the map with `put`, or pick from a written set of maps",
    ),
    ("apalache::generate", "Apalache's `generate` is not read"),
    (
        "q::debug",
        "`q::debug` is read only as `q::debug(message, value)`, which is `value`",
    ),
];
const TEMPORAL: [&str; 9] = [
    "always",
    "eventually",
    "leadsTo",
    "weakFair",
    "strongFair",
    "next",
    "orKeep",
    "mustChange",
    "enabled",
];
const RUNS: [&str; 6] = ["then", "reps", "expect", "fail", "q::test", "q::testOnce"];

pub(crate) fn not_read(opcode: &str) -> Option<&'static str> {
    if TEMPORAL.contains(&opcode) {
        return Some("temporal properties are not read yet");
    }
    if RUNS.contains(&opcode) {
        return Some(
            "a chain of steps where one step is wanted: `then`, `reps`, `expect` and `fail` \
             make a run, not one step, so they are read in a `run` and in a definition a run \
             calls, and never in `init`, `step` or a property",
        );
    }
    NOT_READ
        .iter()
        .find(|(name, _)| *name == opcode)
        .map(|(_, why)| *why)
}
