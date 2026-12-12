# Native TLA+ checker evidence

These measurements use PR [#200](https://github.com/cpeaustriajc/earnest/pull/200),
the tlaplus revision and JAR in [README.md](README.md), Java 21 and FP64 index 71.
The cloud machine has a four-core CPU quota and 16 GiB of memory. Run the commands
in the README from the repository root.

## Reproduced baseline

At `5c0721ea`, the selected 87 upstream comparisons and 22 local regression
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

## Remaining work

- Reconstruct upstream test setup and flag variants, including simulation, generated
  inputs, library paths and embedded configurations. Repeat large and noisy cases in isolation.
- Inspect verdict differences before tuning diagnostics. Compare full traces, action
  metadata and loop closure, especially with instances, aliases and temporal formulas.
- Extend coverage statistics and specification records, imported cache sites,
  configuration directives and standard modules. Multi-worker search, checkpoint
  recovery and multi-trace simulation remain open.
- Bound memory during generation. The checker still collects initial and successor
  batches before distinct-state admission. Universal actions build a list of predicates,
  and some lazy sets materialize. A time limit cannot interrupt every allocation.
