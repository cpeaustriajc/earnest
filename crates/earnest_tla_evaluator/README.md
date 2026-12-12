# earnest_tla_evaluator

TLA+ expressions, initial predicates, and next-state actions evaluated as TLC 1.8.0 evaluates
them, with TLC's values from `earnest_tla_values` and TLC's messages word for word. It is part
of earnest's own TLC: issue #178 keeps the rest.

## Model checking

Run `earnest check Model.tla` with a sibling `Model.cfg`. The [TLA+ reference](https://earnest.cpeaustriajc.dev/reference/tla/#check-a-tla-module) describes the flags and limits.

Call `check` with a specification, configuration and `Limits` to get a `Report`. Breadth-first search keeps a parent for each state and records edges for temporal properties. The temporal checker combines the graph with the negated property and fairness conditions. It looks for a repeating path that fulfills every pending eventuality.

## Assumption checking

`check_assumptions` takes a specification read by `earnest_tla_syntax` and its `.cfg` file, and
gives the lines TLC prints before computing any state: what `Print` and `PrintT` print, then
TLC's error when an assumption is false or fails.

`tests/assumptions` holds 167 probe modules with TLC's output beside each; `tasks/tla/assumptions.py`
records it again. The test compares every line, with each place written `<place>`: TLC names
where an expression ends, and earnest's syntax tree keeps only where it starts.

## State and action evaluation

`SpecificationEvaluator` evaluates a specification's initial states, successor states, state
operators, and transition operators:

- Configuration sources: `INIT` with optional `NEXT`, or `SPECIFICATION` (splitting
  `Init /\ [][Next]_vars` and keeping temporal conjuncts for property checks).
- Canonical variables: variables collected across `EXTENDS` and sorted in lexicographical order,
  matching `State::values`, `State::print`, and `State::fingerprint` (64-bit `FP64` state
  fingerprints).
- Initial and next-state relations: `=`, `\in`, `\subseteq`, primes (`'`), `UNCHANGED`,
  `ENABLED`, `[A]_v`, `<<A>>_v`, operator variable parameters, aliases, instanced actions and
  formulas, quantifiers (`\E` and `\A`), `IF`, `CASE`, and `LET`.
- Overrides, constants, registers, and output: global and `[Module]` configuration `<-` overrides
  and `=` assignments (including qualified `A!Op` overrides and parameterized constant
  `F(a, b) = ...` operator tables), `TLCSet`/`TLCGet` registers, `Randomization`/`RandomElement`
  PRNG state persisting across `Init` and `Next`, and `Print`/`PrintT` lines collected across
  evaluations without memoizing side-effecting zero-argument definitions.
- Failure reporting: `EvaluationFailure` separates TLC faults (`Tlc`) from unimplemented TLA+
  features (`Unsupported`).

`tests/states` holds 58 state probe modules with TLC's output beside each; `tasks/tla/states.py`
records their counts, depth, printed states, `FP64` fingerprints, and errors from TLC 1.8.0.

## Evaluation rules

It evaluates expressions as TLC does:

- `/\`, `\/`, `=>`, `IF`, and `CASE` evaluate only the parts they need, and stop with TLC's
  message when a part is not a boolean.
- An argument of a defined operator is evaluated when the body first uses it, so
  `F(x) == TRUE` accepts `F(1 \div 0)`.
- `f[x]` for a function written `[x \in S |-> e]` or defined `f[x \in S] == e` evaluates `e` for
  that `x` only, which recursive functions need, and prints `[... |-> <expression ...>]` when
  applied outside its domain. Elsewhere a function is computed for its whole domain.
- The operators TLC implements in Java across `Naturals`, `Integers`, `FiniteSets` (`Cardinality`,
  `IsFiniteSet`), `Sequences` (including `SelectSeq`), `Bags` (`EmptyBag`, `IsABag`,
  `BagCardinality`, `BagIn`, `CopiesIn`, `(+)`, `(-)`, `BagUnion`, `\sqsubseteq`, `BagOfAll`,
  `BagToSet`, `SetToBag`), `TLC` (including `Permutations`, `SortSeq`, `Any`, `TLCEval`, `TLCGet`,
  `TLCSet`, `RandomElement`, `JavaTime`), `TLCExt` (`AssertError`, `TLCGetOrDefault`, `TLCNoOp`,
  `TLCModelValue`, `TLCFP`, `TLCEvalDefinition`), `Json` (`ToJson`, `ToJsonArray`,
  `ToJsonObject`), and `Randomization` (`RandomSubset`, `RandomSetOfSubsets`) run as earnest's own
  code with TLC's messages. An assertion error inside a registered Java override wraps in TLC's
  method header; TLC always loads its `Integers` class, which serves `Naturals` too.
- Unbounded quantifiers (`\A x : P`, `\E x : P`) and unbounded `CHOOSE` (`CHOOSE x : P`) lower
  so standard modules such as `Reals` and `TLCExt` load cleanly, and report TLC's located fault
  when evaluated. Decimal literals report TLC's real-number refusal.
- Strings are interned in TLC's order: the configuration first, then each module's names in the
  order SANY parses the modules, then string literals as each definition is reached.
- `INSTANCE M WITH ...`, `LOCAL INSTANCE M WITH ...`, parameterized instances, `LET` instances,
  nested submodules, chained qualified names (`M!N!F`), and module-qualified operators (`M!Op`)
  work across expressions, states, and `SPECIFICATION` formulas.
- `SUBSET S`, `[S -> T]`, `[a : S]`, and `S \X T` stay unlisted until they must be listed, as
  TLC keeps them; `\cup`, `\cap`, and `\` are listed at once only when a set given by its
  elements or an interval allows it, and `UNION` only when every set in it is given by its
  elements. `S \subseteq T` reports TLC's located fault when `S` cannot be listed. `Nat`, `Int`,
  `STRING`, `Any`, and `Seq(S)` answer only membership; `Any` contains every value and refuses
  comparison and equality. Each prints, compares, and fails as in TLC, including the lists TLC
  prints for small lazy sets.

## Not yet here

- source locations for counterexample actions and action composition (`\cdot`),
- `{x \in S : P}` and `[x \in S |-> e]` over a set that cannot be listed, such as `Nat`, which
  TLC keeps lazy,
- `TLCGet("config")`, `TLCExt!Trace` and `TLCExt!PickSuccessor`, and community-module Java
  overrides outside the standard modules listed above (such as `IOUtils`, `CSV`, and `SVG`).
