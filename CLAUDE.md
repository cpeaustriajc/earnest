# Compact instructions

Quote the user's newest request and every correction or decision in their own words, newest
first. Keep the open PRs, branches, running sessions and subagents with their ids and state,
and where the open-items list is kept.

# Code style

Names and statements should read clearly at first glance.

- Use full, descriptive names for variables, functions, parameters and types. No abbreviations,
  and no single-letter names except the loop indices `i`, `j` and `k`, and `m`, the public
  namespace of `@earnestjs/model`.
- Prefer clear statements spread over several lines to compressed one-liners.
- Clippy (`min_ident_chars`) and oxlint (`id-length`) enforce the single-letter rule; fix the
  name rather than silencing the lint.
- Abbreviations count as violations even though no lint catches them: write `Expression`, not
  `Expr`; `Declaration`, not `Decl`; `Operator`, not `Op`; `Identifier`, not `Ident`;
  `context`, `environment`, `value`, `argument`, `parameter`, not `ctx`, `env`, `val`, `arg`,
  `param`. Names that come from another crate or language, such as `syn::Expr`, a macro's
  `$name:expr` or a key in Quint's JSON, keep their spelling.
