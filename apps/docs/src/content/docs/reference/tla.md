---
title: TLA+ checking, export and confirmation
description: Check a TLA+ module directly or export a model and confirm earnest's state counts and verdicts against TLC, tla-rs or Quint.
---

Every earnest model can be exported as TLA+ so an independent TLA+ checker can confirm the distinct state count and every rule verdict.

## Check a TLA+ module

Run a finite model with its TLC configuration. Earnest reads both files directly without Java.

```sh
earnest check Counter.tla
earnest check Counter.tla --config small.cfg --max-states 10000 --time-limit 30
```

The first command reads `Counter.cfg` beside `Counter.tla`. Earnest looks beside the module for imports. Repeat `--library DIR` to search additional directories in order. Earnest includes the standard modules.

Use `INIT` and `NEXT` or a `SPECIFICATION` such as `Init /\ [][Next]_vars`. Earnest checks assumptions, then explores states breadth first. It checks each `INVARIANT` and reports deadlocks unless the configuration sets `CHECK_DEADLOCK FALSE`. A violation includes the path from an initial state. Use `ALIAS` to choose what each trace step displays.

The result counts generated states before filtering and distinct states after constraints and reductions. When two fingerprints match, Earnest compares the values before merging states. This can reveal violations missed by a fingerprint-only search. `CONSTRAINT` and `ACTION_CONSTRAINT` limit exploration. A successor outside the constraints can still break an invariant. Use `VIEW` or `SYMMETRY` only when the reduction preserves the rules you check.

Use `A \cdot B` to compose two actions into a single step. Earnest generates intermediate assignments with `A` and uses them as inputs to `B`. Only the final successors enter the search. For example, if `x = 0`, the action `(x' = 1) \cdot (x' = 2)` reaches 2 in one step. An invariant that excludes 1 still holds on that path. Assign intermediate variables before reading them in the second action. Earnest cannot infer arbitrary missing values from later predicates.

A state predicate listed under `PROPERTY` applies only to initial states. To check it in every state, list it under `INVARIANT` or use `[]` in the property. Earnest checks action properties of the form `[][A]_vars` on generated transitions, including transitions to known states and successors outside the constraints. A conjunction can combine these checks with liveness properties.

To check a named theorem with `PROPERTY`, use a formula of the form `Spec => P` and configure `SPECIFICATION Spec`. Earnest checks `P` on behaviors of that specification. A theorem cannot serve as the initial predicate or next-state action. Some combinations of nested instances and theorem properties remain unsupported.

For initial, action and liveness properties, Earnest retains concrete states even when a reduction maps them to the same value. The state limit applies to those concrete states. Liveness checks also keep the transitions between them. The distinct count still uses the configured reduction. Earnest checks combinations of `[]`, `<>` and `~>` under weak and strong fairness. A repeating counterexample names the state to return to. Some temporal formulas and untranslated PlusCal remain unsupported.

Use `_PERIODIC` in the configuration to check a predicate that takes no arguments. A false result stops the search with exit code 10. The first check is due after three seconds in breadth-first search and one minute in simulation. Later checks are due one minute apart. A long evaluation can delay a check, and a short search may finish before the first one. Iterative deepening skips periodic checks.

By default, Earnest keeps up to 5,000,000 distinct states with no time limit. It checks elapsed time during expression evaluation and state generation. On Linux with a finite process address-space limit, Earnest also checks virtual memory use during exploration. It can stop early to leave room for error reporting. A large allocation can still fail between checks. Reaching a limit before the search finishes gives an incomplete result. A completed check exits 0, a violation or incomplete search exits 1, and input or evaluation errors exit 2.

For safety checks, you can also choose one of these modes.

| Command | What it checks |
|---|---|
| `earnest check Counter.tla --dfid 20` | Repeats depth-first search up to 20 transitions. A pass requires exploring the entire reachable graph. |
| `earnest check Counter.tla --simulate --depth 100 --seed 0` | Samples one path and prints it. The defaults are 100 transitions and seed 0. Exit 0 covers only that sample. |

## Run with TLC arguments

Build both commands with `cargo build -p earnest-cli --bins`. These invocations run the same native breadth-first search.

```sh
target/debug/tlc -workers 1 -config small.cfg Counter
target/debug/earnest tlc -workers 1 -config small.cfg Counter.tla
```

Use `-simulate num=3 -depth 100 -seed 1` to sample up to three traces. Set `num=1` for one trace. Without `num=N`, `-simulate` keeps starting new traces until a stop request, an error or a violation. The depth limit applies to each trace. In this mode `TLCGet("config").traces` is -1. The `-seed` argument accepts a signed 64-bit integer. With an explicit seed, `-aril 5` skips five random draws before choosing the simulation worker’s seed. A negative offset skips zero draws. The offset appears in the simulation summary. As in TLC 1.8.0, `TLCGet("config").aril` remains the string `"0"`. A violation can stop simulation early. The same seed can produce different choices in Java TLC.

Use `-simulate num=1 -depth -1` to sample until a stop request, a violation, a deadlock or TLC’s maximum depth of 2,147,483,647 transitions. After the initial state, a violation in this mode prints the error state alone. The checker can discard earlier path states unless the model reads history. Distinct states still use memory.

You can also pass `-seed` during model checking. For example, `tlc -seed 1 -fp 71 Counter` fixes the starting seed and the fingerprint polynomial. During breadth-first search, the predecessor fingerprint affects the sequence of draws. `RandomElement`, `RandomSubset` and `RandomSetOfSubsets` share that sequence. A model that samples successors checks only the sampled choices.

Omit `-config` to read `Counter.cfg` beside the module. Use `-deadlock` to disable deadlock checks. This command runs one worker with no state or time limit. Use `earnest check` for bounded searches.

Use `-difftrace` to show only changed assignments after the first state. Breadth-first safety traces also print the final state in full. When an `ALIAS` returns a record, the checker compares its fields by name. It always shows alias evaluation errors.

Use `-dfid <level>` for iterative deepening. Level one is the initial state. If the checker reaches the bound before completing the search, it reports an incomplete result and exits 75. Temporal checks require breadth-first search.

Use `-fp <index>` to select one of TLC’s 131 fingerprint polynomials (0 through 130). The native default is 0. The choice affects state fingerprints, `TLCFP`, `TLCCache` and `TLCGet("config").fingerprint`. Earnest compares values when fingerprints collide.

Earnest checks `ASSUME` and `ASSUMPTION` before exploring states. Like TLC, it trusts declarations marked `AXIOM` without evaluating them. Use `ASSUME` for conditions the checker must verify.

A recursive `LET` group can refer to its enclosing arguments and the current transition. Define the operators immediately after `RECURSIVE` in declaration order. Earnest reports unsupported recursion when a call chain reaches 64 expansions.

For strings, `Len`, `Tail` and `SubSeq` count UTF-16 code units. A slice that splits a surrogate pair is unsupported.

Earnest counts `_POSSIBLE` witnesses before removing duplicate states. It checks state witnesses after state constraints and action witnesses after action constraints. After exploration, `POSTCONDITION` can read `TLCGet("generated")`, `TLCGet("distinct")`, `TLCGet("diameter")`, `TLCGet("queue")` and the witness counts from `_Possible`.

By default, exit 0 means the check passed. With `-continue`, Earnest prints invariant and action property violations as it finds them and keeps exploring. A completed search can then exit 0 even if those checks failed. Deadlocks and failed initial properties still stop the search. Exit 10 covers false assumptions, missing witnesses and failed postconditions. Exit 11 indicates deadlock. Exit 12 covers invariant violations and finite temporal counterexamples. Exit 13 covers initial and action property violations and temporal counterexamples with a cycle. A failed `Assert` during successor generation exits 14. An error evaluating an invariant on a successor exits 76 and includes the failing state in the trace.

Simulation records in `TLCExt!Trace` include an `_action` field with the incoming action name and location. For a call such as `Inc(2)`, the record can also include `context` and `parameters`. A state-dependent argument or an argument that cannot be evaluated safely can leave those fields absent. Earnest keeps repeated states in the simulated prefix. Java TLC compresses finite stuttering steps in this operator.

In simulation, `TLCExt!TLCDefer(expression)` schedules an expression for the selected successor. For example, `TLCDefer(TLCSet(42, x'))` saves the chosen value of `x` for the next step. The last deferred call on a candidate replaces earlier calls. Model checking leaves the expression unevaluated. Deferred calls support value bindings and ordinary expression arguments. Operator bindings and instance substitutions in the captured scope are unsupported.

`TLCExt!Trace` returns a sequence of state records ending at the current state. In a breadth-first search, a stored state has one predecessor path. If a property must distinguish every history reaching the same state, put the relevant history in model variables. Temporal checks that need `Trace` without a concrete path report an unsupported evaluation.

Compatibility is partial. `-tool` frames the main results and traces, with generic action labels. Postconditions can read the numbered states of a counterexample with `TLCExt!ToTrace(CounterExample)`. Action records can include the source span, context and parameter bindings, including on transitions that close a cycle. Implicit stuttering steps can have generic records.

Assumptions and postconditions can inspect `TLCGet("spec")` for simple root definitions with explicit `INIT` and `NEXT` or a formula such as `Init /\ [][Next]_vars`. The `actions` set distinguishes disjuncts by source location. For example, `Next == Step(1) \/ Step(2)` can produce two records with different parameter values. A call such as `Step(x)` with state variable `x` describes the call site without binding `x`. Quantified actions can bind several names over literal sets or integer intervals. For example, `\E i,j \in 1..2: Pair(i,j)` gives four contexts. A tuple pattern such as `\E <<i,j>> \in {<<1,2>>,<<3,4>>}: Pair(i,j)` keeps the two pairs together.

The `temporals` field lists weak and strong fairness assumptions in a conjunction such as `Spec == Init /\ [][Next]_vars /\ WF_vars(Next)`. Each record identifies the source of the fairness expression. The checker limits expansion of nested calls and quantified domains. Coverage counters and some action shapes remain unavailable.

In simulation, `TLCGet("action")` describes the action that produced the current state. Its primed form describes the candidate action. Outside a known action context, including ordinary breadth-first exploration, the placeholder is `UnnamedAction` with zero source coordinates.

Simulation exposes the trace number through `TLCGet("diameter")`. The `TLCGet("stats")` record includes `traces`, `generated`, `behavior`, `duration`, `worker`, `levelmean` and `levelvariance`. The generated count includes every candidate. In a state constraint, `behavior.actions` counts the selected prefix plus the current candidate. Extended counters for distinct states, distinct values and retries have the default value -1.

For breadth-first search, `TLCGet("stats")` includes `worker`, `duration`, `initial`, `generated`, `distinct`, `diameter` and `queue`. Duration is in seconds. Earnest checks each candidate before generating the next one. A later branch of the same action can read counts that include its earlier siblings.

Include every dependency in the key when using `TLCCache(expression, key)`. Reusing a key at the same call site can return the first result. Earnest scopes state-level entries to the current state. Calls inside instances and imported modules can bypass caching.

In-memory exploration accepts `-metadir` without writing a checkpoint. Earnest accepts `-nowarning` and `-noGenerateSpecTE` and writes no trace exploration module.

## Export TLA+

```sh
earnest tla src/cart.model.ts --out build/tla
```

`earnest tla` writes `<Model>.tla` and `<Model>.cfg` into `--out` for each matched model. A model with setups ([TypeScript](/reference/typescript/#setups), [Rust](/reference/rust/#rules-about-runs-witnesses-and-setups)) also gets `<Model>_<setup>.tla` and `<Model>_<setup>.cfg` for each setup: a module of its own, named `<Model>_<setup>`, that is the model's module with the setup's values in `Init`.

## Confirm with TLC or tla-rs

`earnest confirm` exports every matched model, and each setup of a model, runs an external TLA+ checker on each one, and exits `1` if any state count or rule verdict disagrees with `earnest`. Each setup prints its own line, named like `Clock (behind)`.

```sh
earnest confirm --tlc tla2tools.jar
earnest confirm --tla-rs ~/.cargo/bin/tla-rs
earnest confirm --tlc tla2tools.jar --tla-rs ~/.cargo/bin/tla-rs
```

- **`--tlc <jar>`** runs TLC with Java.
- **`--tla-rs <path>`** runs [tla-rs](https://github.com/bbcvc/tla-rs) (crate `tla-tools`, installed via `cargo install tla-tools`), a Rust TLA+ checker that needs no Java.
- Pass both flags to run both checkers on every model. Each model gets one output line per checker, with the `tla-rs` line ending in `(tla-rs)`.
- `--jobs <n>` sets the worker count passed to each checker (`--workers`).
- Because `tla-rs` stops at its first violated invariant, each rule invariant runs in its own invocation. Differences report `tla-rs found` and `tla-rs says`.
- `--tlc` also runs TLC once for each [rule about runs](/reference/typescript/#rules-about-runs), with that rule's property alone, and compares its verdict: `Temporal property Eventually_id was violated.` (or the older `Temporal properties were violated.`) is `broken`, a run with no error is `holds`, and anything else is `unknown`.
- A Quint check can also be set beside Quint's own `quint verify` and `quint test` with `--quint`, which reads the `.qnt` file and so also finds a fault in earnest's reading of it. See [Confirming a check with Quint](/reference/quint/#confirming-a-check-with-quint) for what each confirms; neither is a proof.
- An invariant that reads no variable is judged by TLC before the search; `The invariant of Rule_id is equal to FALSE` is `broken`. `tla-rs` is not run on rules about runs, so `--tla-rs` compares only the state count and the plain rules.

## How models map to TLA+

### Rules and faults

Each rule `id` is exported as an invariant `Rule_id` listed in `<Model>.cfg`:

- A [witness](/reference/typescript/#witnesses) is not exported, and `earnest confirm` leaves it out of the comparison.
- If a rule cannot be evaluated in a state (a fault), `Rule_id` evaluates to `TRUE` in that state, and actions that fault take no step, so TLC counts every reachable state without aborting.
- For any rule that can fault, the module also defines `Judged_id`, which fails in states where the rule has no value.
- `earnest confirm` checks both invariants to derive TLC's verdict: `broken` if `Rule_id` fails, else `unknown` if `Judged_id` fails, else `holds`.
- A Quint variant is the record `[tag |-> "Held", value |-> "a"]`. TLC compares a record's fields in the order it first met their names, and two variants of different tags can hold values TLC can't compare, so a module that writes variants begins with `TagBeforeValue == [tag |-> TRUE, value |-> TRUE]`: TLC then meets `tag` first and tells two variants apart by their tags.
- TLC cannot observe an out-of-range state or an action/end fault that truncated exploration. When `earnest` leaves a rule `unknown` solely for that reason and `Judged_id` holds in TLC, `holds` in TLC still counts as agreement.

### Rules about runs and fairness

A model with a rule about runs ([TypeScript](/reference/typescript/#rules-about-runs), [Rust](/reference/rust/#rules-about-runs-witnesses-and-setups)) also gets a specification and one temporal property per rule. For a model whose action `sync` is fair:

```text
Spec ==
    Init /\ [][Next]_vars /\ WF_vars(Next) /\ WF_vars(Action_sync)

Eventually_syncs ==
    <>(synced)

Eventually_offered ==
    (approved) ~> (offers)
```

- **`Spec`:** `Init`, then `[][Next]_vars`, then `WF_vars(Next)`, which says a run never stops while some action can change the state, then `WF_vars(Action_id)` for each fair action (`fair: true` in TypeScript, `#[action("...", fair)]` in Rust), in declaration order. An action with inputs is one `Action_id` that picks its input with `\E`, so its fairness is fairness of the action as a whole. A step that keeps every variable as it is is stuttering, which `[Next]_vars` allows and weak fairness ignores, as earnest does.
- **Fairness of one argument:** a Quint rule fair to an action given an argument, or over some of the variables, gets a definition `Fair_id_k`, the action with each given input picked from a set of that one value, and its fairness is `WF_<<x, y>>(Fair_id_k)` with the variables the Quint file named, in its order.
- **Properties:** each rule `id` is `Eventually_id`: `<>(reaches)` without `after`, and `(after) ~> (reaches)` with it. A condition that reads no variable is written `vars = vars /\ condition`, because TLC misjudges a temporal property over a constant.
- **Configuration:** `<Model>.cfg` names `SPECIFICATION Spec` in place of `INIT Init` and `NEXT Next`, keeps `CHECK_DEADLOCK FALSE`, lists the invariants, and then one `PROPERTY Eventually_id` line per rule. `earnest confirm` checks the invariants from `INIT Init` and `NEXT Next` as before, and each property alone with `SPECIFICATION Spec`.
- A model without a rule about runs is exported exactly as before, whether or not it has fair actions.

### Quantifier order and short-circuiting

Quantifiers stop at the first item that decides the result in `earnest`, in Node (`every`/`some`), and in Rust (`forall`/`exists`), so a fault on a later item never triggers.

The TLA+ export preserves that exact evaluation order:

- Type quantifiers (`m.forall(T, f)`, `m.exists(T, f)`, `forall::<T>(f)`, `exists::<T>(f)`) walk values in declaration order (`m.oneOf([3, 1, 2])` tries `3`, then `1`, then `2`).
- Sequences and queues walk items in index order.
- Sets walk items in canonical set order (see [Primitives: Set and map ordering](/reference/primitives/#order-of-sets-maps-and-records)).
- For numbers and booleans, the module uses TLC's native order. For text, the module defines `TextRank` (code-point rank across every text in the model). For compound values, the module generates an item-by-item order predicate.

A quantifier body is evaluated only when no earlier item has already decided the quantifier, regardless of TLC's internal iteration order.

## TLC limits

TLC imposes two constraints that the TLA+ export cannot lift:

1. **32-bit integers:** TLC only handles integers from `-2147483648` to `2147483647`.
2. **ASCII text:** TLC treats some non-ASCII strings as equal during state deduplication (for example, `Z` and `Ś` collapse into one state).

When a model declares an integer outside 32 bits, contains non-ASCII text, or computes an integer outside 32 bits during search:

- `earnest tla` prints a warning on stderr for declared values (and notes that runtime overflows are detected only by `earnest confirm`).
- `earnest confirm` prints `cannot` instead of `differs`, prints `TLC can't confirm this model:` with the reason before any differences, and exits `1`. If TLC still matches, the model prints `same`.

These limits apply only to TLC. A model that `tla-rs` cannot confirm prints `differs`, never `cannot`.

## Running the repository confirmation tests

The repository includes optional test suites behind Cargo features:

```sh
cargo test --locked -p earnest_break_it --features tlc --test tlc
cargo test --locked -p earnest_break_it --features tla_rs --test tla_rs
```
