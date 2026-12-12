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
It fixes Java TLC’s fingerprint polynomial at index 71 for repeatable trace selection.
It runs 87 selected cases with one worker and a 15-second timeout per process.
Use `--case DieHard` or `--case Continue/continue` to repeat one case or `--timeout 60` to allow more time.
Differences and timeouts produce a nonzero exit. Each difference lists Java first.

The comparison covers exit status, selected diagnostics, generated and distinct states,
queue size, depth, single-line safety trace assignments and the argument evaluation
marker in Github1515DoubleEval. Temporal checks compare verdicts without requiring
the same cycle. A match does not establish full output or language compatibility.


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

### Reproduce TLC compatibility cases

```sh
python3 -I tasks/tla/compare.py --jar /path/to/tla2tools.jar --regressions
```

The 22 cases cover invalid predicates, boxed state properties, views, conditional
temporal formulas and single-trace simulations. Run
`tlc -simulate num=1 -seed 1 -depth 3 tasks/tla/models/Count` to see the invariant
fail at the constraint boundary. Depth 2 stops before the failure. With the invariant
removed, the same simulation reports a deadlock because no successor satisfies the
constraint. Add `-deadlock` to disable that check. Seeds do not guarantee identical
choices across engines.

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

### Additional upstream differences

`TLCGetLevel` reaches the same deadlock, but the postcondition reads
`TLCGet("spec")`, which Earnest does not implement. `ViewMap` expects source
locations and parameter bindings in counterexample actions. `TLCGetNamedUndefined`
exposes a difference in when constant substitutions are validated.
Run these with `--module` and the upstream model directory to see the differences.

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
