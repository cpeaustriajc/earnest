# earnest_tla_evaluator

TLA+ expressions evaluated as TLC 1.8.0 evaluates them, with TLC's values from
`earnest_tla_values` and TLC's messages word for word. It is part of earnest's own TLC: issue
#178 keeps the rest.

This first part checks a spec's assumptions, the work TLC does before it computes any state.
`check_assumptions` takes a spec read by `earnest_tla_syntax` and its `.cfg` file, and gives the
lines TLC prints: what `Print` and `PrintT` print, then TLC's error when an assumption is false
or fails.

It evaluates as TLC does:

- `/\`, `\/`, `=>`, `IF` and `CASE` evaluate only the parts they need, and stop with TLC's
  message when a part is not a boolean.
- An argument of a defined operator is evaluated when the body first uses it, so
  `F(x) == TRUE` accepts `F(1 \div 0)`.
- `f[x]` for a function written `[x \in S |-> e]` or defined `f[x \in S] == e` evaluates `e` for
  that `x` only, which recursive functions need. Elsewhere a function is computed for its whole
  domain.
- The operators TLC implements in Java (`Naturals`, `Integers`, `Sequences`, `FiniteSets`, `TLC`)
  run as earnest's own code, with the same messages. An error inside one is wrapped in TLC's
  message that names the Java method; TLC always loads its `Integers` class, which serves
  `Naturals` too.
- Strings are interned in TLC's order: the configuration first, then each module's names in the
  order SANY parses the modules, then string literals as each definition is reached.
- `INSTANCE M` and `LOCAL INSTANCE M` work for a module `M` with no constants or variables.
- `SUBSET S`, `[S -> T]`, `[a : S]` and `S \X T` stay unlisted until they must be listed, as
  TLC keeps them; `\cup`, `\cap` and `\` are listed at once only when a set given by its
  elements or an interval allows it, and `UNION` only when every set in it is given by its
  elements. `Nat`, `Int`, `STRING` and `Seq(S)` answer only membership. Each prints, compares
  and fails as in TLC, including the lists TLC prints for small lazy sets.

`tests/assumptions` holds 60 probe modules with TLC's output beside each; `tasks/tla/assumptions.py`
records it again. The test compares every line, with each place written `<place>`: TLC names
where an expression ends, and earnest's syntax tree keeps only where it starts.

Not yet here:

- `{x \in S : P}` and `[x \in S |-> e]` over a set that can't be listed, such as `Nat`, which
  TLC keeps lazy, and the message for `S \subseteq T` when `S` can't be listed,
- decimals, unbounded quantifiers and `CHOOSE`, and the other operators of the standard modules
  that TLC implements in Java,
- `INSTANCE` with substitutions, and names reached through an instance, such as `M!F`,
- variables, primes, `ENABLED` and the temporal operators,
- the exact message when a recursive function is applied outside its domain, which prints the
  function.
