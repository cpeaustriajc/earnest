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

`read` reads a spec: its first module, every module it names through `EXTENDS` and `INSTANCE`,
and the meaning of every name, as SANY's semantic phase does. A module is looked for first through
the loader it is given, which searches the spec's folder and then the library path, as SANY does,
and then among TLC's standard modules, which come with the crate in `modules/`. It refuses what
SANY refuses:

- a name used and never defined, or an operator given the wrong number of arguments, including an
  operator passed as an argument,
- a name written twice in one module, a bound variable that shadows a name, and a definition after
  one imported with the same name,
- two modules that bring the same name, where SANY does: an extended definition beside an extended
  declaration, or an `INSTANCE` that brings an operator of another arity, a declaration, or a
  theorem beside a definition. Where SANY only warns (two extended definitions, an instanced
  operator with the arity of one already there, a theorem named again), the first is kept, as TLC
  keeps it,
- an `INSTANCE` that leaves a constant or variable of its module without a value, a module that
  can't be found, and a module that names itself through others.

Names in proofs follow SANY's scopes: the `NEW` names of an `ASSUME ... PROVE` step are seen in its
proof only, a `PICK`ed name after the step and not in its proof, and a theorem's name in its proof
and not in its statement.

`read` also checks levels as SANY does. Each expression has a level: constant, state (it reads a
variable), action (it reads a primed variable) or temporal. Each built-in operator bounds the
level of its arguments, with SANY's own table: `'` and `UNCHANGED` take a state, `ENABLED` and the
set and function operators an action, and `[]` anything. A defined operator bounds each of its
parameters by how its body uses it, so `F(a) == a'` refuses `F(x')`, and an `INSTANCE` value may
not exceed the level of the constant or variable it replaces, nor what the module's definitions
allow. It refuses as SANY does an assumption that is not constant, `[]` of an action not written
`[A]_v`, `<>` of one not written `<<A>>_v`, an action beside a temporal formula in `/\`, `\/`,
`=>` or `<=>`, an action on either side of `~>`, a quantified temporal formula bounded by an
action, and a recursive operator that primes a parameter.

Three parts of SANY's level check are not here yet: the bounds on the arguments of an operator
passed as an argument (`Apply(op(_), x) == op(x)` given an `op` that primes its parameter), the
refusal of a non-Leibniz operator (one that primes or uses `ENABLED` on a parameter) as an
`INSTANCE` value, and the checks on temporal proof steps.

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
