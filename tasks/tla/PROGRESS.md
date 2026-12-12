# Native TLA+ checker evidence

These measurements use PR [#200](https://github.com/cpeaustriajc/earnest/pull/200),
the tlaplus revision and JAR in [README.md](README.md), Java 21 and FP64 index 71.
The cloud machine has a four-core CPU quota and 16 GiB of memory. Run the commands
in the README from the repository root.

## Counting unsupported runs

Earlier regression reports counted Restrict because both implementations
exited 255 and printed the same refusal. That is not a supported model.
The historical local totals below exclude that row from the numerator
and retain it in the denominator. The archived baseline output was 22/22
before this correction. The upstream inventory already classified exit
255 as incomplete. At `5c557286` Earnest began evaluating the boxed state
guard. Restrict has only the initial state 0. Its only proposed transition
leads to 1, which the guard excludes, so Earnest reports a deadlock.
The Java refusal still prevents a differential match.

## Reproduced baseline

At `5c0721ea`, the selected 87 upstream comparisons and 21/22 local regression
comparisons matched. All 192 enumerated two-state safety models agreed with Java
and the independent reachability calculation. The four collision cases met the
independent expectations. The Rust runs passed 102 ordinary checker tests, nine CLI
tests and three external fixture tests, including the independent 1,152-case
two-state liveness and fairness calculation.

The fixture files contain 3,119 SANY records and 826 configuration records. The
SANY records comprise 1,088 accepted modules, 452 parse failures, 1,565 semantic
failures and 14 skips. Skips provide no evidence. The syntax and resolution tests
compare different subsets as described in the README.

## Changes and focused checks

| Commit | Evidence |
|---|---|
| `9bda5e3f` | Validating scalar substitutions before assumptions makes TLCGetNamedUndefined fail with 151. |
| `cb2e0a35` | Locked Serde packages moved from 1.0.229 to 1.0.230 and serde_json from 1.0.154 to 1.0.157. Cargo deny passed the existing policies. |
| `386c04d7` | TLCGetLevel reports deadlock and a false postcondition with coverage off. ViewMap checks the counterexample action metadata. ActionContext and SpecDetails exercise the records separately. |
| `b7264745`, `f6461a26` | Resolution rejects duplicate record fields and invalid named HIDE facts. Configuration validation catches missing assignments and circular substitutions. Recursive expansion still has bounds. |
| `8efd6428`, `a9e1a136` | ConstantContextTLCCache and CacheKeys exercise reuse, including two distinct keys with equal fingerprints. State-dependent entries include the current state. Github648 still differs in graph counts. |
| `96ba79d0`, `cbcb11c2`, `94ec9382` | ModuleSemanticsAssume no longer attempts a 68,719,476,672-byte allocation. Quantified products and intervals can yield early witnesses. Deadlines interrupt candidate generation. |
| `4e7c3367` | RandomSubsetSetOfFcns explores 1,000 distinct functions sampled from a billion. RandomSubset, RandomSubsetNext and RandomSubsetNextTuples reach the same invariant violation as Java but differ in trace or counts. |
| `f2ea5643` | Both engines refuse suite/testfoo with 150 before exploration. The runner leaves this diagnostic unclassified. |
| `22bec046` | suite/test45 evaluates nested recursive applications without recursively forcing every sibling. All twelve upstream assertions hold. |
| `1f82e7ed` | Sampling domains normalize overlapping union members. Interrupted searches can release long predicate lists iteratively. |
| `7caf91f4` | MinimalSetOfNextStates generates 57 states by default and 71 under `-nowarning`. Both engines count seven distinct states in each mode. |
| `2541a5f2`, `cacb3bde` | Cycle reconstruction retains a witness for eventualities pending at the loop anchor while avoiding an extra step in Github1389ViolatedC. |
| `86591ecc` | Isolated temporal checks on partial graphs detect the fair 0–1 cycle in TESpecTest/TESpecLassoTest after 2,048 generated states and 1,025 distinct states. Both engines exit 13. Their counts differ. |
| `78b0827b`, `36d16dec` | NormalizationAssume completes. AliasLasso checks the context of the action returning to a visited state. |
| `125796ab`, `150b4f6c` | Simulating Count with three traces, depth 2 and seed 1 agrees on seven generated states. |
| `e60d75d4` | pcal/Bakery generates 1,183 states and visits 668 at depth 41. The counts for InCS and ChooseNumber are 113 and 180. |
| `bab29bc9` | Binding next-state variables inside an instance fixes suite/test55 and Github817c/d. The README derives the result for the new test57 disagreement independently. |
| `b757e678`, `81a7d76a` | Validate constant predicates, levels and missing actions, including configuration overrides. |
| `c457fdb6`, `453f2460` | FilteredMembership and InfiniteFunctions cover membership, DOMAIN and nested updates without enumerating infinite domains. suite/test3 completes all 22 assertions. |
| `1e7552e2`, `8a640cad` | suite/test204 and test205 accept the operator spellings. Mutual recursion in test202 completes all three assertions. |
| `4835a688`, `fd138560` | Check named theorems against the actual specification. The second change rejects invalid theorem names inside LET, operator arguments and bounded quantifiers. |
| `00beb6c8` | EarlySpec reads action and initial predicate names before exploration. TLCSet now reports the false assumption at line 6, columns 8–204 when coverage is off. |
| `3efd3603` | LiveStats checks counters during breadth-first search. The checker rejects reads of pending counts within a batch to avoid false passes. |
| `9ea7e043` | Sample Linux process address-space usage when the soft limit is finite. Stop exploration as incomplete when usage reaches 15/16 of that limit. |
| `f1c0b7c3` | DomainNormalization requires direct lookup and EXCEPT to work with mixed keys. Observing DOMAIN normalizes the keys and reports the comparison error. |
| `edd88e6c` | Power sets support indexed enumeration. A unit test compares every subset of bases of sizes 0 through 9 with the original enumeration order. A deadline interrupts generation over a billion subsets. |
| `1aed0810`, `2a0699fc` | Capture and Overlay exercise nested function updates, including `@` under prime. A billion-element image and function table each stopped as incomplete under 128 MiB. |
| `48c02196` | Nested filters and record fields keep membership tests finite. suite/test12 and test13 complete 23 and 11 assertions respectively. |
| `bdc987d3`, `69292efb`, `c0cb2131` | Check safety properties before a later deadlock can hide the first failing transition. Tests cover known and excluded successors, operator arguments, specification implications, mixed temporal conjuncts and bounded universal properties. |
| `b6200db6` | The simulation CLI and configuration record accept the signed 64-bit minimum and reject values above the signed maximum. |
| `85048321` | suite/test52 accepts unary operator arguments and visits two states at depth two. |
| `0b416018`, `356d77ca` | The README derives the independent results for EnabledArgument, IgnoredArgument and UnaryInstance. A cache regression test also checks a parameterized instance whose operator depends on the current state. |
| `bed577a6`, `93a5f588` | Stream power sets into FP64 and poll the deadline during nested fingerprinting. Tests cover large intervals and nested subsets in both state and cache keys. |
| `19888c74`, `95f41974` | Check an override that starts using an ignored parameter and expose worker integer registers through `TLCGet("all")`. |
| `fc3ba56d`, `2cb6616f` | Defer singleton property bounds containing infinite functions and filters. Reuse demanded constant LET definitions without forcing unused expressions. |
| `9c7ba1fe`, `594bf2a2` | Normalize all-integer sets in signed order and propagate constraints through forwarded higher-order arguments. |
| `5197768d`, `1168f400` | Bind indexed relations during state generation. Limit recursive configuration overrides. The README distinguishes IndexedAction from IndexedNext. |
| `ccfdf4d6`, `67b1070c` | Bind adjacent recursive LET groups and resolve their levels to a fixed point. RecursiveCache reproduced a false pass when a forward reference hid a state dependency from TLCEval. Both engines now report the transition from FALSE to TRUE. |
| `0e3702ee` | Check string concatenation, Tail and SubSeq including supplementary Unicode characters. Slices producing unpaired surrogates remain unsupported. |
| `f93d29a8` | Constant Boolean filters can return the empty set or the entire domain without enumeration. The README derives EmptyFilter independently. |
| `bb7e870a` | Preserve proof-step selectors, resolve SUFFICES declarations after their subproof and keep proof axioms out of runtime assumption checks. |

## Corpus scope

[upstream.tsv](upstream.tsv) contains the bounded inventory at `5c0721ea`. Of 612 standalone
configurations, 336 matched the selected CLI fields, 137 differed, 95 were incomplete,
43 were unclassified and one lacked a resolved sibling module (`pcal/ULBakery.cfg`).
That run used six seconds per process and three jobs. The inventory records the
observed result of the CLI invocation. Constructor hints may describe a different
upstream test setup. Multiple configurations can exercise one module.
A CLI match can include agreement on a rejected specification. Do not add these
counts to the selected suite or to independent checks.

[rechecks.tsv](rechecks.tsv) uses the same configurations, modules and flags.
The intermediate run used the constant-cache implementation from `8efd6428`
with two jobs and a 12-second timeout. It retained all 336 baseline matches.
There were 350 CLI matches (210 with both engines exiting zero), 131 differences,
82 incomplete comparisons, 48 unclassified outcomes and one unresolved module.
Java timed out in 16 rows and Earnest in 34. Twelve native processes aborted,
including the interval, product, nested recursion and filename cases fixed later.
The longer timeout and competing build jobs affect the totals.

The second snapshot in the same file uses `7caf91f4` with the original six-second
limit and three jobs. The counts columns show generated/distinct/queued and depth.

| Snapshot | CLI matches | Differences | Incomplete | Unclassified | Unresolved |
|---|---:|---:|---:|---:|---:|
| Baseline, 6 seconds | 336 | 137 | 95 | 43 | 1 |
| Intermediate, 12 seconds | 350 | 131 | 82 | 48 | 1 |
| Follow-up, 6 seconds | 348 | 129 | 83 | 51 | 1 |
| `bab29bc9`, 6 seconds | 360 | 133 | 67 | 51 | 1 |
| `4835a688`, 6 seconds | 388 | 117 | 52 | 54 | 1 |
| `85048321`, 6 seconds | 402 | 102 | 54 | 53 | 1 |
| `0e3702ee`, 6 seconds | 409 | 96 | 52 | 54 | 1 |
| `ef5fdf7a`, 6 seconds | 415 | 87 | 57 | 52 | 1 |
| `3b34414e`, 6 seconds | 424 | 84 | 50 | 53 | 1 |
| `6c1e0319`, 6 seconds | 426 | 80 | 52 | 53 | 1 |
| `a45b0682`, 6 seconds | 430 | 70 | 48 | 63 | 1 |
| `f50cd067`, 6 seconds | 428 | 67 | 51 | 65 | 1 |
| `ebf5becc`, 6 seconds | 429 | 68 | 50 | 64 | 1 |
| `1776b9bf`, 6 seconds | 431 | 66 | 49 | 65 | 1 |
| `2f703cfd`, 6 seconds | 431 | 64 | 51 | 65 | 1 |
| `15288671`, 6 seconds | 437 | 61 | 48 | 65 | 1 |
| `3fa945e4`, 6 seconds | 443 | 71 | 58 | 39 | 1 |

Of those 348 matches, 209 had two zero exits. The follow-up retained 335 of the
336 baseline matches. Java timed out on the remaining TreeBarrier case. In an
isolated 45-second retry both engines generated 5,414 states, visited 2,095 and
reported depth 106. The timeout remains in the table. Across the follow-up, Java
timed out in 33 rows and Earnest in 42. Three native allocations failed under
the address-space limit in EWD840/MC, TESpecTest/TESpecLassoTest and
examples/SpanningTree/SpanTreeTest5Nodes. The lasso example has an unbounded
counter and an immediate fair cycle between 0 and 1. Waiting for the entire
reachable graph before checking liveness cannot discover it in finite time.

The follow-up had five zero native exits against completed nonzero Java exits.
They comprise Github742 and the four symmetry cases below. Examples in the other direction
include NormalizationAssume, RandomElementXandY, pcal/Bakery, suite/test55 and
symmetry/UnsymmetricMCB. The last case uses an invalid symmetry declaration.
The README gives the independent counterexample.

At `bab29bc9`, the same three-job sweep retained 347 of 348 previous matches
and added 13. Of the 360 matches, 218 had two zero exits. Both checkers reported
the BusyLeadsToRdy violation in MCWriteThroughCache. Early cycle detection changed
the native counts to 4,678 generated and 1,546 distinct at depth 8, compared with
28,170 generated and 5,196 distinct at depth 18 for Java. This remains a difference.
Java timed out 13 times and Earnest 32 times. Native processes aborted under
the 1 GiB address-space limit on EWD840/MC, checkpoint/InfiniteStateSpace and
examples/SpanningTree/SpanTreeTest5Nodes.

Among rows classified as different, six had a zero native exit and a nonzero
Java exit. These were Github742, the four symmetry cases and suite/test57.
There were 32 differences with the opposite exit pattern. A nonzero exit can
indicate an evaluation or configuration failure. The table records the diagnostics
and counts separately. On that revision, all 87 selected comparisons and 25/26
local comparisons matched. The four collision cases, 192 safety cases, 12,288
three-state temporal cases with 8,880 checked traces and both independent symmetry
suites (five and two cases) met their expectations.

The `4835a688` run retained 359 of 360 previous matches and added 29.
All 14 Github1394 configurations matched. The harness now compares the
theorem name and directive on configuration rejection. Of 388 matches, 237
had two zero exits. The six native-only zero exits above remained, and 19
differences had a zero Java exit and nonzero native exit. Java timed out
13 times and Earnest 29 times. All three allocation failures recurred.
NormalizationAssume regressed at line 83. The focused rerun after `f1c0b7c3`
passes, and the original failure remains in the snapshot.

The selected run at `4835a688` matched 87 upstream and 33/34 local cases. All
192 safety cases, four collision checks, 12,288 temporal cases, 8,880 trace
checks and both symmetry suites met the independent expectations. The
checker test run at `edd88e6c` passed 130 ordinary Rust tests plus three
external fixture tests. These results exclude CLI integration tests.

At `edd88e6c`, three isolated native retries used the same 1 GiB limit with
a 20-second timeout. The checkpoint model stopped at 2,097,280 distinct states.
EWD840/MC stopped while generating the initial batch. Both returned 75 with
an explicit incomplete diagnostic. SpanTreeTest5Nodes reached the timeout while
filtering a power set of size 4,294,967,296. No process aborted in this retry.
All three comparisons remain incomplete. Linux memory checks sample virtual
size and cannot guarantee recovery from a single large allocation.

The `85048321` sweep retained 386 of the previous 388 matches and added 16.
Of 402 matches, 242 had two zero exits. The comparison now checks the names
and traces of initial and action property failures. Both engines found the
BasicMultiTrace action violation after 12 generated and 12 distinct states,
with nine queued at depth three. They also agreed on its evaluation-error
variant, DoInitFunctorProperty, LetDef1Boxedb and gh1134/MCa.

Java timed out 13 times and Earnest 31 times. No native process aborted.
The two lost matches were native timeouts. Separate 45-second retries with
the same 1 GiB native limit matched Github1445h at 32,776 generated and 16,392
distinct states. Bug279/InitStateBug stopped at the memory limit. The table
retains both timeouts. Among the 102 differences, five had a zero native exit
against a nonzero Java exit (suite/test57 and the four symmetry cases), and
13 had the opposite pattern. Github742 remains incomplete because of Java's
formula size limit.

In a separate 45-second comparison at `93a5f588`, Bug279/InitStateBug matched
with exit 11, three generated and three distinct states at depth three.
Github1445f, h, j and k each matched with 32,776 generated and 16,392 distinct
states at depth two. These follow-ups do not change the six-second inventory.

The `0e3702ee` run retained 398 matches and added 11. Of 409 matches,
247 had two zero exits. Java timed out in 18 rows, Earnest in 33. There
were no native aborts. Compilation and repository checks overlapped parts
of the sweep. The four lost matches were native timeouts on EnvironmentController
and FastMutexWithGoto2 and timeouts in both engines on TreeBarrier and test27.
Among the differences, five native-only zero exits were suite/test57 and the
four symmetry cases. Eight Java-only zero exits included RandomElementXandY,
whose independent draws produced different transitions across runs.

With 45 seconds per process, all four timeout retries and Github1445h
matched at `0e3702ee`. The largest retry, test27, generated 1,109,824
states, visited 63,504 and reached depth seven.

At `bb7e870a`, a separate 45-second retry matched suite/test207. Both
engines now report the VoteProof/MC temporal violation at depth five, but
Java generated 42,659 states and Earnest 12,451 before reporting it. This
remains a mismatch. The property is `TRUE ~> FALSE`, so any infinite
behavior including stuttering refutes it.

## Independent checks and reference limits

See the README for the fingerprint and symmetry proofs. The symmetry run checks
five models including FairPair, with the reduction both on and off. The concrete
and reduced distinct counts are 2 and 1 for FairPair and April22MC, 4 and 2 for
April29dMC, 12 and 6 for May09dMC and 631 and 363 for NQ/MC.

Github1389StateGuard and Github1389Loops both exit 255 in each engine. Java
overflows its stack. Earnest rejects recursive expansion. Both diagnostic
differences remain outside the match count.

In Github742 the initial value is Boolean and every step preserves that fact.
The reference implementation refuses the 36 fairness conjuncts with exit 255.
The smaller [ManyFair](divergences/ManyFair.tla) example repeats a strong fairness
condition 33 times. Repeating a conjunct leaves its meaning unchanged. From
either Boolean value a change is always enabled, so fairness forces infinitely
many changes. Both values recur and the variable cannot settle on TRUE.
The reference build rejects both properties for exceeding its formula size limit.
Earnest returns 0 for Both and 13 for Settles, showing the alternating cycle.

```sh
target/release/tlc tasks/tla/divergences/ManyFair
target/release/tlc -config Settles.cfg tasks/tla/divergences/ManyFair
```

## Counterexample audit

The independent [three-state check](three_state.py) found 96 invalid loops at
`7caf91f4`. The verdicts themselves agreed in all 12,288 combinations. One
example starts at 0, moves to 1 and then 2, and lets 2 return to 0 or 1. Under
weak or strong fairness for steps into 2, the property that the system eventually
stays in {1, 2} is false. The loop 1, 2, 1 printed by the old checker stays
inside the goal forever. The counterexample must visit 0 infinitely often.

The product search checked eventualities at the root of a strongly connected
component but could begin its loop at a fairness witness. If that witness has a
pending eventuality that the root has already discharged, the reconstructed loop
now visits the root. The first repair visited it unconditionally. That passed
the generated matrix but produced an unnecessary stuttering step and failed the
Github1389ViolatedC postcondition in the selected suite (86/87). The narrower
condition restores the required two-state loop.

At `cacb3bde` the matrix passed 12,288/12,288, including validation of 8,880
counterexample traces. The other 3,408 inputs had no violation. These are
native checks against a graph calculation, separate from the Java comparisons.
The two invalid-reduction checks passed alongside the five recurrence checks.

## Final focused checks

The release build at `cacb3bde` matched 87/87 selected upstream cases and
24/25 regressions. A separate single-job follow-up at 45 seconds per process
matched all ten cases listed below. These overlap the inventory.

- ConstantContextTLCCache, Github1389ViolatedC, MinimalSetOfNextStates
- ModuleSemanticsAssume, RandomSubsetSetOfFcns, TLCGetLevel
- TLCGetNamedUndefined, ViewMap, pcal/TreeBarrier and suite/test45

The 192 safety checks and four collision checks passed on the build with the
first cycle repair. The subsequent change only affects temporal loop selection.
The final focused Rust runs passed 117 ordinary checker tests and the three
external fixture tests. All ten CLI integration tests passed. The two-state
liveness calculation runs inside the Rust tests.

The stricter trace parser at `80dcb62e` also passed all 12,288 cases, including
8,880 checked traces. It requires consecutive state numbers and a single valid
assignment for each state.

At `bb7e870a`, 157 Rust checker tests passed including the three external
fixtures. The release build matched 87/87 selected upstream comparisons,
62/63 regressions and 4/4 independent collision expectations. The three-state
oracle passed all 12,288 cases with 8,880 verified traces. The repository
`just check` command passed again with two proofs verified and zero errors.

## Repository validation

`just check` passed at `98da388f`, including the locked dependency checks,
Clippy, tests, docs, Verus and `earnest verify --no-cache tasks/models`.
Verus reported two verified and zero errors. With the earlier November 29
`vstd`, the December 6 verifier failed on the specification for
`Eq::assert_fields_are_eq` in the library. Matching `vstd` and its macros to
`0.0.0-2026-12-06-0432` resolved that failure without adding proof assumptions
or changing dependency policies. These verification results apply to the
repository's existing proofs. They establish no general proof of TLA+ parity.

## Native TLA+ benchmarks

The README timing command launched each engine five times per model in
alternating order with a 60-second timeout. Every trial matched. These are
wall-clock medians in seconds including startup. The baseline binary was
remeasured on the same machine after the updated binary.

| Model | Java paired with baseline | Earnest `5c0721ea` | Java paired with update | Earnest `cacb3bde` |
|---|---:|---:|---:|---:|
| Count | 0.7646 | 0.0028 | 0.9121 | 0.0021 |
| Fair | 0.8443 | 0.0021 | 0.8097 | 0.0025 |
| Ring | 1.3568 | 0.7128 | 1.4105 | 0.7150 |

The updated Ring run completed 1.97 times as fast as its Java reference.
The native medians differ by 0.0022 seconds across revisions, too little
evidence to infer a throughput improvement. The demonstrated resource gains
are on large sparse domains. A separate Linux `wait4` measurement of Ring
at `7caf91f4` recorded peak resident sizes of 140,916 KiB for Earnest and
403,708 KiB for Java. Both generated 1,000,001 states and visited 1,000,000.
No exported-model or general Earnest verifier benchmarks are included.

At `0e3702ee` the same five-run command measured Count at 0.7907 seconds
Java and 0.0018 native, Fair at 0.8100 and 0.0018, and Ring at 1.3346 and
0.9153 (1.46 times as fast). Ring was slower than the earlier native runs.
The measurements do not isolate the cost of individual changes.

Under a 1 GiB address-space limit, one native run of Bug279/InitStateBug
at `85048321` stopped incomplete in 4.4545 seconds with 477,680 KiB peak
resident memory. Streaming subset fingerprints at `bed577a6` reached the
deadlock in 0.2317 seconds with 9,216 KiB peak resident memory. Both numbers
come from Linux `wait4`. Only the second run finished the search.

## Streaming search

At `591fc12e`, breadth-first and iterative-deepening searches check each
generated state before resuming the generator. LiveSiblings reads the
updated distinct count on a later branch. Both engines generated five
states and visited three at depth two. EarlyFailure reports the invariant
violation before evaluating division by zero on a later branch. An exit
request in a state check also stops generation. Simulation still collects
candidates before sampling.

At `d8329447`, a successor invariant evaluation error retains the target
state. The Java and native runs of InvariantError both returned 76 with a
two-state trace and the same division-by-zero message. The comparison
harness initially marked the result unclassified. At `6c9d989a` it checks
the invariant name, cause and trace.

The release build at `f4b356fa` matched 87/87 selected upstream cases and
65/66 regressions. It passed 4/4 collision checks, 192/192 two-state safety
checks, all 12,288 three-state cases with 8,880 verified traces, five
symmetry checks and two checks of invalid symmetry declarations.
The 162 Rust tests include three external fixtures and the independent
1,152-case two-state liveness test. `just check` passed with two proofs
verified and zero errors.

The state-limit regression checks initial and successor generation over
`1..2147483647`. With a limit of three states, the fourth candidate stops
the search as incomplete. A separate Linux memory experiment used the same
domain and invariant `x = 0` with a 128 MiB address-space limit. In the first
run `Init` chose from the entire domain. In the second it assigned zero and
`Next` chose from the domain. At `bb7e870a` both stopped at the memory limit
with exit 75. Peak resident memory from `wait4` was 106,912 and 90,180 KiB.
At `f4b356fa` both reached the violation at `x = 1` with exit 12 and
9,216 KiB peak resident memory. These are single native observations.

The five-run alternating release medians at `f4b356fa` were 0.8032 seconds
Java and 0.0035 native on Count, 0.7962 and 0.0023 on Fair, and 1.3411 and
0.9660 on Ring (1.39 times as fast). Before boxing the shared runtime the
streaming build at `d8329447` took 1.2153 seconds on Ring against Java's
1.4455 seconds. Both streaming revisions were slower on Ring than the
0.9153-second native median before streaming.

## Overrides, assertions and FP64

The `ef5fdf7a` sweep selected polynomial 71 in both engines. Earlier sweeps
set it only in Java. Of 612 rows, 415 matched on CLI observations, including
245 with two zero exits. This retained 404 matches and added 11, including
CyclicRedefineInstance, suite/test207 and four worker assertion cases.
Java timed out on 21 rows and Earnest on 36. Builds overlapped this sweep.
Four previous matches (Github1445b, f, j and k) timed out and matched on
individual 45-second retries. The table keeps the original outcomes.

EWD998/EWD998Chan lost a counts match. Both exit zero on the explicit
`TLCSet("exit", TLCGet("distinct") > 500)` request. Earnest stops as soon
as it admits state 501, with 1,679 generated and 283 queued. Java stops at
502 distinct, 1,686 generated and 284 queued. The difference persisted on
retry. Immediate cancellation avoids enumerating an arbitrarily large
remainder of the action. Neither result establishes exhaustive safety.

All 131 polynomial indices reproduced the reference integer fingerprints.
The CLI tests check Unicode collisions at 0, 1, 71 and 130. Five alternating
release runs at `ef5fdf7a` measured Java/native medians in seconds of
0.7705/0.0022 for Count, 0.8483/0.0023 for Fair and 1.6464/1.2294 for Ring.

## Seeded search, simulation and temporal witnesses

At `1ec979e0`, 87 selected upstream and 77/78 local comparisons matched. The
two-state safety sweep matched 192/192, the three-state run met 12,288/12,288
expectations and checked 8,880 traces, and the independent checks passed for
four collisions and both symmetry groups of five and two models. Six local
seeded traces used two different FP64 indices. Two additional tests force
violations on the first draw. At seed 0 the initial value is 131,625,186
after binary64 rounding and the mixed draw gives `<<{6}, 60>>`.

At `aa149e55`, assumption evaluation failures retained the cause while
reporting exit 10 and message 2105. Isolated retries agreed on status and
source span for Github179a and suite/etest12 through etest15. Comparing
the first line of the cause left differences for Github179a and etest15.
The three other retries matched. These retries do not change the snapshot.

The reviewer found that simulation could skip a violation when checking the
first candidate changed a register used to generate the second. In SimRegister
the original trace ended successfully with two generated states. At `12761e3a`
the invariant on state 1 updates register 0, enabling state 2, which violates
the invariant. Java and Earnest both report three generated states and exit 12.
The level-dependent conditional in LevelGuard previously passed. At `892c1ebc`
it fails on the stuttering behavior at the initial state, matching Java.

The `9e2940c5` release build matched 87/87 selected upstream and 80/81 local
cases. Five alternating runs measured Java/native medians of 0.9232/0.0022
seconds for Count, 0.7516/0.0018 for Fair and 1.4045/0.9083 for Ring. Ring
was 1.55 times as fast natively on this run. The focused Rust run passed
167 tests including three external fixtures. The CLI integration run passed
16 tests. Separate checks cover subset cardinality and the final target of
a finite temporal action violation. See [the reproducers](README.md#check-a-finite-action-witness).

At the same revision 192/192 two-state models matched. All 12,288
three-state expectations held with 8,880 witnesses checked. The four
collision expectations and both symmetry groups (5/5 and 2/2) passed.
The full repository check passed at `9e2940c5`, including dependency
policy, verifier, model and documentation checks.

## Sampling actions at `2d3f9deb`

SimChoice has three starting states, two enabled actions and one disabled
alternative. Before action selection, simulation generated 10 states and
took a different path than Java at each of three seeds. Both now generate
seven states and print the same path. SimBound has two constant quantifier
domains with six assignments. It generated 14 states before `2d3f9deb` and
now generates five, matching Java on counts and paths at 1, −5 and 417.

The 87 selected upstream and 86/87 local comparisons matched. The 192 two-state
safety models matched, the 12,288 three-state checks verified 8,880 traces,
and all four collision and seven symmetry expectations held. The focused
Rust run passed 168 tests including the external fixtures. The separate
`--seeded` run on the preceding `cab31f9e` build matched four of five
comparisons. RandomElementXandY exposed the reference trace exception
reproduced by [DrawTrace](divergences/DrawTrace.tla). This failure is
excluded from matches even though both processes exited 12.

Five-run release medians in seconds were 0.7614/0.0021 for Count,
0.7568/0.0024 for Fair and 1.5165/0.7970 for Ring (Java/native).
The full repository check passed without policy changes.

## Nested simulation actions and selectors at `3b34414e`

The 612-configuration sweep retained all 415 earlier CLI matches. Of the
424 matches, 251 were pairs of zero exits. The nine additions were five
Github1445 configurations (b, f, h, j and k), suite/etest12 through etest14
and suite/test209. These are observations under a six-second budget with
three jobs and concurrent builds. The remaining 188 rows include 84
differences, 50 incomplete runs, 53 unclassified outcomes and one unresolved
module. Individual outcomes are in [rechecks.tsv](rechecks.tsv).

SimLocal guards against splitting a simulation action on a state-dependent
domain hidden by LET. SimNested checks selection within a quantified
disjunction. Selectors checks selection by position and binder, including
scope inside LET. 89/90 local and 87 selected upstream comparisons matched.
The 192 safety comparisons, 12,288 three-state expectations (8,880 traces),
four collision checks and seven symmetry checks passed. The focused Rust
run passed 170 tests including the external fixtures. The repository check
passed. Five-run Java/native medians in seconds were 0.7479/0.0027 for
Count, 0.8169/0.0020 for Fair and 1.4998/0.9963 for Ring.

## Stored symbolic values and shared modules at `634c86d6`

The selectors in `cffeaf4f` resolve labels inside named module instances and
theorem bodies. At `2166de50` both orders of a shared import resolve before
the target module's exports are fixed. The three separate upstream checks
suite/test206, test209 and test219 matched. The latter two exercise binder
and label selection. A negative Rust test selects FALSE in both import orders.

At `ae46f0e8`, a state can retain a function or filter over a non-enumerable
domain when the configured view has a finite key. Github1487Infinite changed
from an evaluation error to a complete run with 256 generated and distinct
states at depth four, matching Java. DeferredView checks captured values,
function application, domain and filter membership across eight states. Rust
tests check that an EXCEPT update really changes the next state, that a
deadline during application stops the search and that an unprojected value
cannot be silently fingerprinted. At `634c86d6` a repeated update sharing the
previous function twice reaches the expected violation at step 35 without
printing an exponentially large tree.

The selected upstream run matched 86/87. EmptySetEqAssume checks the exact
failure when equality needs to enumerate a filtered domain. The checker
attempted a generic emptiness test. The fix in `9061ea48` matched the original
case and the smaller FilterEnumeration model on the `59e640eb` build.
VariableSpec matched the declaration location and configuration error at
that revision as well. The original 612-row snapshot remains unchanged.

At `634c86d6`, 91/92 local comparisons and 192 two-state comparisons
matched. All 12,288 independent three-state expectations held, with 8,880
verified traces. The four collision and seven symmetry checks passed.
The seeded run matched 4/5, with the known RandomElementXandY reference
exception. The focused Rust run passed 175 tests including external
fixtures and `just check` passed. Five-run medians in seconds for Java/native
were 0.7886/0.0022 for Count, 0.8165/0.0026 for Fair and 1.4272/1.0221 for
Ring.

## State storage at `a18ea5b0`

The native search stores a fixed-size slice of values and one optional
nonzero parent index per state. Successor generation reuses its two working
buffers. The state table still compares all values on fingerprint collisions.

Six single-worker release runs each of Ring at `59e640eb` and `a18ea5b0`
alternated the order of the two binaries. Both generated 1,000,001 states
and found 1,000,000 distinct states each time. The median Linux `wait4`
peak resident sizes were 141,324 and 126,894 KiB, a 10.2% reduction.
Median times including startup were 0.8358 and 0.8596 seconds, a 2.9%
slowdown. Before measuring, the retention criteria were at least 10% lower
peak memory, at most 5% slower and unchanged answers.

The native comparisons matched 87/87 selected cases, 93/94 local cases and
192/192 two-state cases. The independent runs passed 12,288 three-state
expectations with 8,880 verified traces, four fingerprint collision checks
and seven symmetry checks. All 175 focused Rust tests passed.

The separate repository command `just same-answers 59e640eb` found no
differences in 3,108 runs. The big4, c1 and l1 sweeps accounted for 1,200,
792 and 656 runs. The remaining 460 compared model files. This checks
Earnest's other search paths and does not add to the TLA+ coverage totals.

## Higher-order operators and imported theorems at `1e0bd903`

The release binary matched ten isolated upstream configurations. These
were Github715b, Github1487Infinite, LetDef2Boxedb through LetDef2Boxedd
and suite/test51, test206, test209, test216 and test219. They overlap the
corpus. The 95 test messages in test51 also matched line for line. Passing
an implication or conjunction as an operator argument preserves its
short-circuit evaluation. LetDef2Boxedb now reports the action property
def_arg with the transition from TRUE to FALSE. The imported selectors
in test216 reach the same seven states in 28 generated states as Java.

The focused run passed 178 tests. One review case checks an invariant
defined as an alias for a theorem whose body reads `TLCGet("level") = 0`.
At the initial state the level is one. Evaluating the invariant once at
configuration time could discard it. The checker now reports the same
initial violation with and without the alias. Java reports a configuration
error on the alias and an initial violation on the inline expression.

At the same revision 87/87 selected and 96/97 local comparisons matched.
The two-state run matched 192/192. The independent runs verified 12,288
three-state cases, 8,880 witnesses, four collision cases and seven symmetry
cases. Four of five seeded comparisons matched. The other run hit the
known Java trace exception.

## Scheduled checks and module configuration

At `9ea8b626` both engines evaluated a periodic operator at level one and
stopped with exit 10 on FALSE. The model incremented a counter subject to
a universal predicate over 500 integers per transition. The trigger was
time-based. Java had generated 19,367 states with one pending and Earnest
24,716 with none pending. Both skipped the operation on the short
RuntimeHooks search. The focused run passed 180 tests. The selected
comparisons matched 87/87, the two-state cases matched 192/192, and
the 12,288 independent three-state expectations held with 8,880 verified
traces. All collision and symmetry checks passed. The regression run
matched 99/102. The harness did not classify the Java diagnostics for
undefined periodic and reward operators.

At `6c1e0319` the direct reference in LetOverride reads the original
definition from a LET instance. A call through another definition in
the same instance follows the configuration. Both `Read <- [OriginalBody]
Always` and `Read = [OriginalBody] TRUE` produced Java's initial failure
of Original. Before the fix, the checker reported Scope instead. The global
override test QualifiedBody retained its two-state trace. The focused Rust
run passed 181 tests including the three external fixtures.

## Configuration sweep at `6c1e0319` and initial errors at `141a22cd`

The three-job sweep overlapped repository and differential tests. Of 426
CLI matches, 251 had two zero exits. The run retained 418 previous matches
and added Github1487Infinite, Github715b, LetDef2Boxedb and suite tests
27, 51, 206, 216 and 219. Six previous matches timed out. Separate retries
with a 45-second limit matched for all six. Github1445 variants f, h, i, j
and k generated 32,776 states each with 16,392 distinct. EnvironmentController
in detector_chan96 generated 4,317 with 1,042 distinct. The raw table keeps
the timeouts. Java timed out in 18 rows and Earnest in 34. The five native
zero exits against completed nonzero Java exits were suite/test57 and the
four symmetry cases. ValueSemanticsAssume differed in the opposite direction.
`just check` passed at `6c1e0319`.

At `141a22cd`, Github696 matched Java's exit 75, initial state and typed
model-value diagnostic. The domain lookup now compares keys in the same
direction as TLC. A failure on the second initial candidate retained two
generated and one distinct state for a constraint, two distinct for an
invariant. The focused Rust run passed 182 tests. Selected cases matched
87/87, safety 192/192 and regressions 106/108. The extended comparison
caught an extra error prefix in ActionEvaluation, corrected at `cf1be082`.
The independent checks passed 4 collision cases, 12,288 temporal cases
with 8,880 verified traces and both symmetry groups (5 and 2). Ten
targeted upstream cases matched, including all 95 print lines of suite/test51.
The seeded group matched 4/5 with Java failing internally on RandomElementXandY.
Five-run release medians in seconds including startup were 0.8268 Java
and 0.0029 native for Count, 0.7867 and 0.0024 for Fair, and 1.9412 and
1.6128 for Ring. These measurements are separate from the controlled
alternating storage experiment above.

A review suggested polling after a final expansion without successors.
In a direct test, Java finished a 12-second final transition without
running the false periodic hook. ModelChecker.doPeriodicWork waits for
the queue to suspend before running the check. Earnest now polls at
breadth-first expansion boundaries. The same test with an unguarded
universal quantifier exposed a separate stack overflow.

## Universal actions at `6af8b168`

The release build matched 87/87 selected cases, 108/109 regressions,
192/192 safety cases and ten targeted upstream cases. All 12,288 independent
temporal verdicts, 8,880 traces, four collision checks and seven symmetry
checks passed. The seeded comparison remained at 4/5. All 188 focused Rust
tests passed. Repository lint found a long CLI reporting function, split
in `bc90b706`.

A universal predicate over 30 million integers followed by FALSE used
to abort with stack overflow. With deadlock checking off the new traversal
finished with one generated and one distinct state. The reference also
overflowed its stack. A smaller example that checks variable bindings is
[UniversalActions](regressions/UniversalActions.tla). Review found guards
that exceeded the first prototype's recursion limit, a malformed tuple
missed by early termination and a deferred override that could loop.
The Rust tests now exercise all three. Pending alternatives preserve the
order of nested existential choices and repeated successor emissions.

## Temporal premises and finite counterexamples

[Restricted](divergences/Restricted.tla) leaves x unchanged forever.
The eventuality in Spec requires x to reach 1. The only admissible behavior
therefore starts and stays at 1. Java reports the initial candidate 0 as
a counterexample to Safe and Start. It accepts Later, equivalent to Safe
on these constant behaviors. The Fair variant requires weak fairness for
a move that is enabled at 0 but cannot occur under Next, so it also
excludes the constant 0 behavior. Removing the premise makes 0 a valid
counterexample to all three properties.

Earnest checks PROPERTY against the temporal premises before reporting
a violation. When the only premises are fairness on the full next-state
action without constraints, every prefix can be extended fairly. The
checker can still test safety during generation in that case. Configured
INVARIANT checks retain their reachability meaning. Temporal quantifier
compilation shares a budget of 4,096 choices per product construction and
polls the deadline. An expansion refusal is incomplete coverage.

Independent two-state checks cover three nonempty initial sets, sixteen
transition relations and four eventuality targets for each of three
properties. All 576 verdicts passed. The 272 violating traces start in
the initial set, follow allowed or stuttering steps, reach the required
target and falsify the property. These include 80 initial failures, 108
invariant failures and 84 action failures. The focused Rust run passed
191 tests including the external fixtures.

## Sweep and timing at `a45b0682`

The 612-case sweep retained 425 of the previous 426 CLI matches. Four
previous timeouts completed (Github1445h, i, j and EnvironmentController)
and Github696 matched. Among 430 matches, 255 had two zero exits. Java
timed out in 14 rows and Earnest in 31. Eleven prior differences in
counts and depth moved to unclassified after initial error handling changed.
The table does not count an unrecognized diagnostic as a match.

The five native-only successful exits among differences were suite/test57
and the same four symmetry cases. Java alone exited successfully for
RandomElementXandY, ValueSemanticsAssume and symmetry/UnsymmetricMCB.
The prior match lost on Github1394l reported the same violating state but
checked it as a temporal property one expansion later. The instance
renaming check in `5c557286` restores the initial safety classification
for an unchanged next-state action with shared substitutions.

`just check` passed. The selected suite matched 87/87, regressions 108/109
and two-state safety 192/192. Collision checks passed 4/4, the independent
three-state suite passed 12,288/12,288 with 8,880 verified traces and the
symmetry suites passed 5/5 and 2/2. The five-run release medians in seconds
including startup were Count 0.7497 Java and 0.0021 native, Fair 0.8383
and 0.0023, Ring 1.4186 and 0.9881.

## Temporal branches and specification guards

At `d6c09c8a` [Branches](divergences/Branches.tla) checks a conditional
under a temporal box. Weak fairness forces a move from 0 to 1. At 0 the
first branch requires eventual 1. At 1 every suffix stays at 1 and the
second branch divides 1 by 1. Java reported division by zero evaluating
the unreachable state branch. Earnest accepts Lazy and Switch, reports
a loop at 1 for Wrong and diagnoses the missing case at 1 for Partial.
Java rejects the temporal CASE formulas. The independent temporal guard
suite passed 768 combinations of two-state relations, nonempty initial
sets, targets and four properties. TemporalCondition separately checks
Java's stuttering trace for the failing temporal IF.

At `5c557286` [StateGuard](divergences/StateGuard.tla) restricts both
initial and successor states to 0 and 1. All four transitions are legal
between them. The run generates six states including the two initial
ones and visits two. A specification guard can exclude the only step
that would satisfy fairness, so the presence of such a guard disables
the early safety check under fairness. In Github525 Java rejects the
boxed state formula. Earnest finds a deadlock at 2 because Next requires
3 there and the specification requires x below 3. With deadlock checking
off, fairness makes a suffix staying at 2 impossible.

At `1def37aa` the focused Rust tests passed 198/198. Review exposed a
division by zero on a branch excluded only by a future fairness obligation.
The temporal product now carries the error of a guarded state predicate
until it finds an accepting continuation. Removing fairness in the test
makes the error observable again. Nested identity guards avoid compiling
both polarities at every level. Temporal CASE guards still need OTHER.
Unselected branches can still incur compilation work and resource limits.

## Instance levels, proof scope and witness comparisons

At `1d835a89`, named INSTANCE arguments affect the selected definition,
including when an operator is passed through WITH. A primed argument to a
parameter used under UNCHANGED is invalid. A parameter ignored by the
selected definition does not raise its level. SANY accepts two additional
substitutions that fail when expanded directly. With Read equal to y,
instantiating y with ENABLED z and choosing z equal to []x yields ENABLED
([]x), which takes an invalid temporal operand. Substituting z' for a
constant y and choosing x' for z yields a double prime. The Rust test
checks both expansions and their valid counterparts.

At `be4a97d5`, suite/test210 and suite/test217 both reached exit 150
during semantic analysis, in agreement with Java. They remain unclassified
because the diagnostics have different formats. The focused test run
passed 204/204 including the three external fixture tests.

`just check` passed at `f50cd067`. With that harness, 87/87 selected comparisons matched, as
did 109/110 regressions (Java refused Restrict) and 192/192 two-state
safety cases. The seeded group matched 4/5 with a Java internal error
in RandomElementXandY. Independent checks passed 4/4 for collisions,
5/5 and 2/2 for symmetry, and 12,288/12,288 for three-state models with
8,880 traces verified. All ten additional checks including suite/test51
matched and its printed test lines agreed. The seven targeted cases
matched Github1394c, Github1394l, Github696 and Github817b. Github525
and both Github1389 recursion refusals still count as incomplete.

Adding `--temporal-traces` to the 16 exit-13 cases in the selected suite
gave 14/16 exact matches on single-line assignments and cycle closure.
Both differing witnesses satisfy their specifications and violate the
reported property.

- Github1389ViolatedC repeats 0, 67 in Java and 0, 1 in Earnest. Both
  cycles take changing steps in 0..99 forever and never reach 99.
- Test3 repeats 0, 2, 0, 1 in Java and 0, 1, 1, 0, 2 in Earnest.
  The extra stutter is legal. Both cycles take infinitely many Next
  steps and visit both 1 and 2 infinitely often, falsifying Prop1.
  Both postconditions reject the selected trace.

Five isolated release runs including startup gave Java and native median
seconds of 0.7649 and 0.0022 for Count, 0.7478 and 0.0018 for Fair, and
1.3642 and 1.2273 for the million-state Ring (1.11×).

## Unfiltered recheck at `f50cd067`

Of 612 cases, 428 matched, including 252 with two zero exits. The sweep
retained 426 of 430 prior matches and added Github1394l and Github1445f.
Java timed out in 20 rows and Earnest in 34. Repeating the four lost
matches one at a time with 45 seconds per process recovered all four.
These results do not replace the raw rows in [rechecks.tsv](rechecks.tsv).

| Configuration | Generated | Distinct | Depth |
| --- | ---: | ---: | ---: |
| Github1445h | 32,776 | 16,392 | 2 |
| pcal/TreeBarrier | 5,414 | 2,095 | 106 |
| suite/test27 | 1,109,824 | 63,504 | 7 |
| symmetry/NoSymmetryLivenessTableauMC | 5,492 | 1,272 | 10 |

The completed differences with a native-only zero exit remain suite/test57
and the four symmetry cases described above. ValueSemanticsAssume and
symmetry/UnsymmetricMCB had Java-only zero exits among the differences.

## Guarded temporal errors

[Coverage](divergences/Coverage.tla) has two reachable states. At
`0f7900d5` the fair version of Partial completed with three generated
and two distinct states. Java refused its temporal CASE with exit 255.
The focused run passed 205/205. Under Base, the behavior that stutters
at zero leaves Partial undefined. A true sibling in Masked must not hide
the missing branch. The same behavior selects a division by zero in Hidden.
Both checks become well defined under Fair. A guarded predicate shares
its observation with the error check within a product transition. The
diagnostic still retains the first error per predicate, which can differ
from the error text on a particular accepting path.

## Qualified operators, reduced traces and state histories

`just check` passed at `0f7900d5` and `ebf5becc`. At the latter revision
the 208 focused Rust tests passed. The selected run matched 87/87,
including 14/16 when also comparing exit-13 cycle assignments and loop
closures. Both trace differences were unchanged. The local run matched
110/111 including the new QualifiedOperator case. Restrict remains a
reference refusal. All 192 two-state safety cases, four collision cases,
seven symmetry checks and 12,288 three-state cases passed, including
8,880 checked traces. The seeded run matched 4/5.

The six-second sweep retained 426 earlier matches and added pcal/TreeBarrier,
suite/test27 and symmetry/NoSymmetryLivenessTableauMC. There were 253
double zero exits among the 429 matches. Java timed out 15 times and
Earnest 33 times. Both lost matches recovered at 45 seconds with one job.
Github1445f generated 32,776 states with 16,392 distinct at depth 2.
EnvironmentController generated 4,317 with 1,042 distinct at depth 19.
The qualified-operator change exposed a missed semantic error in
suite/test212. The old arity error rejected a legal expression before
reaching the illegal substitutions.

At `16f6cf14` a property that holds on every path no longer masks an
undefined temporal premise. The Coverage test confirms both the missing
CASE arm under Base and full coverage under Fair. At `ebf5becc`, a reference
to M!Pick forwards the instance arguments before Pick's own operands.
[QualifiedOperator](regressions/QualifiedOperator.tla) checks module, LET
and nested instances and a definition without its own arguments.
Operator arguments captured by lambdas retain their level restrictions.

At `e4ac30d1`, all 13 DiffTrace cases with `-difftrace` agreed on printed
assignments and temporal loop targets. The 17 CLI tests passed. Full
safety endpoints, alias fallback and repeated alias errors are included.
The reference uses the original predecessor if the current alias returns
a non-record. This can omit a value that changed relative to the previous
displayed alias.

At `d5cbf326`, 212 focused tests passed. Trace follows the concrete path
to the current state. Stored histories keep parent indices and copies of
assigned values. Record construction walks the path when requested.
An alias can read the witness prefix even when its path differs from the
search tree. The temporal product refuses Trace without a concrete path.
[Prefix](divergences/Prefix.tla) and its derivation in the README describe
a reference violation that the native checker does not reproduce.
The docs build passed. Four existing changelog links point at a missing
Quint heading. The updated TLA+ page had no broken links.

At `97540194`, the legal part of suite/test212 and six individually
invalid substitutions agreed with SANY. Both tools reject the original
combined input. The corpus harness leaves shared parse failures unclassified.
The focused tests passed 213/213 including external fixtures. Clippy and
`just check` passed. Selected upstream checks matched 87/87 and local
checks 111/112 (Java refused Restrict). Two-state safety matched 192/192.
DiffTrace matched 13/13 and exact cyclic witnesses 14/16. The seeded suite
matched 4/5 with a reference abort on RandomElementXandY. The ten additional
CLI cases matched, including their checked output. Independent checks passed
4/4 collisions, 5/5 and 2/2 symmetry checks and 12,288/12,288 three-state
cases with 8,880 verified witnesses. Five-run medians including startup
in seconds were 0.7593 Java and 0.0018 native for Count, 0.7929 and 0.0025
for Fair, and 1.2996 and 1.1565 for Ring.

## Deferred simulation effects and temporal cache isolation

At `1776b9bf`, `TLCDefer` runs after the simulator chooses a successor.
Tests cover superseded calls, rejected branches, state constraint levels,
registers, ENABLED, and six seeded transitions across two traces. Both
implementations agree on the six transitions. [Early](divergences/Early.tla)
demonstrates a callback that Java loses when copying a branching state.
The README records the derivation. Simulation still retains eligible
callbacks until the draw. Capturing operator bindings or an instance
substitution returns an unsupported result.

All 218 focused tests and 17 CLI tests passed. Clippy, docs and `just check`
passed. The four existing changelog links still fail the anchor audit.
The selected 87/87, local 111/112, safety 192/192, DiffTrace 13/13, exact
cycles 14/16, seeded 4/5 and ten extra CLI comparisons repeated. So did
the 4 collision cases, 7 symmetry checks and 12,288 three-state cases
with 8,880 verified witnesses. Five-run medians including startup in
seconds were 0.8449 Java and 0.0024 native for Count, 0.8274 and 0.0020
for Fair, and 1.6191 and 0.9354 for Ring. Other jobs overlapped part of
the timing window, so use the earlier isolated run for comparisons.

Review exposed a false pass in the prefix check at 1,024 expansions.
[PrefixCache](regressions/PrefixCache.tla) compares the constant string
"123457" with "765433" at every state. The eventual equality is false
even on the initial stuttering behavior. Java returned 13, while the
native release at `1776b9bf` returned 0. A speculative check populated
a shared LET cache with a string from its private intern table. The real
check reused that identifier for another string. Probes now copy the
cached cells. The regression checks a single state and a path of 1,026
states, and requires a cyclic counterexample in both.

## Initial temporal diagnostics at `a792a668`

The unfiltered run at `1776b9bf` retained 428 CLI matches and added three.
Of 431 matches, 254 were shared zero exits. TLCExtTraceAlias now matches.
Github1445f and EnvironmentController recovered from timeouts. Github1445j
timed out, then matched with 32,776 generated and 16,392 distinct states
at 45 seconds. The rerun does not change the six-second result.
Suite/test212 moved from different to unclassified after both rejected it.

At `a792a668` the new initial check probes state predicates on each
admitted root before checking safety. Action branches wait for a transition.
Guarded errors still require a behavior selecting that branch. Probes
discard results involving runtime effects or new interned strings.
InitialLivenessEvaluationError now agrees on exit 151 and counts 1/1/1.
[InitialTemporal](regressions/InitialTemporal.tla) fails on the second
initial state, before the later invariant violation. An ordinary invariant
reading an unassigned variable still returns 75.

All 221 focused tests and 18 CLI tests passed with Clippy and `just check`.
The original harness classified 112/114 regressions as matches, left
InitialTemporal unclassified and recorded Java's refusal of Restrict.
The reruns repeated 87/87 selected upstream, 192/192 two-state safety,
13/13 DiffTrace, 14/16 exact cyclic traces, 4/5 seeded and 10/10 extra
CLI checks. The independent collision, symmetry and three-state oracles
repeated their previous results. Five-run medians including startup were
0.7549 seconds Java and 0.0021 native for Count, 0.7873 and 0.0022 for Fair,
and 1.6175 and 1.0087 for Ring.

Classifying the exit 151 diagnostic by identifier, exact source location and
failing state gives 113/114 local matches on the same binary. Removing
the initial state or changing the name, line or assignment made the
comparison fail. The reference still refuses Restrict. The upstream
InitialLivenessEvaluationError and its invariant-only control both match.

## Simulation histories, action context and counters

At `46ec451c` the simulator started keeping the incoming action with each
selected state. The first and second branches of a disjunction can now
share the parent expression's start without sharing its end. SimHistory
checks the initial record, earlier states and deferred effects across traces.
Repeated remains a separate stuttering check as described in the README.

This exposed a regression. ActionContext lost a parameter passed through
another call and the upstream ViewMap postcondition failed. The local
run matched 113/115. At `4a474bdd` argument capture follows lazy caller
bindings and rejects observable expressions. Both affected comparisons
matched again. At `4ac9e315` comparing an expression under UNCHANGED
uses the target level for the primed evaluation, including in constraints.
The level increases even when the state variables stay equal.

At `679defc0` SimMetrics checks candidate counts, selected actions,
completed trace lengths and the current and primed action descriptors.
A model reading just the level or statistics can ignore an unused
billion-element operand. At `2f703cfd` Unbounded exercises bare
`-simulate`. The model asks to stop on trace two and both engines
generate five states. Open-ended runs can still accumulate distinct
projections. Extended coverage counters remain unavailable.

The release at `2f703cfd` matched 87/87 selected, 116/117 local
(Restrict refused by Java), 13/13 DiffTrace and 14/16 exact cycles.
Test3 and Github1389ViolatedC retained different witnesses. The seeded
comparisons matched 4/5 with the reference failure in RandomElementXandY.
The ten extra CLI checks matched, as did the three suite
checks (206, 209, 219) and the separate infinite-domain case. The seven targeted reruns
matched four, with Github525 and both Github1389 recursion cases incomplete.
TLCGetLevel, ViewMap and TLCGetNamedUndefined all matched.

The collision checks passed 4/4. All 192 two-state safety cases matched.
The three-state oracle accepted 12,288/12,288 results and verified 8,880
traces. The focused run passed 233 tests including external fixtures,
and 19 CLI tests passed. Focused Clippy, the documentation build and
`just check` passed. Five-run release medians in seconds including startup
were 0.7439 Java and 0.0019 native for Count, 0.7832 and 0.0024 for Fair,
and 1.3769 and 1.0959 for the million-state Ring.

## Unfiltered recheck and parameterized simulation

The three-job, six-second run at `2f703cfd` matched 431 of all 612
configurations, including 253 pairs of zero exits. Of the earlier matches,
429 repeated. Github1445j and InitialLivenessEvaluationError joined them.
Native timeouts on Github1445f and examples/detector_chan96/EnvironmentController
remain in the table. Separate 45-second retries matched at 32,776 generated,
16,392 distinct and depth two for the first, and 4,317 generated, 1,042
distinct and depth 19 for the second. Java timed out in 17 rows and Earnest
in 33. The raw outcomes appear in [rechecks.tsv](rechecks.tsv).

At `48526a93` sampling follows constant calls through aliases and bounded
quantifiers to the selected disjunct. SimBranches previously produced 13
states instead of seven, while a direct state-dependent call could produce
seven instead of 13. All three new action comparisons matched. The debug
run matched 119/120 local comparisons, with Restrict still refused. All
237 focused tests and 19 CLI tests passed, along with focused Clippy.
Review found speculative effects in unused LET domains and a change in
grouping from unrelated local variables. Rust tests cover both. An action
tree with 28 levels of doubled calls reached the explicit group limit
in 0.11 seconds with 22.3 MiB peak RSS on the debug build. This is a
resource refusal, excluded from the success counts.

## Specification actions at `949a6b89`

SpecBranches checks the five distinct descriptors from two disjuncts
at each of two constant bindings and one state-dependent call. Forwarding
a repeated binding adds no duplicate member. The simulated action must
belong to the same set. Review found a false violation when parentheses
around a named action changed only the dynamic source span. Java and
Earnest now use the inner expression. Constant keys other than "spec"
skip descriptor expansion. Unknown register keys still allow it.

The release matched 87/87 selected cases and 120/121 local cases.
Restrict remained the reference refusal. The reruns repeated the exact
cycle, DiffTrace, seeded, CLI, collision, safety, three-state and symmetry
results at `2f703cfd`. Focused Rust tests passed 240/240 and the CLI passed
19/19. Focused Clippy, the docs build and `just check` passed. Five-run
medians in seconds including startup were 0.7620 Java and 0.0020 native
for Count, 0.7745 and 0.0021 for Fair and 1.3528 and 0.8854 for Ring.

## Partial successor diagnostics at `3808e620`

The breadth-first checker counts a proposed incomplete successor once, shows
the partial assignment and leaves it out of storage. PartialSuccessor reaches
a failing branch after another successor was queued. The result is four
generated, three distinct, one queued and depth three. The terminal display
uses `null` for missing assignments and evaluates ALIAS with the partial target.
The tool diagnostic is 2109 and the exit status is 75. The comparator checks
the error text, including the missing names, in addition to counts and trace.
IncompleteNext, IncompleteNextMultipleActions and BasicMultiTrace/MCUnderspecNext
all matched on isolated reruns. Their earlier rows remain unchanged. Debug
comparisons matched 124/125 local cases. Focused tests passed 243/243 and
CLI tests 20/20. Both Clippy runs passed. Rendering a partial state does
not supply a total TLA+ state to counterexample postconditions. Iterative
deepening and simulation still have different error paths.

## Simulation offsets and terminal traces

At `acfe02c2` the simulation worker advances the seeded generator by
`-aril` draws in logarithmic time. All five OffsetTrace runs agreed with
Java. At `15288671` simulation with `-depth -1` retains only the current
state unless the specification needs trace history. VIEW no longer indexes
an expired path after compaction or a restart. ProjectedSimulation with
one trace generated six states in both tools. With two traces and unlimited
depth Java generated eleven before stopping and Earnest stopped at six
on the same error. With two traces of depth four both generated nine.

For the two-state toggle `Init == x=FALSE`, `Next == x'=~x` and invariant
`TLCGet("level") < 500001`, both runs at `15288671` exited 12 with
`-simulate num=1 -seed 1`. Linux wait4 reported 75,904 KiB peak RSS at
depth 500000 and 3,204 KiB at depth −1. Other work ran concurrently.

The release matched 87/87 selected cases, 132/134 regressions (Restrict and
the two-trace count above differed), 192/192 safety cases and 4/5 seeded
cases. RandomElementXandY failed internally in Java. Independent checks
passed for 4/4 collisions, 12,288/12,288 three-state cases including 8,880
validated witnesses, and both symmetry sets (5/5 and 2/2). Reduced traces
matched 13/13 and exact cycles 14/16. Github1389ViolatedC and Test3 chose
different cycles. All 247 focused tests, 22 CLI tests and `just check`
passed. Five-run medians in seconds for Java and Earnest were 0.7667 and
0.0019 for Count, 0.7621 and 0.0020 for Fair, and 1.4462 and 0.9104 for Ring.

The [unfiltered sweep](rechecks.tsv) at `15288671` matched 437/612
configurations, including 255 pairs of zero exits. All 431 previous
matches repeated. IncompleteNext, IncompleteNextMultipleActions and
simulation/BasicMultiTrace/MCUnderspecNext now match after the partial
successor fix. Github1445f, Github1445k and RandomElementXandY also
matched on this run. The time limit and random choices can affect those
rows. With three jobs and a six-second timeout per engine, Java timed
out on 13 inputs and Earnest on 32. Among completed differences, native-only
zero exits remain suite/test57 and the four symmetry cases. Java alone
exited zero on ValueSemanticsAssume and symmetry/UnsymmetricMCB.

## Composite random sampling at `6554bfbf`

The expanded seeded suite matched 35/37, including all eight RandomSubset
and RandomSubsetNextTuples traces that differed before this change. Java
aborted in RandomElementXandY at seeds 1 and 8006642976694192746. A separate
Java probe with a billion-element factor exceeded 4 GiB RSS and was stopped.
The paired ProductDraws comparison uses two factors of size 50,000. The Rust
test also samples the billion-element factor, checks nested function spaces
and covers the two field overflows documented in the README.

The release matched 87/87 selected models, 134/136 regressions, 192/192
safety models and 13/13 reduced traces. Restrict and ProjectedSimulation
at depth −1 still differed. The same two exact cycles differed (14/16).
The three suite models, Github1487Infinite and ten extra CLI cases all
matched. The separate seven-case selection matched four, with Github525
and both recursive guards incomplete. Collision (4/4), symmetry (5/5 and
2/2) and three-state checks (12,288/12,288, 8,880 verified witnesses)
met their independent expectations. All 249 focused and 22 CLI tests,
Clippy and `just check` passed. Five-run Java and native medians were
0.7962 and 0.0037 seconds for Count, 0.7770 and 0.0026 for Fair, and
1.7635 and 1.2750 for Ring. A diagnostic probe overlapped the end of
the timing run, so these timings should be repeated in isolation.

## Partial simulation and iterative traces at `0c4a414e`

All 18 added comparisons matched, including the sampled action name,
assigned and missing primed variables in ALIAS, and the standalone
error at depth −1. The release matched 152/154 local comparisons.
Restrict and the two-trace ProjectedSimulation count still differed.
Focused tests passed 250/250, the CLI passed 22/22, and focused Clippy
and `just check` passed. Isolated five-run medians for Java and Earnest
were 0.8626 and 0.0021 seconds for Count, 0.8145 and 0.0020 for Fair,
and 1.6368 and 1.0770 for the million-state Ring.

A separate ten-run [invariant replay experiment](divergences/InvariantReplay.tla)
matched the five single-successor exits and counts. All five branching cases
differed in distinct counts and four in exit status. See the README for the
reproducer and the independent count check.

## Power-set and union sampling at `19702846`

PowerDraws and SetDraws check the sampled values and the next random
integer. The seeded suite matched 35/37. Both RandomElementXandY reference
aborts remain. The two regression differences were Restrict and the
two-trace ProjectedSimulation count (154/156). The release again matched
87/87 selected, 192/192 two-state safety, 13/13 reduced and 14/16 exact
cycle comparisons. Both recursive diagnostics and Github525 remained
incomplete in the seven-case selection. The other four matched. Ten extra
CLI comparisons matched and the print comparison had no differences.

Independent checks passed for 4/4 collisions, 12,288/12,288 three-state
cases with 8,880 witnesses, and both symmetry sets (5/5 and 2/2).
All 253 focused tests and 22 CLI tests passed, as did focused Clippy,
the documentation build and `just check`. Isolated five-run medians for
Java and Earnest were 0.9069 and 0.0029 seconds for Count, 0.8107 and
0.0022 for Fair, and 1.5357 and 0.9740 for Ring.

## Specification metadata and predicate errors

At `01545017` the specification record includes parameter bindings over
intervals, products and tuple bounds and locations for named specifications
with fairness. A local definition of the interval operator takes precedence.
SpecOperators uses three nonconsecutive members and checks 13 generated and
four distinct states. The selected comparisons matched 87/87 and the local
suite 163/165. Restrict aborted in Java and ProjectedSimulation generated
seven states in Java and six in Earnest. The 256 focused tests, 22 CLI tests,
Clippy, documentation and `just check` passed.

At `be57110b` the checker retains initial candidates on non-Boolean predicates and
reports the predicate span. DoInitFunctorEvalException now matches on the
diagnostic, initial x=1 and counts. DoInitFunctorMinimalErrorStack remains
unclassified. Java names the first argument of > and the source uses >=.
Four of ten new PredicateValues comparisons match. Two differ in Java's
exception wrapper and four simulation runs exit 255 in Java. Native tests
also check the error state and counts independently. All 258 focused tests,
23 CLI tests and focused Clippy passed.

At `be57110b` the selected comparisons matched 87/87 and the local
suite 167/175 with the original diagnostic checks. ProjectedSimulation
generated eleven states in Java and six in Earnest. The seeded runs matched
35/37 with two Java aborts in RandomElementXandY. The independent checks
passed 4/4 collisions, 192/192 safety cases, 12,288/12,288 three-state
cases with 8,880 verified traces and both symmetry suites (5/5 and 2/2).
Difftrace matched 13/13. Strict temporal traces matched 14/16 with different
cycles for Github1389ViolatedC and Test3. The ten extra comparisons matched
with no differences in the checked print lines. The seven-case selection
matched 4/7 with Github525 and both recursive guards incomplete. The suite
and infinite-set probes matched 3/3 and 1/1. The repository check passed.
Isolated five-run medians for Java and Earnest in seconds were 0.7693 and
0.0025 for Count, 0.8192 and 0.0020 for Fair and 1.5143 and 0.9635 for Ring.

Review found that missing spans could drop a type error's candidate and
that multiline initial candidates were being truncated by the comparison.
The follow-up checks the function definition span and tests absent spans
in both breadth-first search and simulation. The runners now share a refusal
check and compare exception wrappers and complete initial candidates.
This exposes differences in EmptySubsetEq and InitialInvariantError that
earlier comparisons missed. Negative diagnostics are CLI observations only.

## Action composition

At `3fa945e4` the stricter harness matched 86/87 selected comparisons.
EmptySubsetEq differs in the exception wrapper. The local result was
167/177. Six Java runs exited 255 including Restrict, two successor
constraints differed in the wrapper, InitialInvariantError differed in
the candidate display and ProjectedSimulation generated eleven states
in Java and six in Earnest. All 259 focused tests, 23 CLI tests, three
runner tests and focused Clippy passed.

The next change evaluates `A \cdot B` with fresh intermediate assignments.
The independent binary relation test checks all 1,024 endpoint pairs across
256 relation pairs, witness multiplicities and 512 enabledness results.
Review probes cover substituted UNCHANGED, 500 universal bindings and
deferred simulation effects with either assignment order. The release
binary prints the pair (1, 2) for a deferred second action when the target
was fixed in advance and 1 for a primed callback in the first action.
The 264 focused tests, 23 CLI tests, three runner tests and Clippy passed.

All nine upstream cdot configurations remain incomplete with default Java.
With the experimental Java option and deadlock checks disabled, both
engines reached four distinct states in ActionCompositionA and B and
found the invariant violation in B. Java counted ten generated states,
Earnest six. The corresponding counts were five and three in
CdotWithContextA through C and nine and five in ChainedCdots.
Both reported one distinct state in ActionCompositionDistributiveB.
For variant A the hidden variables can differ. Earnest produces a partial
successor missing the root x and y and exits 75. Java found no successor.
In CdotWithContextD Earnest reports the initial property violation that
Java misses. See [the minimal examples](README.md#check-action-composition)
for independent reasoning about both disagreements.

## Upstream diagnostic recheck at `3fa945e4`

The [raw sweep](rechecks.tsv) matched 443/612, including 253 with two
zero exits. Of the previous 437 matches, 433 remained. The ten new
matches all concern diagnostics. They cover AS, DoInitFunctorEvalException,
Github687specD, gh1134 MCd and MCf, four unassigned constants in the suite
and testinvalidinvariant. The three etest membership cases 9 through 11
differ because Java prints the argument pair again when reporting the
error. All nine action composition configurations are incomplete.

These three-job runs overlapped builds. Java timed out on 14 rows and
Earnest on 33. The four lost matches were repeated separately at 45 seconds.
Github1445f and Github1445k then matched with 32,776 generated, 16,392
distinct, zero queued and depth two. EmptySubsetEq still differed in the
exception wrapper. RandomElementXandY still found the same violation with
different traces. None of the retries replaces a six-second measurement.

Among completed differences, the native-only zero exits remain suite/test57,
symmetry/April22MC, April29dMC, May09dMC and NQ/MC. The Java-only zero
exits remain ValueSemanticsAssume and symmetry/UnsymmetricMCB.

## Verification at `8eb68f7b`

The composition change retained 86/87 selected matches and 167/177 local
matches with the same exceptions as `3fa945e4`. The strict temporal result
was 14/16 with different cycles for Github1389ViolatedC and Test3, and
difftrace matched 13/13. Independent checks passed 192/192 safety cases,
12,288/12,288 three-state cases with 8,880 verified traces, 4/4 collisions
and both symmetry sets (5/5 and 2/2). Five-run release medians for Java and
Earnest were 0.7605 and 0.0025 seconds for Count, 0.7729 and 0.0022 for
Fair and 1.4898 and 0.9897 for the million-state Ring.

The seeded batch matched 35/37 with the two previously observed Java
aborts in RandomElementXandY. The additional checks matched 10/10 with
no print differences, 3/3 suite cases and 1/1 infinite-domain case.
The seven targeted runs matched 4/7 with Github525 and both recursive
guards incomplete. The documentation build and `just check` passed.

## Sequence sets

EmptySequenceSet and SequenceRelations each visit one state and generate
two under a 1 GiB address-space cap. Reference TLC exits 75 and 10
respectively. The tests cover twelve empty alphabets, four nonempty
controls and all 64 ordered pairs of subsets of a three-element alphabet.
Review found that reducing arbitrary alphabet intersections could force a
comparison between different types or enumerate a nested interval. The
reduction now handles scalar sets and intervals, leaving other intersections
lazy. The empty tuple belongs even to the intersection of sequence sets
over incompatible alphabets. The mixed-type and nested interval checks
pass in both engines. All 266 focused tests including the external fixtures,
23 CLI tests and focused Clippy passed.

## Remaining work

- Reconstruct upstream test setup and flag variants, including simulation, generated
  inputs, library paths and embedded configurations. Repeat large and noisy cases in isolation.
- Inspect verdict differences before tuning diagnostics. Compare full traces, action
  metadata and loop closure, especially with instances, aliases and temporal formulas.
- Extend coverage statistics and specification records, imported cache sites,
  configuration directives and standard modules. Multi-worker search, checkpoint
  recovery and matching the Java simulation choice sequence remain open.
- Bound memory during generation. Simulation checks successors as they arrive but retains
  eligible candidates for a draw and still batches initial states. Pending alternatives can grow with a universal domain,
  and some lazy sets materialize. A time limit cannot interrupt every allocation.
