//! A TLA+ module read into a syntax tree, as SANY, the parser inside TLC, reads it.
//!
//! [`parse`] takes the text of a `.tla` file and gives each [`Module`] written at its top level,
//! in order. The text around them is ignored, as SANY ignores it.
//! It reads every unit of TLA+ 2, with the nested modules, the operator precedence of the TLA+
//! book, the bulleted `/\` and `\/` lists by their columns, the Unicode forms of the operators,
//! and the proof language of TLAPS, which a model checker skips but must still read. Each name
//! keeps the place it is written at.
//!
//! [`parse_config`] reads a TLC configuration file (`.cfg`) as TLC 1.8.0 reads it.
//!
//! It does not resolve names, read the modules named by `EXTENDS` and `INSTANCE`, or check
//! levels and arities: those are later phases.

mod config;
mod lexer;
mod operators;
mod parser;
mod problem;
mod syntax_tree;

pub use config::{Config, ConfigValue, Constant, Override, parse_config};
pub use parser::MOST_NESTING;
pub use problem::Problem;
pub use syntax_tree::{
    Assumed, Assumption, Bound, Change, Declared, Defined, Definition, Expression, ExpressionKind,
    Instance, Level, Module, Name, Place, Proof, ProofStep, Quantifier, Segment, Selector,
    Statement, StepBody, Theorem, Unit, Usage,
};

/// Reads every module written at the top level of a `.tla` file, in order.
///
/// # Errors
///
/// Gives the first [`Problem`] found: a file with no module, text that is not a TLA+ token, a
/// unit or an expression that doesn't follow the grammar, two operators whose precedence ranges
/// overlap with no parentheses, or a module with no `====` line.
pub fn parse(text: &str) -> Result<Vec<Module>, Problem> {
    let mut parser = parser::Parser::new(lexer::tokens(text));
    parser.modules()
}
