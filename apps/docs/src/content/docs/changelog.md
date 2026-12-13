---
title: Changelog
description: What changed in the nightly builds of earnest, newest first.
---

Earnest ships as a nightly build of `main`. This page lists what changed, newest first.

## December 2026: 0.5.0

Earnest can check a TLA+ module and its TLC configuration locally with `earnest check`. Use `earnest tlc -workers 1 Module` to run the native checker with TLC-style arguments.

The native TLC preview evaluates initial states, next-state actions, standard modules, module instances and configuration overrides. It supports one worker. Models that rely on other TLC behavior still need verification with upstream TLC.

## December 2026: 0.4.1

- **A check with no start state fails:** a check whose search has actions and no start state, as a Quint `init` whose condition is never true, passed with `0 states`, since every rule holds in no state. It is now `fail` with a `no start` finding (`"kind": "no-start"` in the JSON). A Quint check of runs only is judged as before. See [Findings](/reference/output/).
- **`--time-limit` covers reading a Quint check's runs:** in `earnest verify`, the limit counted only the search, so a check still reading its runs never stopped. It now counts from when earnest starts to read the check: a check still reading at the limit stops, leaves the rest of its runs unplayed and is `unfinished`, with `(time limit of N s)` on its line. A test module of 78 runs with `--time-limit 10` still ran after 60 s; with `--time-limit 2` it now stops after 2.7 s.
- **Runs that repeat one step are read once:** a run such as `init.then(20.reps(_ => apply.expect(checks)))` lowered `apply` and `checks` again in every round and in every run, and compiled the condition again for each step. Earnest now lowers a call to a definition with the same arguments once while it reads runs, plays a step that reads no `reps` index or parameter with the actions made for it the first time, and compiles an `expect` written in one place once. A test module of 78 such runs, which ran past 6 minutes and 17 GB, now passes in 8 s at 1.9 GB (macOS, Apple silicon).
- **A counterexample in a named state:** the Quint reference shows how to require a counterexample in a bug state, with `/// @check broken` on `BugState implies Rule`. See [A counterexample in a named state](/reference/quint/#a-counterexample-in-a-named-state).
- **For programs that use earnest's crates:** `Plan::start`, `Stage::asserts` and `Stage::expect` in `earnest_ir` hold an `Arc<Code>`, so steps that check one condition share it. `earnest_quint::read_runs_until` and `read_viewed_until` read with a deadline, and `ReadInPart::out_of_time` says whether it passed. `earnest_check::time_limit_reason` words a stop by the time limit, and `FindingKind::NoStart` is new.

## December 2026: 0.4.0

:::caution[Breaking changes]
0.4.0 renames `Seq` to `Sequence` in models, and spells out abbreviated names in the Rust API. A model or program written for 0.3 must use the new names: [Upgrade to 0.4.0](/upgrade/0-4/) lists each one.
:::

- **A sequence is written `Sequence`:** in a Rust model, `Seq<T, MAX>` is now `Sequence<T, MAX>` and `Seq::of` is `Sequence::of`. In a TypeScript model, `m.seq` is now `m.sequence`, `m.seqOf` is `m.sequenceOf`, and the `SeqValue` type is `SequenceValue`. A model that uses the old names must be changed to the new ones.
- **Readable names in the Rust API:** names that were abbreviated are now spelled out. A program that builds models through these crates must use the new names: `earnest_ir::Expr` is `Expression`, `Op` is `Operator` (and `SetOp`, `MapOp` and `SeqOp` are `SetOperator`, `MapOperator` and `SequenceOperator`), `Code::expr()` is `Code::expression()`, `earnest_value::Sym` is `Symbol`, `Value::Seq` and `Domain::Seq` are `Value::Sequence` and `Domain::Sequence`, and the `lo` and `hi` fields of `Domain::Int` are `low` and `high`. In `earnest_ast`, the `ty` field of `ShapeKind::Int` and `TermKind::Convert` is `value_type`.
- **Groundwork for earnest's own TLC:** two new crates are the first parts of a TLA+ checker that needs no Java. `earnest_tla_syntax` reads a `.tla` module and its TLC `.cfg` file, resolves names and checks levels as SANY does, and agrees with SANY on all 431 modules of tlaplus/Examples that SANY reads, and on 2,604 broken copies of them. `earnest_tla_values` holds TLC's values, compared, sorted and printed as TLC prints them. The CLI doesn't use them yet.

The CLI and its output work as they did under 0.3.9.

## December 2026: 0.3.9

- **A value that a check binds at many places is prepared once:** when a check hands one worked-out value to a definition at many places, as in an action that passes the same list to a helper nine times, earnest prepared that value again at each place and kept every copy. It now prepares the value once for the actions that are prepared together. A project folder of 53 Quint checks peaks at 107 to 116 MiB for a first run in a Linux container with 2 CPUs, where the code of 0.3.8 peaked at 151 MiB. A newer folder of 51 checks stays at 137 to 144 MiB, because its peak is reached while its files are typechecked. A made-up model of 768 states whose 48 actions each hand one list to a helper at nine places counts 1.12 billion instructions, where it counted 1.16 billion (macOS, 1 worker). A model that binds several values inside a loop can count 0.3% more.
- **A correction to the entry for 0.3.8:** that entry says "No cost where answers do not repeat". Measured after the release, a large action that reads no answer back counts 0.4% more instructions on a model of 3,771 states, and 0.06% more on a model of 102,249 states.

Every check of both folders prints the same verdict and state count as under 0.3.8.

## December 2026: 0.3.8

- **A large action with picked inputs remembers what it offers:** an action of at least 4,096 expression parts whose inputs are picked from sets that depend on the state, as in `nondet t = Trees.filter(u => fruit.get(u) > 0).oneOf()`, no longer runs its guard and its updates again in every state. It remembers what it offers for the values of the fields it reads, and reads that back in a state where those fields hold the same values. A check keeps at most 4 MiB of such answers. A made-up model of 3,771 states with one such action counts 1.24 billion instructions, where it counted 3.02 billion (macOS, 1 worker).
- **No cost where answers do not repeat:** an action that reads back fewer than one answer in eight over its first 4,096 states stops remembering and runs as before. A smaller action, and an action whose fields pack into more than 4 words, runs the code it ran under 0.3.7.

Together, a project folder of 51 Quint checks takes 17.0 to 19.7 s for a first run in a Linux container with 2 CPUs, where 0.3.7 took 22.0 to 24.8 s in the same session, and counts 20% fewer instructions. It peaks at 139 to 143 MiB, where 0.3.7 peaked at 136 to 145 MiB in the same six runs. The older folder of 53 checks takes 34.9 to 42.6 s, where it took 41.9 to 52.3 s, and counts 12% fewer instructions. Every check of both folders prints the same verdict and state count.

## December 2026: 0.3.7

- **A rule about runs is judged from the search's own arrows:** a check with an `eventually` or `leadsTo` rule under `weakFair` no longer runs every action again in every state after its search. The search keeps each arrow with the action that takes it, and the rule is judged from those. A made-up model of 390,625 states with one such rule counts 1.2 billion instructions and peaks at 30 MiB, where it counted 7.2 billion and peaked at 57 MiB.
- **Many rules that share one fairness:** which arrows count for a `weakFair(A, vars)` is worked out once and read by every rule that names it. A made-up model of 27,000 states with 15 rules counts 1.06 billion instructions, where it counted 2.34 billion.
- **A variable typed through a named import:** a check whose module imports one module whole, and types a variable through another module imported under a name (`import Plots as P` with `var bed: P::Bed`), is built from one typecheck. Before, it was typechecked a second time and every module it imports was copied.
- **Fields in Quint's order:** such a check, and a check whose definitions read its variables in another order than it declares them, now lists its fields in the order Quint declares them. This changes the order of the fields in paths and in `--domains` for those checks. Verdicts, state counts and steps stay the same.
- **Less memory while a check is prepared:** the typecheck of a check is read from values in memory, where it was written as JSON text and parsed back, and its tables are moved where they were copied. Two made-up models are prepared with about 21% fewer instructions.

One cost: a made-up model whose rule conditions run on the general path counts 1.1% more instructions than under 0.3.6, at a peak of 99 MiB, where it peaked at 133 MiB.

Together, a project folder of 51 Quint checks peaks at 140 to 199 MiB for a first run in a Linux container with 2 CPUs, where 0.3.6 peaked at 357 MiB, and counts 26% fewer instructions. The peak moves from run to run with which two checks run at the same time: 9 of 12 runs peaked at 152 MiB or less. The older folder of 53 checks peaks at 141 to 153 MiB, where it peaked at 178 MiB, and counts 14% fewer instructions. Every check of both folders keeps its verdict and state count.

## December 2026: 0.3.6

- **A run over each member of a set:** a run written as a `forall` over a set with a chain as its body, such as `Set(0, 1).forall(n => initAt(n).then(heat).expect(level == n + 1))`, is played once for each member and gets the verdict that `quint test` gives. Before, the whole check was `unreadable`. A broken run names the member it broke for. The body must start with an action that gives every variable a value without reading one, as `init` does. See [A run over each member of a set](/reference/quint/#a-run-over-each-member-of-a-set).
- **A check is prepared with less work:** a Quint check typechecks once before its search, where it typechecked twice. A made-up module of 121 actions and 20 runs is prepared with 7.8 billion instructions, where it took 14.5 billion.
- **A long block of `val` lines is read once:** a block of `val` lines that ends in an infix value was read again for each way to end the earlier lines. A made-up action with 20 lines of the form `val v = a + n` is read in 0.01 s, where it took 11.2 s.
- **A fold that adds to its total grows it in place:** `map`, `mapBy` and a `foldl` with `append` no longer copy the whole set, list or map at each item. A made-up model of 262,982 states counts 20% fewer instructions with 1 worker.
- **A long list of values is searched through a hash map:** a field that holds one of more than 16 listed values gets the code of a new value from a hash map while a check is prepared, where each value was compared in turn.

Together, the project folder of 53 Quint checks takes about a fifth less time for a first run: 31 to 32 s, where 0.3.5 took 40 to 42 s. Both were run in turn in a Linux container with 2 CPUs, on a machine that was busier than for the 0.3.5 figures below. The peak stays at 179 MiB. The 7 checks of the folder that were `unreadable` for a run over a set now pass, and every other check keeps its verdict and state count.

## December 2026: 0.3.5

- **A cached Quint file is not parsed:** a Quint file whose own text, and the text of every file it imports directly or through another file, is unchanged is reported `(cached)` with no parse of it. Before, earnest parsed, typechecked and read every model before it looked in the cache. A project folder of 53 Quint checks with every result cached takes under 10 ms and 5 MiB, where it took 2.5 s and 274 MiB (macOS, 2 workers). After an edit to its most imported file, 46 of the 53 checks stay cached and 7 are checked again. A made-up module of 121 actions and 20 runs is reported from the cache in 5 ms and 3 MiB, where it took 0.79 s and 229 MiB.
- **Cache entries in CI:** the entries are in `.earnest/files`. They are tied to the full path of the working folder, the build, `--max-states`, `--time-limit` and `--domains`. In CI, restore `.earnest/` at the same path between runs. A pull request that changes no model then costs a few milliseconds, and one that changes a model checks again only the checks that can read the changed file. `--rule` and a folder with an old `earnest.quint.json` still read every file.
- **A fold shared by several actions is worked out once:** a fold that several actions of a model read with the same input values is worked out once for each state and read back by the others. The same project folder takes 28 s and 179 MiB for a first run in a Linux container with 2 CPUs, where 0.3.4 took 35 s and 253 MiB, with the same verdict and state count for every check.
- **Almost no cost where no fold is shared:** a model in which no two actions share a fold is kept as before. A made-up model of 100,000 states counts 0.5% more instructions than under 0.3.4, and a made-up model of 262,982 states runs 3 to 4% longer by the clock.

## December 2026: 0.3.4

- **Unmarked Quint files are not parsed:** a `.qnt` file in a searched folder that holds no mark, and that no marked file imports, is no longer parsed. A mistake in such a file is no longer reported as `unreadable`, so a folder whose only problem was that file exits 0 where it exited 1. The file is still read when it is named on the command line, imported by a marked file, or named by an old `earnest.quint.json`.
- **Unbounded integers in `--domains`:** `--domains` reports an integer with no proven bound as `guessed`, and names the action whose update has no bound. Such an integer is stored in a guessed range of 65,536 values, so its record keeps packed rows. A value outside the range is still checked, with the same states and verdicts. A made-up model of 994,978 states with one unbounded count in a record takes 0.9 s and 153 MiB, where it took 5.4 s and 693 MiB.
- **A value read many times is held once:** a `val` or an argument that is read many times is held in one slot. A made-up chain of 14 values takes 11 MiB and 0.02 s, where it took 6,260 MiB and 84 s.
- **One model out of a folder:** selecting one model out of a folder of 43 files takes 0.3 s and 45 MiB, where it took 2 to 3 s and 480 MiB.
- **A fold is worked out once:** a folded list held in a `val` is folded once for each combination of inputs. A made-up model of 262,982 states takes 3.0 s of CPU, where it took 9.8 s.

Together, a project folder of 53 Quint checks finishes in 35 to 52 s at a peak of 253 MiB, where 0.3.3 took 705 s and 3,681 MiB, with the same verdict and state count for every check. The owner measured this in a Linux container with 2 CPUs and 7 GiB.

## December 2026: 0.3.3

A Quint check built from the typecheck no longer copies every id's type for each instance it reaches. It copies no module of a setup it does not reach. A check of runs only that reaches five instances of a spec with a 200-variant `match` now peaks at 92 MiB, where it took 1,671 MiB. A setup checked beside its sibling setups takes what it takes alone: 91 MiB, where it took 1,333 MiB. The checks built are the same.

## December 2026: 0.3.2 hotfix

- **Plain imported Quint test modules:** a check module that only imports plain test modules (which import a spec with variables and no constants) now builds and plays every `run` with `quintName`, matching `quint test`.
- **Empty runs fail by default:** `earnest verify` now exits `1` when zero models are checked, unless `--allow-empty` is passed.
- **Multiple alternate-start `broken` marks in JSON:** each Quint check in a file now tracks its own position, so two alternate-start `@check broken` marks both keep `"expected": "broken"` in `--json`.
- **Lazy Quint setup selection and bounded verify memory:** `--model` and `--rule` select Quint setups before typechecking, compiling, or reading any of them, and `earnest verify` streams Quint setups with compact cache fingerprints so compiled JSON and IR models are freed as each search finishes.
- **Quint domain inference and `--domains` report:** domain inference now reads `!=` guards with threshold widening and unrolls `foldl`/`fold` over finite lists and sets to preserve length bounds. `earnest verify --domains` reports each field's domain, why a bound is missing, and whether storage and actions use packed rows (in both text and `--json`).

## December 2026: Quint models run on packed rows

The Quint reader now infers finite domains for variables whose bounds it can prove from `init` and `step` (guarded integer ranges, modular arithmetic, finite sets of constants, and bounded records, sets, maps and lists), so bounded Quint models run on packed rows and the flat machine. Variables without a proven bound stay on the general evaluator, whose branches for laid-out fields were also moved out of line so general-path states no longer pay for them. On `quint/grid_1m`, the checker executes 75% fewer instructions (from 8.37 billion to 2.12 billion with 1 worker). See [everystate on its own benchmark](/compare/tla/#everystate-on-its-own-benchmark).

## November 2026: records, maps, sets and sequences checked on packed rows

A field that holds a record, an optional value, a map, a set or a sequence is now kept as bits of the packed row, and rules, ends and actions over it run as steps over registers. A set of more than 64 possible items is kept as the number of that set. Answers are the same: anything that could fault, leave 32 bits or leave its field's domain is evaluated as before. On everystate's benchmark, earnest is now faster than everystate on all 14 ported models, with 1 worker and with 4. MCLamportMutex with 4 workers went from 12.76 s to 1.60 s and MCNanoMedium from 23.67 s to 4.81 s. See [everystate on its own benchmark](/compare/tla/#everystate-on-its-own-benchmark).

## November 2026: a faster search of states that hold records and collections

A record, set, sequence or map whose parts are all constants, such as the default of an `unwrap_or`, is built once, not each time it is evaluated. Each worker reuses the local slots of the state before, so a model with many bindings no longer allocates and clears them for every state. On everystate's benchmark models, Philosophers takes 12% fewer instructions and MCNanoMedium 12% fewer. See [everystate on its own benchmark](/compare/tla/#everystate-on-its-own-benchmark).

## November 2026: more than one Quint check per module, Quint's run names, and confirm on models with no end

A module's doc can now hold more than one check. A mark that chooses an `init` or a `step`, as `/// @check broken init = bugInit, overflows` under a plain `/// @check`, starts a check of its own, `Tank (init = bugInit)`, which judges the names of its marks from that start, where it used to set the start of the whole module, so rules that must hold were searched from the bug start. A name may be listed under each check. See [Another start or step](/reference/quint/#another-start-or-step).

Each run of a Quint check in `--json` now carries `quintName`, its name as `quint test --main` prints it (`T::reachesMaxTest`), beside its short `id`. See [JSON output](/reference/output/#json-output).

`earnest confirm --quint` said `cannot` on a check whose model has no end, as its search of every state stops at the state limit. When every property of the check is expected to break, it now searches again as `earnest verify` does and compares each counterexample with `quint verify`.

## November 2026: Quint test modules that import other modules

A check that only imports a test module, `module CounterWitnesses { import CounterTest as T }`, was `unreadable` when `CounterTest` held an instance and also imported a module holding one, `import CounterEarly as Early`, though `quint test --main CounterWitnesses` passes its runs. Earnest now builds it, from the same file or another, with the instance written `as C` or `.*`, and plays the runs `quint test` plays: `1 run` for one instance, `2 runs` for two, and a false `expect` is `broken`. A run that a played run calls from deeper down is not played itself, as `quint test` does not play it.

The same check is built when the test module exports one name, `export Lib.double`, or a module under a name, `export Lib as L`, whose runs are then played as `quint test` plays them, and when the check imports one run alone, `import CounterTest.reachesMaxTest`, which was `unreadable`.

A check that imports a module one name at a time, `import Spec.specTest` with `import Spec.init` and others, or one name beside an instance, `import Limit.L` with `import Base(K = L).*`, was compiled, which drops the imported runs, and was `unfinished` with `runs not played`. It is now built, and plays the runs `quint test --main` plays. So is a check that imports a module of pure definitions both whole and under a name, `import lib.*` with `import lib as L`. A module with variables imported both ways is still compiled, as Quint's own TLC run stops on it, and its runs are still listed as not played.

A spec that defines a `type`, with two instances in the test module, kept the check from being built, whether the type was used or not, and two specs that each define a `type` of one name did too. Both are now built. When a check of runs only still can't be built, its message names the cause, the declaration the checker does not build, before the advice to mark the test module.

A check whose runs sit two imports down, `W` importing `L2` importing `L1`, was `unreadable`, as it has nothing to judge, where Quint plays no run and exits `0`. It now passes with `0 runs`, as Quint does, and its result line says why it plays none and which module to mark to play them. When a check of runs only still can't be built, its message names the import that blocks it, not the first one it lists. See [Instances of instances](/reference/quint/#instances-of-instances).

## November 2026: Quint test modules with two instances of one spec

A check that only imports a test module, `module CounterWitnesses { import CounterTest as T }`, was `unreadable` when `CounterTest` held two instances of one spec, `import Counter(Max = 2) as C` with `import Counter(Max = 4) as Big`, though `quint test --main CounterWitnesses` passes its runs. The message said the check imports no module with an `init` and a `step`, and its advice, `init = T::C::init`, names nothing the check sees. Earnest now builds a copy of the spec for each instance, at any depth, and plays every run `quint test` plays: `2 runs`. A spec that instantiates one module twice inside another, which was `unfinished`, is built the same way.

A check of runs only that still can't be compiled points at its module's line, not at `1:1`. When the `init` and `step` it needs sit only inside an instance of a module it imports, the message names that module and says to put the mark on it. See [Instances of instances](/reference/quint/#instances-of-instances).

## November 2026: pin a nightly build

Each nightly is now also published as `v0.1.0-nightly.YYYYMMDD`, a release that is never replaced. `install.sh` and `install.ps1` install it when `EARNEST_VERSION` names the tag, after checking its SHA-256. Dated nightlies older than 90 days are removed. See [Install](/start/install/#pin-a-build).

## November 2026: `earnest report` says `unfinished` for a Quint check with runs not played

A Quint check with runs not played is `unfinished` in `earnest verify`, but `earnest report` gave it the status of its search, often **pass**, and exited `0`. The report now says **unfinished**, with `runs not played: <runs>` as `earnest verify` words it, and exits `1`. The JSON of a check with `@check broken` or `@check reachable` marks now carries `runsNotPlayed` as well. See [`earnest report`](/reference/output/#earnest-report).

## November 2026: Quint instances of instances, and checks that only import

Two shapes of `.qnt` check judged nothing, though `quint test` plays their runs:

- **An instance of a module that has an instance itself**, with a constant passed down (`import Mid(M = 3).*`, where `Mid` has `import Base(K = M) as B` and `export B.*`), was `unreadable` with Quint's flattener error, `Name 'Top::Mid::K' not found`. Earnest now builds it at any depth and plays every run `quint test --main Top` plays.
- **A check module that only imports modules holding instances** (`import Small.*`) was `unreadable`. It is now built, and its properties are searched.

A spec may also import one name alone (`import Lib.twice`), a module with variables, and export a module it imports (`export Lib.*`); these were compiled, and their runs were not played.

Quint 0.33.1 loses a constant set through the instances in these shapes ([quint-co/quint#1148](https://github.com/quint-co/quint/issues/1148)): `quint test` faults with `QNT500 Uninitialized const K`, and `quint compile` stops or leaves the constant unset. Earnest gives the constant the value the instances give, so `Top::Mid::upTest` holds where `K` is 3, and the search gives the verdicts and state counts TLC gives for the same model written flat. Every other run gets `quint test`'s verdict. See [Instances of instances](/reference/quint/#instances-of-instances).

## November 2026: a Quint check with an unreadable property judges the rest

One property, temporal property or run earnest can't read made the whole check `unreadable`, so its other properties and runs were never judged. Each piece earnest can read is now judged, and the check still never passes: it is `unreadable`, or `fail` when a piece that was read is broken, with a `note  not judged: <names>` line and each problem under its result line, and exits `1`. When `init` or the step can't be read, nothing is searched, and the runs that reach nothing refused are still played. The JSON adds `notJudged` to the check. See [A check read in part](/reference/quint/#a-check-read-in-part).

## November 2026: a Quint check names its `init` and `step` in its mark

A check that started from another action or stepped with another one needed a module of its own that declared `action init = …` and `action step = …` by those names. A module's mark now names them, as Quint's `--init` and `--step` flags do:

```quint
/// @check init = badInit, step = badStep, guarded
module Bad {
  import Door.*
}
```

- **The whole check follows the choice:** the search, the runs, the cache, `--base`, `--json` and `earnest confirm --quint`, which passes `--init badInit --step badStep`. Either may be given alone; the other stays the module's own `init` or `step`. Under `import Door as D` the names are `D::badInit` and `D::badStep`.
- **Mistakes are `unreadable` at the mark:** a name the module does not see, one that is not an `action` with no parameters, `init =` or `step =` given twice or with no name, an expression after the `=`, and `init =` or `step =` on a definition's mark. Each message says what to write.
- **A left-over `earnest.quint.json`:** for an entry with another `init` or `step`, the message now writes them in the mark, `/// @check init = badInit, step = badStep, guarded`, instead of a module that declares `action init = …` and `action step = …`. An `init` or `step` the entry wrote as an expression is still an `action` line.
- **What to write is said the new way:** a check that searches and sees no `step`, and a check of runs only that can't be compiled, now say to write `/// @check init = …, step = …`, where they spoke of naming them "in the check".

Checks that name no `init` or `step` are unchanged. See [Another start or step](/reference/quint/#another-start-or-step).

## November 2026: write an XState machine out as a model file

`modelFileOf` in `@earnestjs/xstate` writes a machine as a `.model.ts` file, so `earnest verify` and TLC confirm what `checkMachine` found. It runs the machine's own transitions on every declared context value and event payload and writes the results as tables, so a guard may call any code. Every context field needs a declaration. `checkMachine` now takes an optional field inside a record as in range when it is missing, as it does at the top level, and `modelFileOf` refuses a machine it can't write with the same result. The [XState page](/integrations/xstate/#example-write-the-machine-out-for-tlc) has the example and what it refuses.

## November 2026: Quint runs that call runs with a `nondet`, and runs joined by `if`, `and`, `or` and `any`

A `.qnt` file was `unreadable` when a run called a run with a `nondet` of its own (`anyStart.then(step)`, `init.then(threeStart)`), or joined chains with `if`, `and`, `or` or `any`. The problem said ``a chain of steps where one step is wanted … never in `init`, `step` or a property`` and named the run "the definition". `quint test` plays these runs, and earnest now does too, with Quint's verdict:

- **Called runs:** the called run's `nondet` is tried again inside the call while the called run is false, and not for what comes after it. With something after it, a called run false for every value (fewer than 100 values) or for one value (100 or more) breaks the run, as `quint test` stops it (QNT513). A `nondet` in parentheses in a chain, `(nondet n = S.oneOf() A).then(B)`, is played the same way.
- **`if (c) A else B`** between chains, where `c` is known before the run starts; **`any`** of chains, as a `nondet` over its branches (``with `any` = 2``); **`or`**, whose next part counts only where the one before can be false (``with `or` = 2``); **`and`**, false where its first part is false.
- **`0.reps(…)`** is no longer refused: it makes no step, so `init.then(0.reps(_ => step))` holds. A step or an `expect` after it that reads a variable breaks the run, as `quint test` stops it there (QNT502).
- **Still refused**, with a problem that names the shape and the run: a chain that Quint tries again whose first step reads the state, an `if` whose condition reads the state, and the others listed under [Runs](/reference/quint/#runs).

Runs of other shapes, the search and native models are unchanged.

## November 2026: a Quint run with no state to start from is false, as in `quint test`

Two shapes of run ended neither passed nor failed, and earnest reported them as `holds` where `quint test` fails them:

- **A `nondet` over an empty set after one over 100 values or more:** `nondet n = 0.to(119).oneOf() nondet m = n.to(n).filter(w => w != 5).oneOf() init` is false for `n` = 5, and `quint test` tries no other value of `n`. In a check of runs only this run held. It is now broken, ``with `n` = 5: the run is false; the run is false here, and `quint test` tries no other value of a `nondet` over 100 values or more``. With `n` picked from fewer than 100 values the run still holds, as in Quint.
- **A module whose `init` gives no state**, such as `all { 1 > 2, x' = 0 }`: a run that starts with that `init` (`init`, `init.then(step)`, `init.expect(…)`, `init.then(step).fail()`) held, and so did a run that is the constant `false`. They are now broken, the first with ``the run's first action can't happen: it gives no state to start from``. `init.fail()` holds, and a run that is one condition is judged without a state: `nondet n = 0.to(9).oneOf() n != 5` was broken in such a module and now holds.

Runs in a module whose `init` gives a state, the search and native models are unchanged. See [Runs](/reference/quint/#runs).

## November 2026: `--base` names why a `.qnt` file can't be read at the base

A `.qnt` file that earnest can't read at the base was listed as `not compared  specs/clock.qnt  unreadable at origin/main`, with no place and no message. A PR body made with `earnest report --base` now shows where and why:

```text
rule changes since origin/main
  not compared  specs/clock.qnt  unreadable at origin/main: 26:15 [QNT000] unexpected '{', expected a declaration
```

- **Imported files:** when the problem is in a file it imports, the line names that file, as `specs/switch.qnt:4:41`. An import from outside the repository says so.
- **JSON:** the `notCompared` entry has `problem` with the file, line, column and whole message, as the reason `marks` has. A native file unreadable at the base is unchanged.
- **Nothing left behind:** `--base` writes the base's `.qnt` files for the run and removes them when it ends, so `.earnest/quint/base-<hash>/` is no longer kept. Two runs at once in one repository each use their own copy. See [Rule changes](/reference/output/#quint-checks).

## November 2026: a Quint run's `nondet` over 100 values inside a step can fail it, as in `quint test`

A `nondet` inside a step of a run, `init.then(nondet n = 0.to(199).oneOf() all { n == 7, x' = n }).then(step)`, made the step able to happen when any value worked, so such a run passed where `quint test` fails it (QNT513). `quint test` tries another value only of a set of fewer than 100 values; over a larger set it keeps its first pick. Earnest now judges every `nondet` of a run's steps that way:

- **100 values or more:** a value the action is false for makes the step false, and the run is broken with that value, ``with `n` = 0, step 1, … and `quint test` tries no other value of a `nondet` over 100 values or more``. In the middle of a chain that is an error; as the run's last step, a `nondet` at the top of the run may try its next value.
- **Fewer than 100 values:** unchanged. Nested `nondet`s, an `any`, a set read from the state, `reps`, `expect`, `fail()`, a helper that chains steps and the run's first action, `init` among them, follow the same rule. See [A `nondet` inside a step](/reference/quint/#a-nondet-inside-a-step).
- **`assert` under `fail()`:** a false `assert` in a run's first action broke the run, except under `fail()`, which passed it; `quint test` fails it (QNT508), and now earnest breaks it too.
- **Unchanged:** the search (`init`, `step`, invariants and temporal properties take every value), native models, and runs whose steps pick from fewer than 100 values.

## November 2026: `earnest verify` reads `.qnt` files with no Quint and no Node

`earnest verify`, `earnest changes` and `earnest chart` read a `.qnt` file themselves, as Quint 0.33.1 reads it, where they started the project's `quint` (Node) for `quint parse`, `quint typecheck` and `quint compile`. The verdicts, state counts, runs and printed lines are the same as with Quint 0.33.1 on every Quint sample in the repository.

- **No install:** a project with neither Quint nor Node installed gets the same verdicts. A first run of a small model takes about 9 MB of memory and 20 ms, where starting Node took about 105 MB and a second.
- **Quint's errors:** a file Quint 0.33.1 refuses is `unreadable` with Quint's code, line and column. A syntax error is in earnest's own words; the few other places where earnest reads otherwise, each by refusing a file, are listed in [How earnest reads a `.qnt` file](/reference/quint/#how-earnest-reads-a-qnt-file).
- **Wording:** a file earnest refuses names what earnest was doing, `parsing as Quint` or ``compiling `Small` as Quint``, where it named `quint parse` or `quint compile --main Small`, in the text and in the `feature` of `--json`; the code, text, line and column stay Quint's.
- **`confirm --quint`:** it is the one command that starts the project's `quint`, found as before; with none it prints `not compared` and how to install it.
- **Nothing kept:** `.earnest/quint/` no longer holds Quint's output, and the Quint version is no longer part of any key. A folder left by an older build can be deleted. With `--base`, a base that can't be read no longer has the reason `quintNotFound`.

## November 2026: TypeScript and Rust `/` and `%` give what the language gives

In a TypeScript or Rust model, a division or a remainder with a negative number or a divisor below 1 was a fault (`takes a division with a negative number or a divisor below 1`). Each now means what its own language says:

- **Rust:** `/` drops the fraction and `%` has the sign of the left side: `-7 / 2 == -3`, `-7 % 2 == -1`, `7 % -2 == 1`, `-7 / -2 == 3`. A typed field keeps its type's range.
- **TypeScript:** `m.div(a, b)` is `Math.trunc(a / b)` and `m.rem(a, b)` is JavaScript's `a % b`, the same answers as Rust, in `earnest verify` and in `@earnestjs/model`.
- **Faults:** a zero divisor, `takes a division or a remainder by zero`, where Rust panics and JavaScript gives `NaN`; and in Rust the type's smallest number over `-1`, such as `-128_i8 / -1` or `-128_i8 % -1`, where Rust panics on overflow. A Rust setup may now write `-7 / 2`.
- **`earnest tla`:** writes the truncated forms, so TLC, whose `\div` floors, computes the same answer and `earnest confirm --tlc` says `same`.
- **Unchanged:** Quint models, where `/` floors. A model that never divides a negative number gets the same answers, and the search is as fast as before. See [TypeScript](/reference/typescript/#disallowed-constructs) and [Rust](/reference/rust/#integer-types-and-overflow).

## November 2026: Quint `/` and `%` give one answer for every divisor but zero

In a Quint model, `/` or `%` with a negative number was a fault (`takes a division with a negative number or a divisor below 1`), since Quint's own tools disagree there. Earnest now computes one rule that holds together, at any size:

- **`/` floors:** `a / b` is the floor of the exact quotient, `(-7) / 2 == -4`, as TLA+ defines it and Quint's TLC run computes it.
- **`%` follows it:** `a % b` is `a - b * (a / b)`, so `(-7) % 2 == 1` and `7 % (-2) == -1`, and `a == b * (a / b) + a % b` always holds.
- **By zero:** still a fault, now `takes a division or a remainder by zero`.
- **`confirm`:** `quint test` truncates (`(-7) / 2` is `-3`) and TLC refuses `%` by a negative number. `earnest confirm --quint` says `cannot` with that cause, not `differs`. `earnest tla` writes the rule with a positive divisor only, so `earnest confirm --tlc` agrees.
- **Unchanged:** TypeScript and Rust models; a model whose numbers fit in 64 bits is searched as fast as before. See [Division and remainder](/reference/quint/#division-and-remainder).

## November 2026: Quint integers have no size limit

A Quint `int` has no size, and `quint test` and `quint run` compute with integers of any size. Earnest stopped at 64 bits: a number past them was a fault (`computes a number too large to hold`), and a literal past them made the check `unreadable`. Both are now checked:

- **Any size:** arithmetic, comparisons, the ends of a range, map keys and set items take numbers of any size, so `assert(2^70 > 2^64)` holds and a counter that passes `9223372036854775807` is checked, not faulted. A literal past 64 bits is read as written.
- **Printed whole:** a path, the chart and `earnest report` print every digit, as Quint's REPL does; the JSON writes such a number as `{"#bigint": "18446744073709551616"}`, as Quint's ITF traces do; `earnest tla` writes the digits.
- **`confirm`:** TLC holds 32 bits, so `earnest confirm --tlc` and `earnest confirm --quint` say `cannot` for a model past them, naming TLC's limit, not `differs`.
- **Unchanged:** `/` and `%` with a negative number stay a fault, since Quint's backends disagree there; the caps that keep a search finite stay; TypeScript and Rust models keep their languages' integers. A model whose numbers fit in 64 bits is searched as fast as before, with the same answers. See [What is read today](/reference/quint/#what-is-read-today).

## November 2026: a `nondet` at the top of a Quint run skips a value the run is false for

A run that starts with a `nondet` was `broken` when any value did not get it through, such as `nondet n = Set(1, 2, 3).oneOf() init.then(all { n < 3, x' = n })` with ``with `n` = 3: step 1 … can't happen here``. `quint test` passes it: where the run is false for the value it picked, it tries the next one. Earnest now judges it the same way:

- **Skipped:** a value for which the run's last step or only action can't happen, its `A.fail()` gets through, or its condition is false.
- **Broken, as before:** a value that ends in an error, such as a step in the middle of a chain or a round of `reps` that can't happen, a false `expect` or a false `assert`, and a run that is false for every value. So `init.then(all { n < 3, x' = n }).then(step)` is still `broken`, as `quint test` fails it.
- **Where Quint samples:** a run whose steps pick values of their own holds only when some value of its `nondet` gets it through whatever the steps pick, so earnest never says `holds` where a sample of `quint test` can fail. Over a set of 100 values or more, Quint tries no other value, and a false one still breaks the run.

Runs with no `nondet` at their top, and TypeScript and Rust models, are unchanged. See [A `nondet` at the top of a run](/reference/quint/#a-nondet-at-the-top-of-a-run).

## November 2026: Quint runs and assumptions judged as Quint judges them

Where earnest and Quint gave different answers on the same `.qnt` file, earnest now gives Quint's:

- **A false run in a check of runs only:** a run that is one condition, such as `run sumsTest = total([1]) == 2`, passed in a check that judges no property. It is `broken`, as `quint test` fails it. In a check that searches states it was already `broken`.
- **A false `assert` in a run's first action, or as the whole run:** `run t = all { assert(total([1, 2]) == 4) }` and `run t = assert(total([1]) == 2)` made the check `unreadable`. The run is `broken`, as `quint test` fails it with `Assertion failed`. With a `nondet` in that action, one value that fails the `assert` breaks the run.
- **An `assume` in the spec of a setup:** a false one made the check `unreadable`. It is left out, as `quint compile` leaves it out and Quint's TLC run never sees it, so the setup is checked. A false `assume` in a module checked directly still makes the check `unreadable`, as Quint's TLC run stops on it.

## November 2026: clearer messages for a badly written Quint mark

Four messages about a mark sent the author the wrong way. A file with a marked module and a bad mark elsewhere says only the bad mark, not that no module is checked. A comma that ends a doc comment with no name after it says that the comma makes the list go on and no names follow. A name written twice in one mark says it is listed twice, not that it is under two marks. A mark on a `val` that does not give a boolean is still a fault, and the message names the definition and its mark. No verdict changes.

## November 2026: charts draw the states the rules are about

A chart of a model where every rule held drew only the states nearest the start, often none that a rule is about. After the paths to broken states, `earnest chart` and `earnest report` now draw, rule by rule, the shortest path to the nearest state where its premise holds: the left side of an implication such as `!a || b` or Quint's `a implies b`, or where an eventually rule starts, then the path from there to where what it must reach holds. Each path is drawn whole or left out, so a far premise does not take the arrows of the next. A line under the chart names those states, such as ``The premise of `cornered` first holds in `x = 5, y = 5`.``, cutting a label past 80 characters. So a chart of a model with a premise can show other states and arrows than before. Verdicts, paths and JSON are unchanged, and a model with no premise gets the same chart as before. See [Statecharts and PR reports](/reference/output/#statecharts-and-pr-reports).

## November 2026: Quint chart labels marked in the model

A Quint model's chart labelled each state with every variable, `base = Set(1), server = Set(1), screen = Set(), phase = Map(...), ...`. Mark a `val` with `/// @view state` to label each state with its value, and a `val` with `/// @view group` to label the box the state is drawn in:

```quint
/// @view state
val seen = if (screen.size() > 0) "some shown" else if (base.size() > 0) "placed" else "nothing placed"
/// @view group
val retried = { retried: Orders.filter(o => carried.get(o) > 0).size() }
```

- Each label reaches `quint compile` as an equality of the label with itself, `--invariant "inv,seen == seen"`, which Quint type-checks, and is taken out of the invariants again before they are read. A check with a label compiles once more after updating to this build, since its compile has a new argument.
- A label is a `val`, `pure val`, `def` or `pure def` with no parameters: Quint treats a `def` with no parameters like a `val`, so earnest does too, and no longer refuses it.
- A text prints without quotes, and any other value as Quint's REPL writes it. States with the same label and group are drawn as one box.
- A check uses the labels it sees, its own and those its imports bring, as it sees marked properties. A label of the check's own module wins over imported ones, so one setup can label its chart its own way while another takes the spec's; two imported labels of one kind, as from two instances of one spec, and no label of its own make the check `unreadable`. The labels change no verdict, state count or result line, and `confirm` and `earnest tla` leave them out.
- **Unreadable at the mark's line:** `@view` with no word or a word other than `state` or `group`, anything after the word, `///@view` with no space, `@View` in another letter case, `// @view` or `/** @view */` above a declaration, a second `@view` in one doc comment, `@view` on anything but a `val` or `def` with no parameters (a module among them), a check that sees two labels of one kind (both are named), a label that reads a variable the check does not search, a label the reader can't read or that `quint compile` fails on, and a label no check that searches sees. A label is never judged as an invariant.

## November 2026: `--base` lists the rule changes of Quint checks

`earnest verify --base origin/main` said `rule changes since origin/main` and `none` for a `.qnt` model, even one the base did not have. It now compares each check marked `/// @check` with the same file at the base:

```text
rule changes since origin/main
  added      Small.inRange  "The time stays between zero and the limit."  specs/clock.qnt
  added      Small.tickTest (witness)  specs/clock.qnt
```

- Every property and run of a check in a file the base does not have is `added`, and every one of a file only the base has is `removed`.
- A rule is `changed` when its definition's expression, as `quint parse` writes it, says something else, or when its mark changes between `@check`, `@check broken` and `@check reachable`. It is `reworded` when only its sentence changed. A reformatted file, or an edit of a helper under a rule, lists nothing.
- The base is read from a copy of its `.qnt` files, so imports are read as the base has them. A file that is the same at the base, imports included, starts no `quint`; any other starts one `quint parse`, cached for the next run.
- A file that can't be read at the base, native or Quint, is named on a `not compared` line under `rule changes since <base>`, with why, and in a new `notCompared` key in JSON, so the section no longer says `none` for it. A check whose marks are unreadable at the base is named alone, and the other checks of its file are compared; a mark that belongs to no check, such as a `/// @View` typo, is named with its line and column, and every check is compared. The stderr warning stays.
- A file or a Quint check that is unreadable now is `not compared` with `unreadable now`, native or Quint, and the rules it had at the base are no longer listed as `removed`. A deleted file, and a module whose mark was taken off, still list theirs as `removed`.
- A rule with no sentence of its own prints no quoted sentence in the rule changes, as its result line does.
- A folder given twice under two spellings no longer lists the rules of its files as `removed`, for native and Quint models alike.
- `--model` and `--rule` narrow Quint checks as they narrow native models. The output of a folder with no `.qnt` file is the same as before.

See [Rule changes](/reference/output/#quint-checks).

## November 2026: a mark in another case or in a plain comment is unreadable

`/// @Check`, `/// @CHECK`, and a `//` or `/* */` comment that starts with `@check` directly above a module, a `val`, a `temporal` definition or a run, are `unreadable` at their line, where they were ignored with no message. A `@check` elsewhere in a comment stays ignored.

## November 2026: Quint result lines state no verdict

A Quint invariant, run or temporal property with no sentence of its own prints `broken  small`, where it printed a made-up sentence ending in `holds` or `passes`. A part of a temporal property prints `(part 2 of 3)`. A check of runs only prints no states field, `pass  OnlyRuns  0 ms  0 rules, 4 runs`. In JSON `says` keeps its key and states no verdict, and `"states"` stays `0`.

## November 2026: Quint checks marked in the model, and no `earnest.quint.json`

`earnest verify specs/` checks the modules marked `/// @check` in the `.qnt` files below `specs/`. No other file says what to check:

```quint title="specs/bank.qnt"
/// @check
module bank {
  var balance: int
  action init = balance' = 0
  action deposit = all { balance < 3, balance' = balance + 1 }
  action withdraw = all { balance > 0, balance' = balance - 1 }
  action step = any { deposit, withdraw }
  /// @check
  /// The balance never goes below zero.
  val nonNegative = balance >= 0
  run depositTest = init.then(deposit).expect(balance == 1)
}
```

- **Modules:** a module is a check when its own doc comment holds a `/// @check` mark, on any line, and is named by the module. An unmarked module is not judged, whatever runs it holds. One with no property to judge plays its runs and searches nothing.
- **Names in a module's doc:** `/// @check levelOk, darkWhenOff`, `/// @check broken neverFull` or `/// @check reachable atTop` above a module judges those names, as the module sees them, in that check only.
- **Properties:** `/// @check` on a `val` or `temporal` definition judges it in every check that sees it; `/// @check broken` expects a counterexample; `/// @check reachable` expects a reachable state where the `val` is true, and prints `reached  P` with its path or `never reached  P`. A check that judges only properties marked `broken` or `reachable` stops once it has found each, so a model with no end passes. `earnest report` words these rules as `earnest verify` does, with the path under `broken  P  (expected)`, so a check that fails only through its marks names them. The other lines of the doc comment are the rule's sentence. A definition's doc comment holds one mark.
- **Runs:** a check plays every run it sees whose name ends in `Test`, and every run marked `/// @check` or named in its doc comment; `/// @check broken` on a run says it must fail.
- **What a check sees** is what `quint compile --main` resolves: own definitions, `import M.*`, `import M as A` (`A::name`), `import M` (`M::name`), `import M.name`, imports `from` another file, instances, and exports through any number of modules. Each property is judged once, even when an import under a name and its export both bring it.
- **Unreadable at the mark's line:** a word after `@check` that earnest does not know, `///@check` with no space, a second mark, names after a mark on a definition, a mark on an `action`, `var`, `const`, `import` or a definition with parameters, `@check reachable` on anything but a value, a name in a module's doc that the module does not see, a marked module that leaves a constant unset, one with a property and no `init` or `step` (the message shows the `action step = ...` to write), one with nothing to judge, and a marked definition or run that no check sees.
- **Counts:** the result line of a `.qnt` model says how many rules and runs it has, `1 rule, 1 run`, so a mark lost to a typo shows.
- **`earnest.quint.json` is gone:** a folder that still holds one is `unreadable` at that file, and the message lists, for every entry, the marks to write above the module with the names each judges, a `val` for each property written as an expression, the module to add for another `init` or `step` or a second check of one module, and the runs ending in `Test` that are played from now on although the entry left them out. For an entry that becomes a copy of a setup, the lines are written in the copy's names (`val atMostTwo = V::x <= 2`), and a line that takes the place of the copy's own `init` or `step` is listed as such.

- **A list of names goes on over the next line** when its line ends with a comma; a doc line of a check made only of names it sees, after a line with no comma, is `unreadable` at that line.
- **`///@check small`** above a module or a definition is `unreadable` at that line, read from the source.
- **One name after two marks** of a module's doc is `unreadable`. A mark on a definition that a check's doc names under another word is not: the check's doc wins.
- **More specs imported whole are built:** a spec with a variable of a sum type, with its types in a types module of another file, with an `assume` (left out, as `quint compile` leaves it out), or with a helper imported under a name, so its runs are played. A check beside another that imports the same spec under a name is built too.
- **Why a check was not built:** the reason of an `unfinished` check names the declaration the checker does not build and its line, as `import Spec.specTest` at `one_name.qnt:10`; copying the runs into the module stays the last resort.
- **`/// @check,`** then a line of names is a list; a comma followed by a sentence is reported as such.
- **A blank `///` line after `///@check broken`:** the mark is reported at its own line.
- **A spec imported whole with a property:** a check that plays a run declared in a module it imports, `import Spec.*` with a property among them, is built from `quint typecheck`, so the run is played. A compiled check that sees a run it can't play is `unfinished` with `(runs not played: …)`, not `pass`, and a marked run it can't play no longer makes it `unreadable`: its properties are judged.

See [Checks marked in the model](/reference/quint/#checks-marked-in-the-model).

## November 2026: Quint fairness of the step beside fairness of an action

A temporal property under `weakFair(step, vars)` together with `weakFair(A, vars)` was judged broken where Quint's TLC run says it holds, when a run could stop in a state where the step can do nothing more and `A` alone could still happen. Such a run is not fair to `A`, so it no longer counts. Fairness of the step alone, and of an action alone, are judged as before.

## November 2026: fairness of a Quint action judged by the action alone

- **Fixed, a wrong verdict:** `weakFair(pay, vars)` where the step puts a condition around the call, as in `any { all { open, pay }, toggle }`, `all { open or paid, any { pay, toggle } }` or `if (open) …`, was judged as if `pay` could happen only where the step lets it, so a property that `quint verify --backend tlc` finds holds came out broken, and `earnest confirm --tlc` agreed with it. Fairness of an action is now judged from the action's own definition, as TLC reads `WF_vars(pay)`, and the TLA+ export states the fairness of the action alone.
- **A spec that imports a module twice over:** a spec with `import types.*` and `import helpers as H`, where `helpers` imports `types.*` too, is built from the typecheck. It was compiled, and `quint compile` stops on it.
- **Where Quint's error is:** a compile Quint fails on is reported at the check's `.qnt` file, not at a line of Quint's own code.

See [What is read today](/reference/quint/#what-is-read-today).

## November 2026: Quint fairness given a part of a pick, and fixes from the third Quint pass

- **Fairness given a part of a pick:** `weakFair(buy(p._1), vars)` where the step picks `nondet p = tuples(BUYERS, ITEMS).oneOf()` and calls `buy(p._1)` is read, as are a record field (`buy(r.who)`) and any expression over one `nondet` (`act(b + 1)`): a step counts when its pick gives the value. It was refused.
- **A condition before `implies`:** `(x == 0).implies(eventually(x == 3))` is judged in the start states, as TLC and Apalache judge it. It was refused.
- **An empty `forall`:** a temporal property that is a `forall` over an empty set is a rule that holds, which `--rule` and `/// @check broken` find. It was left out of the result.
- **Runs played and not played:** a compiled module plays only the runs `quint test --main` plays, so `export Spec.specTest` no longer plays `Spec`'s other runs, and the note names only runs `quint test` plays: for `import Spec.specTest`, only `specTest`; runs reached through `export` are named too.
- **`--rule` of a run:** plays the run from the start states with no search, so a model without end gives the run's verdict.
- **Output and messages:** a step of an action called with a value prints it, `buy  buyer = 1`, not `buy` and `buy#2`; a played `M::aTest` keeps its prefix when the module has its own `aTest`; a refusal shows `t._2` and `r.who` as written and names the definition that wrote an action given as an argument; a module whose `quint compile` writes one variable twice under one id is refused naming Quint's compile.

See [What is read today](/reference/quint/#what-is-read-today) and [Runs](/reference/quint/#runs).

## November 2026: confirm a Quint check with Quint itself

- **`earnest confirm --quint`:** runs Quint's own `quint verify --backend tlc` and `quint test` on each Quint check and prints `same`, `differs` or `cannot`. Quint reads the `.qnt` file itself, so a fault in earnest's reading of it shows, where `--tlc` checks the model as earnest read it. A check whose properties all hold costs one `quint verify`; a property gets a job of its own only when that job finds a violation.
- **`cannot`, never `differs`,** where Quint's backends are known to answer otherwise: numbers outside 32 bits, a fault such as `/` of a negative number, a run `quint test` passes on random samples, a `range` a run reaches, and a fold over texts the check reaches. A run the checker did not play is never `same`. Without Java, the line says so.

See [Confirming a check with Quint](/reference/quint/#confirming-a-check-with-quint).

## November 2026: a kept Quint parse is read again by another build

- **Fixed:** `.earnest/quint/` kept what earnest read from `quint parse` by the version of Quint and the file alone, so a newer build reused what an older build had read. After an update, a check that lists a `val` in `expectCounterexample` was `unreadable` with `which is not an invariant, a temporal property or a run`, and `--no-cache` did not clear it. The entry is now kept for one build, as [cached results](/reference/cli/#caching) are. On an older build, delete `.earnest/quint/` after updating.

See [The cache](/reference/quint/#the-cache).

## November 2026: Quint projects of types, spec and setups from one typecheck, `assume`, and shorter paths

- **A spec that imports:** a setup whose spec imports a types module or helpers (`import types.* from "./types"`, `import Types as T`, helpers that import helpers) is built from the file's one `quint typecheck`, with no `quint compile`, and the spec's runs are played. A check of runs only of a plain import of such a spec is built the same way.
- **`assume`:** a false assumption makes the check `unreadable` at the assumption, in a module checked directly and in a setup alike. It was refused at line 1 in the first and dropped without a word in the second.
- **Shorter paths:** in a Quint path a step that changes one key of a map, one field of a record or an item of a set or a list prints only that (`balances.get("ann"): 3 -> 4`, `seen: + 4`, `queue: + 3 at the end`); the `start` and `end` lines and the JSON keep whole values. A branch of a `match` action is named by its variant, `deliver Grant`, not `deliver#2`. Messages name a definition by its short name.
- **Smaller fixes:** a run whose first action can't happen prints `start  no state`, a fault while working out a run's first action names that action rather than `init`, and a literal between 2^63 and 2^64 is shown as written.

See [What earnest runs](/reference/quint/#what-earnest-runs) and [How values print](/reference/quint/#how-values-print).

## November 2026: Quint checks under a name, and counterexamples that must be found

- **`name`:** a check in `earnest.quint.json` may carry a `name`, which is its model name everywhere, so one module can be checked several times with other invariants. Two checks of one module without names stay `unreadable`, and the message says to add `name`. Checks that compile alike start one `quint compile`.
- **`expectCounterexample`:** invariants, temporal properties or runs listed there must break. A broken one prints `broken  P  (expected)` and keeps its path in the JSON with `"expected": "broken"`; one that holds fails the check.
- **Stopping early:** a check whose only properties are expected invariants stops once it has found each counterexample, so a model with no end passes.

See [Expected counterexamples](/reference/quint/#expected-counterexamples).

## November 2026: Quint runs that start anywhere, and checks of runs only

- **Any first action:** a run may start with a helper (`initWith(2).then(inc)`), an action through a module name (`Before::init`), an `all { ... }` written in place, or a `nondet`, as `quint test` plays it. It was refused unless it started with `init`.
- **Each run its own variables:** a run is played over the variables it reaches, and the search over those that `init`, `step` and the listed properties reach. A module that imports one spec twice and plays a run on the second copy is no longer refused for leaving its variable unassigned, and a setup with two instances of one spec plays the spec's runs.
- **Unset variables:** a run that reads a variable its first action gives no value is `unreadable`, naming the run, the action and the variable, where `quint test` stops with `Variable y not set`.
- **Runs only:** a check with `runs` and no `invariants` or `temporal` plays the runs and searches nothing, with `0 states` on its line. The module needs no `init` or `step`, and may bring in what its runs use through any import.
- **Helpers that chain steps:** a definition such as `action TwoSteps = init.then(step).then(step)` is played in place where a run calls it, with its arguments.

See [Runs](/reference/quint/#runs) and [The checks file](/reference/quint/#another-start-or-step).

## November 2026: Quint `all` over conditions, actions as arguments, and every problem of a check

- **`all` and `any` over conditions:** `val TypeOK = all { n >= 0, n <= 3 }` is read as `and`, and `any { … }` as `or`, wherever a condition is read, where they were refused as an action.
- **Actions as arguments:** `between(all { a' = true })`, with `action between(changes: bool)`, puts the argument in where `changes` stands. A named action, an action call, a `nondet` block and a lambda that gives an action are read the same way.
- **Every problem:** an `unreadable` check lists one problem for each piece that holds one (`init`, each action of the step, each invariant, temporal property and run), in the order of the file. Before, it showed only the first.

See [What is read today](/reference/quint/#what-is-read-today) and [What earnest runs](/reference/quint/#what-earnest-runs).

## November 2026: Quint fairness over any shape of the variables, and properties that are an `and`

Five setups of a real project wrote fairness and temporal properties in forms earnest refused. See [What is read today](/reference/quint/#what-is-read-today).

- **Fairness over a shape of the variables:** `weakFair(A, Set(st))`, a record, a list or a nested tuple of every variable is read. `x + y`, `Set(x, y)` and `x.size()` are refused with the expression.
- **A property that is an `and`:** each part is checked on its own as `P`, `P#2`, …, with the fairness of its own `implies`. A part with no temporal operator is judged in the start states, as Quint's backends judge it. `--rule P` checks every part of `P`.
- **`forall` over a set that does not change:** at the top of a property, of a part, or of its fairness, it is the `and` over the set's items.
- **Fairness of an action given arguments, over some of the variables:** `weakFair(reachDeadline(buyer), (controls, lastBuyer))` counts the `reachDeadline` steps with that buyer that change the tuple, as TLC does. `earnest tla` writes it as `WF_<<controls, lastBuyer>>(…)` of the action with that buyer.
- **Rules about runs and lambdas:** `eventually(S.forall(b => …))` was a fault, "uses a value of the wrong kind", because the rule had no room for `b`. It is judged now.
- **`earnest confirm --tlc`:** a broken temporal property is read from `tla2tools.jar` 1.8, which writes ``Temporal property `name` was violated.``, where it was `unknown` and the check said `differs`.

## November 2026: `earnest --version` names the build

`earnest --version` prints the commit and a fingerprint of the sources after the version, as in `earnest 0.1.0 (commit 7f18149ef9f2, sources bdd65622a1d78d92)`, so a hook can tell two builds of one version apart. See [Which build is this](/reference/cli/#which-build-is-this).

## November 2026: Quint answers as its TLC run gives them

Five Quint expressions gave a verdict that neither Quint's TLC run nor its TypeScript evaluator gives. See [Where Quint's backends differ](/reference/quint/#where-quints-backends-differ).

- **`range`:** `range(3, 1)` is `[]`, as the TLC run gives, where it was a fault.
- **`setToMap`:** a set with two pairs for one key is a fault that names `setToMap`, because the backends keep different pairs. With each key once the map is unchanged.
- **`fold`:** a fold over a set of sets, lists, maps, tuples or records takes TLC's order: fewer items first, then item by item. Texts stay alphabetical.
- **Fairness:** `weakFair(A, vars)`, where `A` alone leaves a variable of `vars` without its next value, is refused with that variable, where it was judged on `A` joined with the rest of the step.
- **Ranges:** `x.in(a.to(b))`, `contains` and `subseteq` of a range compare with its ends instead of building it, and any other range of more than 1,000,000 numbers is a fault instead of taking the machine's memory.

## November 2026: Quint `match` actions, `assert`, fairness over `vars`, and values as Quint writes them

- **`match` as an action:** a `match` whose branches are actions is read in `init`, in a step and in a run step, one action per branch, each guarded by its variant, with a `_` branch for the rest.
- **`assert` in an action:** a true `assert(P)` changes nothing. A false one is a fault naming `assert`, since `quint run` stops on it and TLC reads it as a guard.
- **Fairness:** `weakFair(step, vars)` with `val vars = (x, y)` is read, in any order of the variables, and the message for a tuple that leaves one out names it. `not(eventually(P))` and `not(always(P))` at the top of a property are read.
- **Values:** paths, `why` lines, the JSON and the chart of a Quint check print `(1, 5)`, `Some(3)`, `None`, `Set(1, 2)`, `Map(k -> v)` and `{ a: 1 }`. TypeScript and Rust models print as before.
- **Places:** a refusal inside a `run` is reported at its line in the `.qnt` file, and `a.qnt` and `./a.qnt` with one `main` are the same check twice, `unreadable`.

See [What is read today](/reference/quint/#what-is-read-today) and [How values print](/reference/quint/#how-values-print).

## November 2026: Quint reads `Bool`, `Nat`, `foldr` and operators given as arguments

The Quint reader reads more of ordinary Quint, and a helper no check reaches no longer refuses the check.

- **Now read:** `Bool` as the set of both booleans, `x.in(Nat)` and `x.in(Int)`, `S.subseteq(Nat)`, `S.getOnlyElement()` (a fault on a set that does not hold one item), `r.fieldNames()`, `l.foldr(...)`, `q::debug(message, value)`, and a definition that takes an operator, called with a lambda or a named operator.
- **No longer refused:** a module whose unused helper holds a construct earnest does not read. Only what `init`, `step`, the listed invariants and temporal properties and the played runs reach is read, and a refusal in a helper names the check that reaches it.
- **Clearer messages:** `Nat` or `Int` read as a set says it has no end and where it is read, a literal past 64 bits shows the number as written, and each construct still refused says what to write instead.

See [What is read today](/reference/quint/#what-is-read-today).

## November 2026: `--base` reads a witness's inputs by name

`earnest verify --base <ref>` compares each step of a witness by its action and the value it gives each input, by the input's name.

- **No longer listed:** a witness whose action now declares its inputs in another order, as in `input: { by, to }` for `input: { to, by }`.
- **Now listed:** a Rust witness whose call, such as `self.turn(1, 2)?`, now gives its arguments to other parameters because the action's parameters were swapped.
- **Said in the docs:** a part is listed when what it says changed, not when the model under it changed. An edited action under an unchanged witness lists nothing, and `earnest verify` judges the witness again.

See [Rule changes](/reference/output/#rule-changes---base).

## November 2026: Quint picks from sets the state holds

The Quint reader reads a `nondet x = S.oneOf()` whose set comes from the state, from an expression over it, or from an earlier `nondet` of the same action or of `init`. In each state the search tries every value of the set, with no bound, and an empty set means the action can't happen there. Paths, runs, temporal properties and the TLA+ export pick from the same set, and a path step prints the value picked. `Int.oneOf()` and `Nat.oneOf()` are refused by name. See [What is read today](/reference/quint/#what-is-read-today).

## November 2026: Quint modules listed in `earnest.quint.json`

`earnest verify` checks Quint modules. List each module to check, with its invariants, in `earnest.quint.json` beside the specs:

```json title="specs/earnest.quint.json"
{ "checks": [
  { "file": "counter.qnt", "main": "counter", "invariants": ["inRange", "tooBig"] }
] }
```

- **Quint:** earnest starts the project's own `quint` (from `EARNEST_QUINT`, then `node_modules/.bin`, then `PATH`) to compile each listed module, up to `--jobs` at a time, and only for `.qnt` files. It never installs it. Without it, each check is `unreadable`.
- **Results:** each check is one model, named after its module, with the `.qnt` file as its file. A failed compile is `unreadable` at the line Quint gives, and a construct the reader refuses is reported at its line in the `.qnt` file.
- **Cache:** the compiled JSON is kept in `.earnest/quint/` by `quint --version`, the check and the content of the `.qnt` files, so a second run with nothing changed starts no Node.
- **Runs:** a check with `"runs": true` or a list of run names plays the module's `run` definitions, trying every choice where `quint test` samples. See [Runs](/reference/quint/#runs).
- **Setups:** a check of `module Small { import Spec(K = 3).* }` is built from one `quint typecheck` of its file instead of its own `quint compile`, so a file of 17 setups starts Quint three times, not nineteen. The same holds for an instance under a name (`as C`), constants given by names, several instances, `export`, and modules of definitions imported whole or under a name. An instance of an instance and `import Lib.name` are compiled as before. See [What earnest runs](/reference/quint/#what-earnest-runs).
- **Runs of the spec:** such a setup plays the runs written in `Spec` too, as `quint test --main Small` does. A compiled setup still plays only its own, and a listed run it lacks is `unreadable` with the reason.
- **Names:** a field, action, rule or run flattened from an instance is printed by its last segment (`time`, not `Small::Clock::time`) unless another name of its kind ends the same way, and `--rule` takes that name. See [Names](/reference/quint/#names).
- **Reads:** what the Quint reader reads from compiled JSON, now also from a listed `.qnt` file. A module compiled beforehand with `quint compile --target json` is still read with no Node.

See [Quint models](/reference/quint/).

## November 2026: `--base` compares parts by what they mean

`earnest verify --base <ref>` and `earnest report --base <ref>` now tell whether a rule about runs, a witness or a setup changed by what it means instead of by its text. The base version is read against the working tree's fields with the base commit's constants and helpers, as plain rules already were.

- **No longer listed:** an edit that only reformats, such as what Prettier or rustfmt writes for an unchanged file (quote style, parentheses around one parameter, trailing commas, line breaks), is no longer listed `changed`, for a plain rule either.
- **Now listed:** an edit of a constant or a helper that a rule about runs, a witness or a setup uses is `changed`, and so is a second space inside a text, which was folded before. A rule about runs is also `changed` when the set of fair actions changed.

See [Rule changes](/reference/output/#rule-changes---base).

## November 2026: `--base` lists rules about runs, witnesses and setups

`earnest verify --base <ref>` and `earnest report --base <ref>` list each rule about runs, witness and setup that was added, removed, changed or reworded since the base, after the plain rules:

```text
rule changes since origin/main
  changed    Climb.half (setup)  src/climb.model.ts
    was  "Half full"  { n: 2 }
    now  "Half full"  { n: 1 }
```

- **Kind:** the id is followed by `(eventually)`, `(witness)` or `(setup)`, and JSON gives `kind`. A plain rule has neither.
- **Changed:** an edit of the text they are compared by is `changed`; no state is searched for them. A Rust `after = name` is compared with the body of its helper. White space that a formatter adds before a `.` is no change.
- **Selecting:** `--rule <id>` lists the changes of each model where some run lists the id, a witness of a setup included, and a part only the base has is listed `removed`.

See [Rule changes](/reference/output/#rule-changes---base).

## November 2026: rules about runs and setups

A rule says what must be true in every state. A rule about runs says that every run comes to a state: once approved, the cart offers checkout.

```ts
export const offered = m.eventually(Cart, "Once approved, the cart offers checkout", {
	after: (s) => s.approved,
	reaches: (s) => s.offers,
});
```

- **Runs:** from every reachable state where `after` is true (without `after`, from every start state), every run must come to a state where `reaches` is true. A run never stops while some action can still change the state. `fair: true` on an action adds that the action is not put off forever while it stays possible.
- **Broken:** `earnest verify` prints the shortest path into a run that never gets there, and a `why` line: ``steps 2 to 3 can repeat forever`` for a loop, or `nothing changes the state from here, so the run can stay in it forever`. JSON gives the rule `"kind": "eventually"`, the `reason`, and `repeatsFrom`, where the loop starts in `path.steps`.
- **Unknown:** a search stopped by a limit, a state out of range, or a fault gives `unknown`, never `holds`.
- **Memory:** a model with a rule about runs keeps its arrows during the search. Other models are searched as before.

A setup checks the same model once more from other start values, so one model covers several configurations:

```ts
export const behind = m.setup(Clock, "The clock runs 10 behind", { skew: -10 });
```

- **Results:** the model as declared is still checked, and each setup gets its own result line, `Clock (behind)`, with its own states, rules and paths. JSON adds a `models` entry with `"setup": { "id", "says" }`.
- **Witnesses:** `m.witness(Clock, "...", { setup: behind, steps, expect })` is played from the setup's start states and listed with that setup.
- **Selecting:** `--model Clock` selects the model and its setups, and `--rule <id>` selects each result that lists the id.

`earnest tla` writes each rule about runs as a temporal property, each fair action as weak fairness in `Spec`, and one module per setup. `earnest confirm --tlc` runs TLC on each rule about runs and compares the verdict. `explore` in `@earnestjs/model` judges rules about runs the same way, and takes `{ setup: behind }`. A Rust model writes them as methods marked `#[eventually("...")]` and `#[setup("...")]`, and a fair action as `#[action("...", fair)]`. See [Rules about runs](/reference/typescript/#rules-about-runs), [Setups](/reference/typescript/#setups) and [Rust models](/reference/rust/#rules-about-runs-witnesses-and-setups).

## November 2026: witnesses in TypeScript models

A rule says what must be true in every state. A witness says that a path can be taken: these steps, from every start state, and then this is true. It catches a model that passes because an action can never happen.

```ts
export const reopens = m.witness(Panel, "Open, show more, close, open: the panel opens on the first page", {
	steps: [open, m.step(more, { by: "mouse" }), close, open],
	expect: (s) => s.open && s.page === 1,
});
```

- **Steps** are actions of the same model declared above the witness. An action with inputs is written `m.step(action, { name: value })`.
- **`earnest verify`** plays the steps from every start state and lists the witness after the model's rules. A broken witness makes the model `fail`, and prints the path played and a `why` line with the reason, such as ``step 2, `up`, can't happen here``.
- **JSON** gives a witness `"kind": "witness"` and, when it is broken, a `reason`. A plain rule has neither key.
- **`--rule <id>`** selects a witness by its id. `earnest tla` does not export witnesses, and `earnest confirm` leaves them out.
- **`explore`** in `@earnestjs/model` plays witnesses the same way and gives the same results.

A Rust model writes a witness as a method marked `#[witness("...")]`, a chain of its actions from `self` and a condition on the state after them. See [Witnesses](/reference/typescript/#witnesses) and [Rust models](/reference/rust/#rules-about-runs-witnesses-and-setups).

## November 2026: check an XState machine from a test

The new `@earnestjs/xstate` package runs Earnest's search on a machine written with [XState](https://stately.ai/docs) v5. `model.getPaths(earnestPaths)` replaces `getShortestPaths()` in a test built on `createTestModel` from `@xstate/graph`. `checkMachine(machine, { events, rules })` gives the state count, `pass`, `fail` or `unfinished`, each rule's verdict with the shortest path of events, and the first stuck state. Declarations written with `m` bound the context and list each event's payloads. The machine needs no change. The [XState page](/integrations/xstate/) has the examples and the limits.

## November 2026: check an smlang state machine from a Rust test

The new `earnest_smlang` crate runs Earnest's search on a state machine written with [smlang](https://crates.io/crates/smlang) 0.8. A test hands `explore` the machine and the events to try, and gets the state count, `Pass`, `Fail` or `Unfinished`, each rule's verdict with the shortest path of events, the first stuck state, and a shortest path to every state to replay on the real machine. The `statemachine!` block needs only extra derives. The [smlang page](/integrations/smlang/) has the example and the limits.

## November 2026: search states in a test, with no model file

- **Rust:** `explore::<Model>(max_states)` in `earnest::model` searches a model inside a test, in the order `earnest verify` uses, and gives the state count, each rule's verdict, the first stuck state and shortest paths. `search` does the same for states that are not models.
- **TypeScript:** `search` in `@earnestjs/model` searches states that are plain objects, given the start states, a `key` and the `moves` from a state.

`explore` in Rust does not detect a field that leaves its `#[range]`, where `earnest verify` does. See [Rust models](/reference/rust/#searching-states-in-a-test) and [TypeScript models](/reference/typescript/#searching-states-that-are-not-a-model).

## November 2026: the TypeScript library is `@earnestjs/model`

The library's npm name changed from `@earnest/model` to `@earnestjs/model`, because the `earnest` scope on npm belongs to someone else. Change the import in every model file:

```ts
import { m } from "@earnestjs/model";
```

- **A `*.model.ts` file** with the old import is `unreadable`, and the message names the new import.
- **Any other `.ts` file** with the old import is no longer found as a model, so `earnest verify` skips it without a word. Search your project for `@earnest/model` to find these files.

## November 2026: a much faster search

`earnest verify` and `earnest report` take far less time and memory. What they print is the same as before: status, state numbers, findings and paths, for every `--jobs`.

Measured on a Linux machine with 4 CPUs and 16 GB, on grids of counters:

| Command | Before | Now |
|---|---|---|
| `verify`, 10 million states, 4 workers | 26.6 s, 2.7 GiB | 0.8 s, 0.2 GiB |
| `verify`, 10 million states, 1 worker | 58 s, 2.7 GiB | 2.4 s, 0.2 GiB |
| `verify`, 100 million states, 4 workers | did not fit in 16 GB | 9 s, 1.6 GiB |
| `report`, 1 million states | 5.3 s, 1.7 GiB | 1.9 s, 0.4 GiB |

- **Large models fit.** The search stores a state as a packed row of bits, not as a list of values. 100 million small states take 1.6 GiB.
- **More workers no longer slow a model down.** A model with 20,000 small levels took twice as long with `--jobs 4` as with `--jobs 1`. Now the search starts threads for a level only when the level has enough work for them, and that model takes the same time either way.
- **`report` builds only what it draws.** A chart of 20 arrows used to cost a labelled box for every state of the model.
- **Fixed: a wrong `pass` at a state limit.** With `--max-states`, a model that breaks a rule in a state inside the limit could print `pass`. It now prints `fail`.
- **Fixed: a rare crash.** With several workers on a busy machine, `verify` could end with a segmentation fault.

[Pull request 15](https://github.com/cpeaustriajc/earnest/pull/15) tells how it was done, round by round, with the measurements.
