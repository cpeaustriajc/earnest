# earnest_tla_syntax

A TLA+ file read into a syntax tree, as SANY, the parser inside TLC, reads it. It is the first
part of earnest's own TLC: issue #178 keeps the rest.

`parse` takes the text of a `.tla` file and gives each `Module` written at its top level. The text
around the modules is ignored, as SANY ignores it, so a PlusCal algorithm in a comment or notes
after `====` cost nothing. A file SANY can't parse gives a `Problem` with its line and column.

It reads:

- every unit of TLA+ 2: `EXTENDS`, `CONSTANT` with operator arities and `_ op _`, `VARIABLE`,
  `RECURSIVE`, operator, function, infix, prefix and postfix definitions, `LOCAL`, `INSTANCE ...
  WITH`, named instances, `ASSUME`, theorems and nested modules,
- the operators with the precedence ranges of the TLA+ book. Two operators whose ranges overlap,
  such as `a /\ b \/ c`, `a = b = c` or `[]a = b`, need parentheses, as in SANY,
- bulleted `/\` and `\/` lists by their columns: a token at or left of a bullet's column ends the
  item, and a bullet of the same kind at that column starts the next. A tab moves to the next
  column after a multiple of 8, as in SANY,
- the Unicode forms of the operators, such as `∀`, `∈` and `≜`,
- the TLAPS proof language, which a model checker skips but must still read.

`parse_config` reads a TLC configuration file (`.cfg`) as TLC 1.8.0's own reader does, token for
token: `INIT`, `NEXT`, `SPECIFICATION`, `CONSTANT` values and `<-` replacements (with `[Module]`),
`INVARIANT`, `PROPERTY`, `CONSTRAINT`, `ACTION_CONSTRAINT`, `SYMMETRY`, `VIEW`, `ALIAS`,
`POSTCONDITION` and `CHECK_DEADLOCK`. A value is a 32-bit number, a string without escapes,
`TRUE`, `FALSE`, a set of values, or any other token as a model value. A list keeps every token up
to the next keyword, so `INVARIANT A, B` lists `,` too, as TLC's does.

It does not resolve names, read the modules that `EXTENDS` and `INSTANCE` name, or check levels
and arities. Those are SANY's semantic phase and come next.

## Compared with SANY

`tasks/tla/README.md` has the comparison. In short: SANY and earnest agree on all 431 modules of
tlaplus/Examples that SANY reads, on the 70 modules of TLC's standard library, CommunityModules and
the tlapm library, and on 447 broken copies SANY refuses.

The configuration reader agrees with TLC's own reader on all 245 `.cfg` files of the examples
and on 581 broken copies, 359 of which TLC refuses: the same sections, names, values and
replacements, compared line by line.

One difference in the parser is known. SANY reads an infix operator where an operand starts, before a bulleted
list (`Op === /\ a`, which SANY reads as `=` applied to the list), and refuses the module later, in
its semantic phase. Earnest refuses it while parsing. Both refuse the module.

`MOST_NESTING` bounds how deep expressions may nest, so a parse fits on a thread of 2 MiB.
