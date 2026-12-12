# TLA+ compared with SANY

Earnest's TLA+ reader (`crates/earnest_tla_syntax`) must read every module SANY reads and refuse
every module SANY refuses. `sany.py` records what SANY says, and two ignored tests compare: `sany`
parses each file, and `sany_names` reads each with the modules it names, resolves its names and
checks its levels.

```sh
python3 -I tasks/tla/sany.py target/sany
EARNEST_TLA_SANY=target/sany/sany.tsv cargo test -p earnest_tla_syntax --test sany --test sany_names -- --ignored
```

The script needs Java and git and takes about 10 minutes on 4 cores. It fetches:

- `tla2tools.jar` from TLC's `v1.8.0` release. That release is rebuilt as TLC changes; the run
  below used the build that reports `Version 2026.12.03.193208`, SHA-256 `05d74114...bb32f63e`.
- [tlaplus/Examples](https://github.com/tlaplus/Examples) at `efba04f`, 433 `.tla` files.
- the tlapm library at `945cbf9` and CommunityModules `202612012002`, on SANY's `TLA-Library`
  path, so the proofs and the community modules the examples use are found.

It runs SANY on the 70 modules of TLC's standard library, CommunityModules and the tlapm
library, on every example, and on three kinds of copies of each example:

- 3 broken copies with one edit each, picked with a fixed seed from a list of edits that remove a
  bracket, swap `/\` and `\/`, chain `=`, repeat an operator, drop a keyword and the like,
- up to 4 copies with a broken name, in `broken-names`: a name used after its definition renamed
  to one never defined, a definition written again before `====`, an operator given one parameter
  more than its calls pass, and a module dropped from `EXTENDS`,
- 3 copies with one definition added before `====`, in `broken-levels`, for each example that
  declares a variable `v`: picked from a list of definitions that SANY refuses for their level,
  such as `[](v' = v)`, `ENABLED [](v = v)`, `ASSUME v = v` or `F(a) == a'` applied to `v'`, and
  some that it reads, such as `[][v' = v]_v /\ WF_v(v' = v)`.

SANY's answer is one of four:

| Verdict | Meaning | Parse must | Names must |
|---|---|---|---|
| `OK` | SANY reads it | read it | read it |
| `FAIL` | SANY can't parse it | refuse it | not compared |
| `SEMANTIC` | SANY parses it and refuses it in its semantic phase | either | refuse it |
| `SKIP` | SANY crashes, or a module it imports is missing | nothing | nothing |

## Results on 2026-12-06

| Files | Verdict | Parse agrees | Names agree |
|---|---|---:|---:|
| Library modules | `OK` | 68 of 68 | 68 of 68 |
| Library modules | `SEMANTIC` | reads 2 of 2 | 2 of 2 |
| Examples | `OK` | 431 of 431 | 431 of 431 |
| Broken copies | `OK` | 294 of 294 | 294 of 294 |
| Broken copies | `FAIL` | 447 of 447 | not compared |
| Broken copies | `SEMANTIC` | reads 28 of 30 | 30 of 30 |
| Copies with a broken name | `OK` | 190 of 190 | 190 of 190 |
| Copies with a broken name | `FAIL` | 5 of 5 | not compared |
| Copies with a broken name | `SEMANTIC` | reads 1,089 of 1,089 | 1,089 of 1,089 |
| Copies with a level edit | `OK` | 105 of 105 | 105 of 105 |
| Copies with a level edit | `SEMANTIC` | reads 444 of 444 | 444 of 444 |
| Examples and copies | `SKIP` | not compared | not compared |

The 14 `SKIP` files are 2 examples that import `Apalache`, copies of them, and 4 copies that crash
SANY or lose an import. The two library modules SANY refuses are tlapm's `BagsTheorems` and
`BagsTheorems_proofs`, which use `Range` and `Seq` without defining them. The two `SEMANTIC`
copies the parser refuses are the known difference in `crates/earnest_tla_syntax/README.md`: an
infix operator written before a bulleted list.

## Configuration files

The script also runs TLC's own configuration reader (`tlc2.tool.impl.ModelConfig`) through
`ConfigDump.java` on every `.cfg` file of the examples and on 3 broken copies of each, with edits
such as a dropped `=`, a repeated `INIT`, a number past 32 bits or an escape in a string. It
writes one line per file to `tlc_config.tsv`: every section, constant, replacement and list as
TLC read them, or `ERROR`.

```sh
EARNEST_TLA_CONFIG=target/sany/tlc_config.tsv cargo test -p earnest_tla_syntax --test tlc_config -- --ignored
```

| Files | TLC | Earnest agrees |
|---|---|---:|
| Examples | reads 243, refuses 2 | 245 of 245 |
| Broken copies | reads 224, refuses 357 | 581 of 581 |

## What is compared

This compares whether a module parses and whether its names resolve, not the error message or
its place. Whether earnest's tree groups each expression as
SANY's does is checked by the tests in `crates/earnest_tla_syntax/tests/parse.rs`, each case
checked against SANY by hand; a comparison with SANY's whole tree comes with the semantic phase.

## Values compared with TLC

`crates/earnest_tla_values/tests/tlc_values.rs` builds values as TLC builds them for a list of
probes and checks that earnest prints, sorts and refuses them as TLC does. `values.py` runs the
same probes through TLC's `PrintT`, one module for the printed values and one for each refusal,
and prints each probe with TLC's answer:

```sh
python3 -I tasks/tla/values.py target/values
```

The strings and names of the probes are interned in the tests in the order TLC first meets them,
since TLC sorts strings by that order.

## Assumptions compared with TLC

`crates/earnest_tla_evaluator/tests/assumptions` holds probe modules, each with the lines TLC
prints while it checks the module's assumptions in the `.out` file beside it. `assumptions.py`
runs every probe through TLC and writes the `.out` files again; `cargo test -p
earnest_tla_evaluator` then compares earnest's lines with them:

```sh
python3 -I tasks/tla/assumptions.py target/assumptions
```

A probe that stops with an error needs a module of its own, as TLC stops at the first assumption
that fails.

## States compared with TLC

`crates/earnest_tla_evaluator/tests/states` holds 48 probe modules with `.cfg` files (19
reachable state graphs and 29 error cases), `BaseVars.tla`, and a `.out` file beside each probe.
`states.py` runs every probe through `tlc2.TLC` and `StateDump.java` to write the `.out` files:

```sh
python3 -I tasks/tla/states.py target/states
```

For each probe with a `.cfg` file, `states.py` copies helper modules without a `.cfg` into a clean
folder and runs `tlc2.TLC` with `-nowarning -noGenerateSpecTE -cleanup -workers 1 -fp 0`:

- When TLC succeeds, `StateDump.java` runs breadth-first search with `FastTool` and `FP64.Init(0)`,
  and confirms its `generated`, `distinct` and `depth` counts match TLC. It writes
  `generated=<N> distinct=<M> depth=<D>`, then sorted `state <16-hex-fingerprint>` blocks (or
  `state <model>` when the `.cfg` assigns model values) with variables ordered lexicographically.
- When TLC stops with an error, `states.py` writes `error` followed by TLC's semantic error
  lines, without nested-position, trace or summary noise.

## Compare the native command with Java TLC

Use a matching tools JAR and tlaplus checkout. The initial comparison used TLC 1.8.0
build 2026.12.11.044615 and tlaplus commit `308bdb6df1b3f4e3cea97d274c9624d41c70d884`.

```sh
cargo build -p earnest-cli --bin tlc
python3 -I tasks/tla/compare.py --jar /path/to/tla2tools.jar \
  --models /path/to/tlaplus/tlatools/org.lamport.tlatools/test-model
```

The runner copies the top-level modules and configurations to a temporary directory.
It passes `-fp 71` to both engines. Earlier snapshots through `0e3702ee`
set this option only on Java. Native runs used index zero. Both are valid
polynomials, but a model can observe the difference through `TLCFP` or
`TLCGet("config").fingerprint`.

The 131 polynomial words come from `tlc2.util.FP64.New()` after
`FP64.Init(index)` in the pinned JAR. The Rust polynomial test compares
each hash of integer 42 against `IntValue.gen(42).fingerPrint(FP64.New())`.
CLI tests also check the low 32 bits of a tuple fingerprint at indices 0, 1,
71 and 130 and require the checker to distinguish "A" from "Ł" at each index.
It runs 87 selected cases with one worker and a 15-second timeout per process.
Use `--case DieHard` or `--case Continue/continue` to repeat one case or `--timeout 60` to allow more time.
Differences, unsupported runs, internal failures and timeouts produce a nonzero exit.
Each difference lists Java first. The regression set includes `Restrict`, where Java
refuses the specification. Its native deadlock is checked independently in Rust.
The refusal stays in the regression denominator and makes that command exit nonzero.

Run `python3 -I tasks/tla/test_compare.py` to check the comparison logic.
Both runners reject unsupported diagnostics and aborted processes. Both
compare multiline initial candidates, unexpected exception wrappers and
printed string pairs at exit 75. EmptySubsetEq has the same membership error
in each engine. Java also reports an unexpected exception and a fingerprint
failure. InitialInvariantError includes the failing candidate only in Earnest.
Keep both differences visible when comparing with earlier measurements.

The comparison covers exit status, selected diagnostics, generated and distinct states,
queue size, depth, single-line safety trace assignments and the argument evaluation
marker in Github1515DoubleEval. Temporal checks compare verdicts without requiring
the same cycle. Add `--temporal-traces` to compare single-line state assignments
and the loop target or stuttering marker as well. This option requires a readable
assignment in each state. It accepts finite witnesses at exit 12 and requires
a valid loop closure at exit 13. Two valid witnesses can differ, so report this stricter
comparison separately from verdicts. Neither mode compares all action labels,
multiline values or full output.


### Compare reduced traces

```sh
python3 -I tasks/tla/compare.py --jar /path/to/tla2tools.jar --models "$models" --binary target/release/tlc --difftrace
```

This runs all 13 selected upstream DiffTrace configurations with `-difftrace`.
It compares assignments and checks temporal loop targets. A state after the
first can have no assignments when its displayed values are unchanged.
The ordinary selected run still compares the full traces.

### Check a temporal CASE without OTHER

[Coverage](divergences/Coverage.tla) starts at zero and can only step to
one or stutter. Under weak fairness the step to one cannot be postponed
forever. The only arm of Partial therefore applies on every fair behavior.
Without fairness the all-zero behavior has no applicable arm. Masked
checks that a true sibling does not hide this missing arm. Hidden uses the
same behavior to expose division by zero. Java TLC refuses the temporal
CASE in Partial, so this is an independent check.

```sh
cargo test --locked -p earnest_tla_evaluator --test search temporal_case_without_other
(cd tasks/tla/divergences && ../../../target/release/tlc -workers 1 -fp 71 Coverage)
```

### Check TLCExt history

[History](regressions/History.tla) has two roots. Each step increases x by one
because the trace before that step has length x + 1. Every record along one
path must have the same root. Stop fails on the second path at x = 3.
In [Prefix](divergences/Prefix.tla), the only possible path is 0, 1, 2, 3.
Both the constraint and the invariant check that the prefix ending at x has
length x + 1. The reference reports an invariant violation at 3 when Next
uses `Len(Trace)`. Replacing that expression with `x + 1` gives the same
steps and removes the reference violation. Earnest accepts both versions.

```sh
target/release/tlc -workers 1 -fp 71 tasks/tla/divergences/Prefix
cargo test --locked -p earnest_tla_evaluator --test search trace_is_the_sequence
```

### Check deferred simulation effects

In [Early](divergences/Early.tla), both assignments to x' extend the
same prefix containing `TLCDefer(PrintT(x'))`. The constraint excludes 1,
so every selected successor has x equal to 2. The contract in TLCExt
schedules the expression when the simulator chooses the successor.
Earnest prints 2. Java prints nothing in this ordering but prints 2 when
the assignment comes first. The reference copies the successor after
emitting the rejected candidate and loses its pending callback.
This is a simulation extension. The TLA+ definition itself returns TRUE.

```sh
target/release/tlc -workers 1 -fp 71 -simulate num=1 -depth 1 -seed 1 tasks/tla/divergences/Early
cargo test --locked -p earnest_tla_evaluator --test search deferred
```

[SimHistory](regressions/SimHistory.tla) is a seeded two-trace comparison.
It checks the initial and incoming action names, source locations, parameter
bindings and the register set by the previous selected transition.

[Repeated](divergences/Repeated.tla) takes two UNCHANGED steps. A three-state
prefix has three occurrences of x equal to zero. The implicit history should
therefore have length three at level three. Java's simulation worker drops
finite stuttering steps from Trace. Its invariant fails at level two, where
the history has length one. Earnest keeps each occurrence and its action.
This difference concerns the history extension. Both behaviors are equivalent
for stuttering-invariant formulas over x.

```sh
target/release/tlc -workers 1 -fp 71 -simulate num=1 -depth 2 -seed 1 tasks/tla/divergences/Repeated
```

### Check every two-state safety model

```sh
python3 -I tasks/tla/compare.py --jar /path/to/tla2tools.jar --two-state
cargo test -p earnest_tla_evaluator --test search two_state_liveness
```

The first command checks 192 models. It combines three nonempty initial sets, 16 directed
graphs and four invariant sets. Deadlock checking is off. Every reachable state is either
initial or one step away, so the runner also computes the verdict directly from these sets.

The Rust test checks eventuality and recurrence for each graph and target set with no
fairness, weak fairness and strong fairness on Next. It uses an independent calculation.
Without fairness a behavior can stutter forever. With either fairness condition, a state
with an outgoing edge to the other state must eventually take that edge if it stays enabled.

### Check three-state stability and counterexamples

```sh
python3 -I tasks/tla/three_state.py --binary target/release/tlc
```

The test checks all 512 directed graphs on three labeled states, starting at
state 0. It combines each graph with eight goal sets and three specifications
without fairness, with weak fairness or with strong fairness for steps into 2.
It checks whether every behavior eventually stays in the goal set. Each
specification allows stuttering and disables deadlock checks.

A violation requires a reachable, strongly connected set of recurring states
containing a state outside the goal. Any such set can be visited repeatedly by
a closed walk, with stuttering allowed for a singleton. If a non-stuttering
progress edge lies inside the set, the walk can include it. Otherwise weak
fairness requires a disabled state in the set and strong fairness requires
every state in the set to disable progress. The script enumerates those sets
directly. For each native violation it also checks the initial value, every
transition, the loop target, fairness on the actual loop and the recurring
value outside the goal.

### Reproduce TLC compatibility cases

```sh
python3 -I tasks/tla/compare.py --jar /path/to/tla2tools.jar --regressions
```

The cases cover invalid predicates, boxed state properties, views, conditional
temporal formulas, seeded simulations with one or more traces, action metadata,
specification records, cache keys, infinite domains and recursive functions. Run
`tlc -simulate num=1 -seed 1 -depth 3 tasks/tla/models/Count` to see the invariant
fail at the constraint boundary. Depth 2 stops before the failure. With the invariant
removed, the same simulation reports a deadlock because no successor satisfies the
constraint. Add `-deadlock` to disable that check. Seeds do not guarantee identical
choices across engines. For single-worker simulation the native checker uses
a separate random stream for choosing a starting state, trying top-level
disjuncts and selecting a successor of the first enabled action. Nested action
groups and quantifiers can still change the choices.

ProjectedSimulation checks simulation with a VIEW and an initial property.
The initial state has `x=0` and every later state has `x=1`. At level six,
`Inv` fails. The single-trace run with `-depth -1` checks the terminal
state and six generated states. The two-trace run with depth four finishes
both paths successfully. With two traces and `-depth -1`, the reference
can generate eleven states. In `SimulationWorker.simulateAndReport` it queues
the first error and starts another trace before the controller interrupts it.
Earnest stops on the first violation without `-continue`. Both detect it
at level six. Keep differences in the generated counts in the comparison.

PredicateValues returns a number where a constraint or invariant requires a
Boolean. The initial errors include the candidate state and the predicate's
source span. For successor constraints Java wraps the type error in an
unexpected exception. Earnest reports the type error directly. The comparison
retains that difference. Java exits 255 in five of the six simulation probes.
The later invariant is the only simulation probe with a comparable verdict.

PartialSuccessor and PartialInline check exit 75 on an incomplete successor.
The comparison checks the action name where applicable, each missing variable,
the parent trace, the partial assignment and the generated, distinct and
queued counts. A missing assignment appears as `null` in the trace. It never
enters the visited set. PartialAlias and PartialAbsent check an alias that
reads an assigned or missing primed variable respectively.

These four models also run with `-dfid 4` and with a single simulation
at seed 5 and depths 5 and −1. Iterative deepening counts the partial
successor and prints the raw path. Simulation counts only complete states.
At depth 5 it renders aliases, while depth −1 shows only the raw error
state. PartialActions checks indirect, quantified and grouped actions with
and without an alias that reads both action names. State headings still
differ. The comparison uses the assignments and diagnostic text.

SpecBindings compares action contexts for shared bounds, negative ranges,
tuple patterns, dependent nested ranges and an empty interval. The empty
case reports a deadlock and keeps a descriptor for the quantified action.
SpecOperators defines its own `..` operator. Its domain `1..3` has members
1, 3 and 7. SpecBounds checks all four contexts from two independent domains and the
source spans of the initial predicate and fairness premises. Three variants
use a named behavior, direct weak and strong fairness, and a named fairness
operator. The comparison checks the postconditions on each run.

SimBranches and SimQuantifiedBranches define two choices for each of two
constant arguments. A seed of 1 selects one branch per step. At depth three
over two traces the initial state and six successors give a generated count
of seven. The invariants also check the formal parameter and the source span
of the selected disjunct. In SimDynamic the argument is the current state.
The simulator checks both successors before selecting one, for 13 generated
states. The action location covers the call.

The simulator can index a flat quantified domain without enumerating it.
Nested alternatives may require separate groups for each binding. More
than 65,536 groups cause an explicit refusal. A branch with a side effect
in its domain must not run that effect just to determine its size. The
Rust test `simulation_leaves_unselected_lazy_domains_unevaluated` uses
`Print(777,{1})` in an unselected LET binding. Java prints 777 during
action discovery. Earnest leaves the unused binding unevaluated.

Run the upstream seeded variants separately with
`python3 -I tasks/tla/compare.py --jar /path/to/tla2tools.jar --models /path/to/test-model --seeded --timeout 45`.
These use one worker and polynomial 71. The original five cases run alongside
eight breadth-first models at seeds 0, 1, −5 and 417. Reference trace
failures in RandomElementXandY count as failed comparisons.

For breadth-first search, `Seeded` compares traces at seeds 1, −5 and 417
with polynomials 0 and 71. `MixedDraw` checks binary64 rounding at an interval
boundary and a shared random stream for `RandomSubset` and `RandomElement`.
Seeded subset sampling follows TLC's index sequence for intervals and listed
sets of up to 2,147,483,647 elements. ProductDraws checks the same sequence
for small record and function spaces and the long-integer stride for larger
products. EmptyFunctionDraws checks the next draw after sampling the unique
function on an empty domain, including when the requested sample size is zero.
SetDraws interleaves set operations with integer draws. PowerDraws checks
the shared sequence for a power set and `RandomSetOfSubsets`, including
probabilities zero and one. Repeated choices in `RandomSetOfSubsets` can
coincide, so its result can have fewer members than the number of draws.

For `RandomSubset(2, SUBSET (1..100))`, Java reports an overflow while
counting the power set. The base has 100 distinct integers, so there are
2^100 possible subsets. For bases of 31 or more elements Earnest samples
membership separately for each element and redraws duplicates to return
the requested number of distinct subsets. The Rust test
`power_set_sampling_preserves_the_requested_cardinality_past_machine_size`
checks 33 draws from this domain. The separate `RandomSetOfSubsets` operator
requires a signed 32-bit base cardinality to compute its probability.

The native sampler decodes an index one field at a time. It can draw from
a finite product even when the product size exceeds a machine word.
With seed 1, evaluate `RandomSubset(3,[a: SUBSET (1..31), b:{0}])` or
`RandomSubset(3,[a:[1..100 -> BOOLEAN]])` in the successor invariant of
ProductDraws. Java reports overflow computing the field size. Each field
has at least three possible values, so both samples exist. Earnest returns
three distinct records. The Rust test
`samples_do_not_materialize_large_record_and_function_spaces` checks size
and membership independently for these kinds of fields. Other lazy set
operations can still require enumeration. Simulation path selection and
seeded sampling of arbitrary sets remain partially compatible.

The upstream suite includes two models that inspect counterexamples in postconditions.
`Github1389Counting` requires a finite trace of ten states. `Github1389ViolatedC`
requires a two-state cycle that returns to the initial state.

To reproduce two diagnostic differences, pass the upstream model directory with
`--models` and add `--module Github1389StateGuard --module Github1389Loops`.
Both checkers exit 255. Java reports a stack overflow. Earnest rejects the recursive
state-dependent guard and bounds recursive expansion. The runner reports both
differences and exits with a nonzero status.

ExitRequest stops exploration with one state still queued.
The `tlc` command follows Java’s exit status. `earnest check` reports an incomplete search.

### Check the scope of ENABLED inside an instance

Run both engines on `BoundScope` in [divergences](divergences), using one worker.
The invariant checks three expressions in order. Earnest finds two distinct
states and exits 0. Java stops on the first state with exit 12. Upstream
`suite/test57` exercises the same disagreement.

In `PairScope`, expand `Can(Separate)` to `ENABLED Separate`. Both expressions
bind the next values of `left` and `right` inside the module. The assignment
`left' = FALSE`, `right' = TRUE` witnesses both. Substituting `flag` for the
two free variables cannot change these bound values. Java gives TRUE for the
direct expression and FALSE for the expansion through `Can`.

In the third expression, the caller passes `Pair!Separate` to `Pair!Can`.
The action has already been instantiated. It requires `flag'` to be both
FALSE and TRUE, so both checkers give FALSE. The invariant requires the
first two results to be true and the third to be false.

### Check the level of a higher-order application

Run [EnabledArgument](divergences/EnabledArgument.tla) with its default
configuration and then with `INVARIANT Direct` in place of `INVARIANT Indirect`.
Expanding `Apply(ENABLED)` gives `ENABLED (x' = x)`. The next value is bound,
so the expression is a state predicate. Choosing the current value for the
next value witnesses it in every state. Earnest checks both versions, generating
two states and visiting one. TLC 1.8.0 accepts Direct but rejects Indirect
with exit 76. Its diagnostic mentions the conservative level calculation.
The optional invariant in upstream suite/test52 exercises the same issue.

In [IgnoredArgument](divergences/IgnoredArgument.tla), `Apply(Ignore, x)`
expands to `Ignore(x)` and then `TRUE`. The assumption is constant. Earnest
accepts it. SANY rejects the assumption as state-level and TLC exits 150.
Both examples test whether an operator's result depends on its operand.
The operator still limits the level of expressions it can accept.

### Pass DOMAIN to an instance

[UnaryInstance](divergences/UnaryInstance.tla) substitutes `DOMAIN` for the
operator parameter of [UnaryModule](divergences/UnaryModule.tla). The domain
of `[i \in BOOLEAN |-> i]` is `BOOLEAN`, so the initial state satisfies the
invariant and the only transition preserves it. Earnest generates two states
and visits one. SANY accepts the modules, then TLC 1.8.0 exits 255 with a
`NullPointerException`. This case is outside the Java match count.

### Index an initial predicate

[IndexedAction](divergences/IndexedAction.tla) defines `Start[i \in 0..1] == x = i`.
Function application gives `Start[0] = (x = 0)`. The initial state is therefore
`x = 0`, and selecting `Step[1]` produces `x = 1`, violating the invariant.
Earnest prints this two-state trace. Java TLC reports an undefined `x` while
evaluating the initial predicate and exits 75. In the
[IndexedNext](regressions/IndexedNext.tla) control, replacing `Start[0]`
with its body makes both engines produce the same counterexample.

### Check a seeded trace independently

[DrawTrace](divergences/DrawTrace.tla) reproduces the reference trace failure
with `-fp 71 -seed 8006642976694192746`. Both engines find a violation of
`x = y`. Java throws a null pointer exception while reconstructing the trace,
so that comparison cannot pass. Earnest shows `(0, 0)` followed by `(1, 0)`.
Independently, hashing two zero integers with polynomial 71 gives
`0x287817d5ec53fb7e`. With this word XORed into the seed, the high bits
of the first and third Java random generator updates are 1 and 0. Each
two-element draw uses the leading bit of a pair of updates. This yields
precisely the printed successor and both components are in the allowed domain.

### Check a finite action witness

[EdgeTarget](divergences/EdgeTarget.tla) uses a disjunction of two identical
boxed actions. The transition from 0 to 1 neither stutters nor satisfies
`x' = 0`. Both disjuncts therefore fail. Java rejects this nesting of action
formulas with exit 255. The native finite counterexample must show both states.

### Check action composition

`A \cdot B` relates two states if there is an intermediate state that
satisfies the first transition from the source and the second to the target.
The native tests check all 256 pairs of binary relations on two values.
They compare the number of witnesses, the truth of each composed transition
and whether each source has any successor. Additional tests cover nested
composition, deferred effects during simulation and universal actions.

Run the following from `tasks/tla/divergences`, with the release binary on
your path and `JAR` set to the absolute path of the pinned TLC jar.

```sh
for model in Middle Joined; do
    tlc -workers 1 -fp 71 "$model"
    java -Dtlc2.tool.impl.Tool.cdot=true -cp "$JAR" tlc2.TLC -workers 1 -fp 71 -noGenerateSpecTE "$model"
done
```

In [Middle](divergences/Middle.tla) the outer `UNCHANGED x` constrains
only the endpoints. From 0, the witness 1 permits a return to 0.
`ENABLED Next` is true. Java's experimental implementation carries the
partial endpoint assignment into the intermediate state and reports a false
invariant violation.

In [Joined](divergences/Joined.tla), [Split](divergences/Split.tla)
has two variables that both map to `z`. Their intermediate values are
bound inside the composition before substitution, as in section 17.8 of
*Specifying Systems*. The pair (0, 1) satisfies the inequality in the second
action, which assigns 1 to both final variables. Earnest finds the violation
at `z=1` and experimental Java reports a deadlock. Moving composition outside
the instance to `M!Left \cdot M!Right` requires a single intermediate value
to equal both 0 and 1. This variant really does deadlock.

Default Java runs refuse action composition. Keep those runs incomplete in
the upstream sweep. The experimental Java flag changes the reference and
its generated counts include intermediate states.

### Check subset cardinality

[SubsetPeriod](divergences/SubsetPeriod.tla) checks `RandomSubset(10, 1..11633913)`
with `-seed 0`. Randomization.tla defines the result by choosing a subset
of cardinality 10. The domain has 9 × 1,292,657 elements. Java picks
1,292,657 as its increment with this seed. Its multiplier is congruent to
1 modulo that prime, so every index has the same residue and at most nine
indices are reachable. The reference exits 10. Earnest skips prime increments
that divide the modulus to preserve a full cycle.

### Stop exploration on an invariant evaluation error

Run [InvariantReplay](divergences/InvariantReplay.tla) with one worker and
its [configuration](divergences/InvariantReplay.cfg). Change `Branching` to
`Single` for the control. Both relations propose 1 first. Evaluating the
invariant there fails. The initial state 0 and the failing state 1 account
for both generated states. With a single initial state, every distinct
state must have been generated at least once.

Both engines exit 76 for Single with each of the five invariants. With
Branching, Java reports two generated and three distinct states. It exits
75 for Compare and Membership, 255 for Divide, 14 for Check and 76 for
FirstOnly. In FirstOnly it also reports one queued state. The reference
`ModelChecker` replays the transition with `CallStackTool` after the error.
During replay the already visited state 1 can be skipped and 2 admitted.
The additional successor changes the diagnostic even though the first
error and trace are unchanged. Earnest stops at 1, reports two generated,
two distinct and none queued, and exits 76 for all ten runs. The upstream
FingerprintExceptionHang and BasicMultiTrace/MCBadInvNonInitState count
and exit differences remain in the inventory.

### Decide a filter without listing its domain

[EmptyFilter](divergences/EmptyFilter.tla) uses `{n \in Nat : FALSE}`.
Membership requires both `n \in Nat` and `FALSE`, so no element qualifies.
The set has cardinality zero, its union with a singleton has cardinality one,
and the union of a family containing only this set is empty. The model checks
these consequences and reaches one stuttering state. Java TLC 1.8.0 reports
an error evaluating `IsFiniteSet` because the domain is infinite. Its upstream
ValueSemanticsAssume checks for that diagnostic with `AssertError`. This row
remains a difference. The Rust test also replaces `FALSE` with `TRUE` to
check the infinite case.

### Check sequence sets with finite alphabets

[EmptySequenceSet](divergences/EmptySequenceSet.tla) starts with a sequence
over the empty set. Every nonempty sequence would need a first element,
so `Seq({}) = {<<>>}`. The only state stutters. Java exits 75 when asked
to enumerate the initial domain. The Rust tests use twelve empty alphabets,
including products, records and function sets. They also require refusal
to enumerate sequences over four nonempty alphabets.

[SequenceRelations](divergences/SequenceRelations.tla) checks all 64 pairs
of subsets of a three-element alphabet. A sequence belongs to both sets
of sequences exactly when every element belongs to both alphabets.
Inclusion of alphabets implies inclusion of their sequence sets. Conversely,
any missing element gives a length-one counterexample. An intersection of
two sequence sets is finite exactly when the alphabets are disjoint.
Java exits 10 on the inclusion assumption. Earnest also checks disjoint
billion-element intervals by comparing their endpoints.

These reductions cover explicit alphabets and intervals. The checker also
recognizes some empty composite alphabets without enumerating their domains.
Other symbolic sets can still require a decision the checker cannot make.

### Check an iterative depth cutoff

Run `tlc -dfid 3 tasks/tla/models/Count` and repeat with `-dfid 4`.
The initial state is level one. At level three the search has reached
`x = 2` without checking its successors. Java exits zero without a
completion message. Earnest reports an incomplete search and exits 75.
At level four, the next state is `x = 3`. The constraint prevents further
exploration from that state, and the invariant must still hold there.
Both engines report the violation with seven generated states and three
distinct states. Only this second run belongs to the regression comparisons.

### Check fingerprint collisions independently

```sh
python3 -I tasks/tla/compare.py --jar /path/to/tla2tools.jar --collisions \
  --models /path/to/tlaplus/tlatools/org.lamport.tlatools/test-model
```

This command runs both checkers and grades Earnest against the states specified in
each model. The four checks are separate from the differential match count.

- In Collision, the only transition from `"A"` leads to `"Ł"`. The invariant requires
  `"A"`, so the checker must report both states in order and exit 12.
- UnicodeStringFingerprint, UnicodeFunctionFingerprint and UnicodeRecordFingerprint
  each specify two initial states. Each state has one self-loop. A complete run
  generates four states and visits two distinct states.

The reference build above visits one distinct state in each case. Earnest retains
TLC’s FP64 values and compares state values whenever fingerprints match.
With `VIEW` or `SYMMETRY`, the comparison uses the projected or canonical values
for the reduced count. Liveness exploration still distinguishes concrete states.

### Exercise universal action generation

UniversalActions checks bindings inside initial and next-state universal
quantifiers. Java and Earnest generate three states and visit two.
The native checker walks the choices in order and stores pending alternatives
on an explicit stack. A guard without alternatives needs only its current
position. Tuple domains are checked for binding errors before evaluation.
Nested searches that introduce new assignments can still hit the expansion
limit. A universal quantifier with many successful disjunctions can produce
exponentially many successors, including duplicates.

### Schedule configuration checks

The checker validates the operators named by `_PERIODIC` and `_RL_REWARD`.
They must be defined and take no arguments. Breadth-first search schedules
the first periodic check three seconds after initialization. Simulation
uses a minute. Subsequent checks run at one-minute intervals. Breadth-first search
polls between state expansions. Simulation also polls between candidates.
A long evaluation can delay the next poll. A false periodic predicate stops the search with exit 10. A short
search may finish before the first check. Iterative deepening does not run
the periodic operator. The available strategies do not use reward-based
action selection.

### Inspect selectors and stored functions

Selectors can name a numbered operand, a label, a binder or a LET definition.
SelectScope uses the same imported definition with two substitutions. Each
selected expression must see the substitution at the call site. A selector
through an unsupported proof step can still stop with a diagnostic.

DeferredView retains a function over Nat and a subset of Int. The view keeps
the offset and the counter, which determine the function and set in this
model. Membership, application, DOMAIN and EXCEPT can use the stored values
without listing the entire domain. The checker can capture value bindings
in a closed body. It rejects runtime-dependent computations, new interned
strings, unresolved substitutions and function arguments that would need
an operator closure. It cannot fingerprint these values or generally decide
equality between two independently constructed functions or predicates.
A temporal search requiring a concrete fingerprint can therefore stop even
with a finite view.

The evaluator limits deferred call nesting to 16 and retained nesting to
64. Capture inspection stops after a million entries. When an expanded
trace value has already reached 16 KiB, the formatter replaces further
deferred subexpressions with an omission marker. An operation that requires
the full text reports an error at that limit.

### Check the upstream configurations

Run on Linux with Java 21 and `prlimit`. The pinned JAR has SHA-256
`f2f243b0a8207e164e7291ef14d0c1fae7be9c7ff00f3b613a72fc407ac4e22a`.

```sh
models=/path/to/tlaplus/tlatools/org.lamport.tlatools/test-model
jar=/path/to/tla2tools.jar
python3 -I tasks/tla/corpus.py --models "$models" --inventory > inventory.tsv
python3 -I tasks/tla/corpus.py --models "$models" --jar "$jar" \
  --binary target/release/tlc --timeout 12 --jobs 2 > results.tsv
```

The runner inventories every standalone `.cfg` under the supplied directory. It copies
sibling modules and configurations into a fresh directory per engine. Each row records
the chosen module, CLI flags, direct imports, Java test constructor hints, status and
first diagnostic from each engine, generated/distinct/queued counts, depth and the
fields that differ. Counts and depth can be blank for incomplete or rejected runs. Imports and constructor
hints come from source scans. Check the upstream test before relying on inferred
module names or flags. The run does not reproduce JUnit setup, generated dependencies,
all flag combinations or configurations embedded in modules.

The runner sets Java's heap to 512 MiB and limits compilation to tier 1. It caps native
address space at 1 GiB and individual output files at 16 MiB. Both engines use one
worker. A nonzero runner status means at least one comparison needs attention.
Keep incomplete runs, unresolved modules and unclassified outcomes in the denominator.
See [the progress record](PROGRESS.md) for snapshots and limitations.

Repeat individual rows with one or more `--configuration` arguments, for example
`--configuration ViewMap.cfg --configuration TLCGetLevel.cfg`. Inspect the
postconditions as well as the exit codes. With coverage off, both engines report
the deadlock and a false postcondition in `TLCGetLevel`.

### Check symmetry and fairness independently

```sh
python3 -I tasks/tla/verify_symmetry.py --models "$models" --jar "$jar" \
  --binary target/release/tlc
```

The runner checks the minimal [FairPair](divergences/FairPair.tla) model and four
upstream cases with and without symmetry. It checks verdicts, distinct counts and
empty queues. The reference build reports temporal violations only with symmetry.
The following arguments establish the expected properties independently.

- In FairPair and April22MC a change to the other value is always enabled. Weak
  fairness requires infinitely many changes, so both values recur. Merging the two
  states can turn a change into a self-loop and lose that distinction.
- In April29dMC fairness forces progress to `y = 1` and then repeated changes of
  `x`. In May09dMC the counter repeatedly advances to five and the reset switches
  `x`. Stuttering cannot satisfy the weak fairness condition indefinitely.
- In NQ/MC a pending enqueue of a `v2` item must finish by weak fairness. Later
  insertions then follow it. There are only two identifiers, so at most one other
  item can precede it or remain unordered with it. The single weakly fair dequeuer
  keeps removing minimal items while the queue is nonempty, eventually removing
  the `v2` item.

### Check an invalid symmetry declaration

Run the same command with `--invalid-reduction` for
[Chosen](divergences/Chosen.tla) and the upstream UnsymmetricMCB.
Each chooses one element from a pair and then selects the other. Those choices
distinguish the elements, so swapping them fails to preserve the transition
relation. Starting at the second element, the cycle through 1 and back changes
the variable on every step and satisfies weak fairness. It never visits 2.

Both engines exhibit that cycle without reduction. With the invalid symmetry
declaration the pinned Java build returns success. Earnest retains concrete
liveness edges, reports the cycle and counts three reduced states. The check
compares both states and the loop target. This is an example of an unsafe model
configuration. Users still need to justify reductions for each specification.

### Time the native checker against TLC

```sh
cargo build --release --locked -p earnest-cli --bin tlc
python3 -I tasks/tla/compare.py --jar /path/to/tla2tools.jar \
  --binary target/release/tlc --models tasks/tla/models \
  --module Count --module Fair --module Ring --runs 5 --timeout 60
```

Each trial launches fresh processes in alternating order. The medians include process startup,
parsing and checking. Every trial must match. Count exercises an invariant failure beyond a
constraint, Fair a weak fairness counterexample and Ring a cycle of one million states.
For other modules supply a directory with the modules and their sibling configurations.
