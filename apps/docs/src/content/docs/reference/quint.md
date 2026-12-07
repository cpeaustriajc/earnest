---
title: Quint models
description: Mark the modules and properties of a Quint model with /// @check, check every .qnt file with earnest verify, and see how earnest reads a .qnt file as Quint 0.33.1 reads it, with no Quint and no Node.
---

`earnest verify` checks the Quint modules (`.qnt`) marked `/// @check` in a folder: each property marked the same way, and each run whose name ends in `Test`. Earnest reads the files itself, as Quint 0.33.1 reads them, then searches every reachable state as it does for a TypeScript or Rust model. No other file says what to check. `earnest verify` starts no `quint` and no Node; only [`earnest confirm --quint`](#confirming-a-check-with-quint) does.

## Checks marked in the model

Mark a module with a `/// @check` doc comment to make it a check, and mark its properties the same way. The other lines of a doc comment describe the check or are the rule's sentence, above or below the mark:

```quint title="specs/clock.qnt"
module Clock {
  const Limit: int
  var time: int
  action init = time' = 0
  action step = time' = if (time < Limit) time + 1 else 0
  /// @check
  /// The time stays between zero and the limit.
  val inRange = time >= 0 and time <= Limit
  /// @check broken
  /// The time reaches the limit, so it is not always below it.
  val belowLimit = time < Limit
  /// @check reachable
  /// The clock shows the limit.
  val atTop = time == Limit
  /// @check
  /// The time is in range in every state of every run.
  temporal alwaysInRange = always(inRange)
  val belowSix = time < 6
  run tickTest = init.then(step).expect(time == 1)
  run tickTwice = init.then(step).then(step).expect(time == 2)
}

/// The clock that counts to three.
/// @check
module Small {
  import Clock(Limit = 3).*
}

/// @check C::belowSix, C::tickTwice
module Large {
  import Clock(Limit = 5) as C
  action init = C::init
  action step = C::step
}
```

`earnest verify specs/` checks `Small` and `Large`:

```text
pass        Small  4 states  0 ms  4 rules, 1 run
  broken  belowLimit  (expected)
  reached  atTop
    start  time = 0
    1. step  time: 0 -> 1
    2. step  time: 1 -> 2
    3. step  time: 2 -> 3
    end    time = 3
pass        Large  6 states  0 ms  5 rules, 2 runs
  broken  belowLimit  (expected)
  reached  atTop
    start  time = 0
    1. step  time: 0 -> 1
    2. step  time: 1 -> 2
    3. step  time: 2 -> 3
    4. step  time: 3 -> 4
    5. step  time: 4 -> 5
    end    time = 5
2 models: 2 pass, 0 fail, 0 unfinished
```

| Mark | On | Means |
|---|---|---|
| `/// @check` | a `module` | the module is a check, named by the module's name |
| `/// @check a, b` | a `module` | the module is a check, and it also judges `a` and `b`, which it sees, as if they were marked `/// @check`. Only this check judges them |
| `/// @check broken a, b` | a `module` | the same, with `a` and `b` expected to break |
| `/// @check reachable a` | a `module` | the same, with a state expected to make the value `a` true |
| `/// @check init = a, step = b` | a `module` | the check starts from the action `a` and steps with the action `b`, as `quint verify --init a --step b` does. Either may be given alone; the other is the module's own `init` or `step`. It goes with the names the mark judges, as `/// @check init = badInit, step = badStep, guarded`. On a module whose doc has marks before it, it starts a check of its own; see [Another start or step](#another-start-or-step) |
| `/// @check` | a `val` or `def` of type `bool` with no parameters, or a `temporal` definition | the property must hold, in every check that sees it |
| `/// @check broken` | the same | the property must have a counterexample. See [Expected counterexamples](#expected-counterexamples) |
| `/// @check reachable` | a `val` or `def` of type `bool` | a reachable state must make it true. The result prints `reached  atTop` and the path to that state |
| `/// @check` | a `run` | the run is played, whatever its name |
| `/// @check broken` | a `run` | the run must fail |

`/// @view state` and `/// @view group` label the chart and judge nothing. They stand on a `val`, never on a module: a module's doc comment that holds `@view`, with or without names after it, is `unreadable`, and the message says to put the mark above the `val`. See [Chart labels](#chart-labels).

- Only a module whose own doc comment holds a mark is checked. A module with no mark is not judged, whatever runs it holds, so a spec, a helper or a sample is left alone. `Clock` is not marked; it also sets no `Limit`.
- A check judges every marked property it sees: its own, and those of the modules it imports, instantiates or that are exported to it, as `quint compile --main` resolves them. `inRange` counts in `Small`, and as `C::inRange` in `Large`.
- A property judged in one check and not in another is named in that check's doc comment, as `C::belowSix` in `Large`, and left unmarked in the spec. A name is written as the module sees it: `C::belowSix` under `import Clock(...) as C`, `belowSix` under `import Clock(...).*`.
- A list of names goes on over the next doc line when its line ends with a comma: `/// @check inRange,` then `///   small, tiny` judges all three, and `/// @check,` or `/// @check broken,` then `/// small` starts the list on the next line. A mark whose comma is followed by a line that is not names, such as a sentence, is `unreadable` at the mark, and the message says the comma made the list go on. A comma with no name after it, at the end of the doc comment or before a blank doc line, is `unreadable` with a message that says no names follow it. A doc line of a check's module made only of names the module sees, with no comma at the end of the line before, is `unreadable` at that line: it would be read as the check's sentence and judge nothing.
- A name a module's doc lists twice in one mark, as `/// @check small, small`, is `unreadable`, and the message says the name is listed twice. A name listed after two marks of one check, as `/// @check small` and `/// @check broken small`, is `unreadable` too; two checks of one module, as [Another start or step](#another-start-or-step) shows, may each name it. A mark on the definition and another word for that name in a check's doc are not two marks: the check's doc wins, and that is how one setup says a property of the spec breaks there.
- A mark on a `val` that does not give a boolean, such as `pure val K = 3`, is judged and is a `fault`: the message names the definition and its mark and says it does not give a boolean. The check fails.
- A check plays every run it sees whose name ends in `Test`, as `quint test --main` plays them, and every marked or named run. The runs of a module it imports are played as described in [Runs](#runs).
- A check whose module sees an `init` and a `step`, by those names or by the names its mark gives them, searches every reachable state. A check with no property to judge plays its runs and searches nothing: a check of runs only, whose line has no states field: `pass  OnlyRuns  0 ms  0 rules, 4 runs`. Its JSON keeps `"states": 0`.
- A mark may stand on any line of a doc comment, and a definition's doc comment holds one mark.
- The result line of each `.qnt` model counts its rules and its runs, `5 rules, 2 runs`. A mark lost to a typo, such as `/// @chek`, marks nothing, and the count goes down. The JSON lists each rule and run.
- Each of these is `unreadable`, at the line of the mark:
  - `@check` followed by a word earnest does not know, such as `@check reachble`;
  - `///@check` with no space after the slashes, which `quint parse` hands over as `check`, with or without names after it: earnest reads the `///@` in the source line;
  - `@Check` or `@CHECK`, a doc line whose first word is `@check` in another case: the message says the mark is written `@check`;
  - a `//` or `/* */` comment that starts with `@check` on the lines directly above a module, a `val`, a `temporal` definition or a run: a mark is a doc comment, `/// @check`, and a mark is removed by deleting it, not by commenting it out. A `@check` elsewhere in a comment, as in a URL or the middle of a line, is not read;
  - a second mark in one doc comment;
  - names after a mark on a definition, or an `init =` or a `step =` there: they go in a module's doc comment;
  - a mark on something no check judges: an `action`, a `var`, a `const`, an `import` or `instance`, a `type`, or a definition with parameters;
  - `@check reachable` on anything but a `val` or `def` value;
  - a name in a module's doc comment that the module does not see;
  - a marked module that leaves a constant unset: mark a module that sets it, as `module Small { import Clock(Limit = 3).* }`;
  - in a module's mark, an `init =` or a `step =` that names something the module does not see, something that is not an `action` with no parameters, or no name at all, one given twice, or one followed by an expression, such as `step = x + 1`: a mark holds names only, so the message says to declare the `action` and name it;
  - a marked module with a property to judge and no `init` or `step`, by those names or in its mark: the message shows the `/// @check init = ...` or `/// @check step = ...` to write, or the `action init = ...` or `action step = ...`;
  - a marked module with nothing to judge: no property and no run to play;
  - a marked definition or run that no check sees, such as a mark on a spec whose setups are not marked.
- A `reachable` mark that no reachable state meets prints `never reached  atTop` and fails the check. A search stopped by `--max-states` or `--time-limit` before it is judged prints `unknown  atTop`, and the model is `unfinished`, as for `broken`.
- In the JSON a `reachable` rule keeps its verdict, `broken` when the state was reached, and adds `"expected": "reached"`.
- A `.qnt` file with no marked module, such as a file of helpers, is not a model. Named on the command line, it is `unreadable`, and the problem says how to mark a module.
- Earnest reads the marks from the file parsed as Quint, so a mark is a `///` doc comment directly above the module or the definition. A `//` comment is not read.
- When compiling a check's module as Quint fails, the check is `unreadable` with Quint's first error line. Quint 0.33.1 fails this way on an instance of a module that has an instance itself, with a constant passed down, and earnest builds that check itself instead: see [Instances of instances](#instances-of-instances).
- `earnest verify --base <git ref>` lists the properties and runs each check gained, lost or changed since that commit: a new mark or run is `added`, an edited expression or a mark turned into `@check broken` is `changed`, and a new sentence is `reworded`. A check, or a whole file, that is unreadable now is `not compared  ...  unreadable now`, and its base rules are not listed as `removed`. A [check read in part](#a-check-read-in-part) is compared as any other check, from its marks. A file that can't be read at the base is `not compared  ...  unreadable at <base>: <line>:<column> <message>`. A reformatted file lists nothing. An edit of the model under a rule lists nothing either, though it may change the rule's verdict: a `val` the rule reads, the constant of an instance `import Spec(N = 3)`, `init` and `step`. The rule changes are not a list of what changed the verdicts; the results are. See [Rule changes](/reference/output/#quint-checks).

### Another start or step

A check that starts from another action or steps with another one names them in its mark, as Quint's `--init` and `--step` flags name them. A guard such as `Bug implies Inv` is a `val` that the mark names:

```quint title="specs/door.qnt"
module Door {
  var count: int
  action init = count' = 0
  action step = count' = if (count < 3) count + 1 else count
  action badInit = count' = 5
  action badStep = count' = if (count < 9) count + 2 else count
  val small = count <= 3
  val guarded = (count > 3) implies count <= 9
}

/// @check init = badInit, step = badStep, guarded
/// @check broken small
module Bad {
  import Door.*
}
```

`Bad` searches 3 states, as `quint verify --main Bad --backend tlc --init badInit --step badStep --invariants guarded` does. The marks that follow a mark choosing an `init` or a `step`, up to the next such mark, belong to its check: here `broken small` is judged from `badInit` too.

A module's doc can hold more than one check. Each mark that chooses an `init` or a `step`, after marks that don't or after another such mark, starts a check of its own, named after the module and what it chooses:

```quint title="specs/tank.qnt"
/// @check
/// @check broken init = bugInit, overflows
module Tank {
  var level: int
  action init = level' = 0
  action bugInit = level' = 4
  action step = level' = if (level < 5) level + 1 else level

  /// @check
  val bounded = level <= 5
  val overflows = level <= 4
  run fillTest = init.then(step).expect(level == 1)
}
```

`Tank` judges `bounded` from `init` and plays `fillTest`. `Tank (init = bugInit)` judges only `overflows`, from `bugInit`, as `quint verify --main Tank --init bugInit --invariants overflows` does, and plays no run, unless its marks name one. A check that chooses its start and names nothing judges the marked definitions the module sees, as the module's own check does. A name may be listed under each check. `--model "Tank (init = bugInit)"` chooses that check.

A second check can also be a module of its own that imports the spec under a name, and names what it sees under that name:

```quint title="specs/vault.qnt"
/// @check init = V::init, step = V::stepForever
/// @check broken V::nonNegative
module vaultForever {
  import vault as V
}
```

`--model` and `--rule` choose a subset on the command line. A run whose name does not end in `Test` and that a check must not play is left unmarked; one that must not be played anywhere is renamed.

## A checks file left over

Earnest no longer reads `earnest.quint.json`. A folder that still holds one is `unreadable` at that file, and nothing in the folder is checked by it; the `.qnt` files are checked by their marks as anywhere else. The message lists, for every entry of the file, what to write: the marks above the module, with its `file:line`, the names each judges, an `init = …` or `step = …` in the mark for an entry with another `init` or `step` (see [Another start or step](#another-start-or-step)), a `val` for each property the entry wrote as an expression, the module to add for an entry with a `name`, and the runs ending in `Test` that are played from now on although the entry left them out. In the text output the lines to write keep their own lines, so they can be copied:

```text
unreadable  old/earnest.quint.json
  old/earnest.quint.json:1:1  `earnest.quint.json`  earnest no longer reads `earnest.quint.json`: ...
      1. `clock.qnt`, the check of `Small`: write these lines above `module Small` (`clock.qnt:14`):
            /// @check inRange, alwaysInRange
      2. `clock.qnt`, the check of `Small` named `SmallBroken`: add this module to `clock.qnt`, and mark nothing in `Small` for it:
            /// @check init = V::init, step = V::step
            /// @check broken V::belowLimit
            module SmallBroken {
              import Clock(Limit = 3) as V
            }
            the runs of the entry can't be kept as they are: a check plays every run it sees whose name ends in `Test`, so `tickTest` is played from now on, which the entry left out
```

An entry that wrote a property as an expression, such as `"invariants": [{ "name": "nonNegative", "is": "n >= 0" }]`, is given the `val` to add with its mark: `/// @check nonNegative` above the module and `val nonNegative = n >= 0` inside it. An expression with no `name` gets the name `property`, then `property2`.

A setup module with definitions of its own and an `import Spec(...).*` can't be imported under a name without a second copy of its state, so for it the message lists the lines to add to a copy of the module instead of a module to paste. Those lines name what the import gives after the import's name, as `val atMostTwo = V::x <= 2` for the entry's `x <= 2`, and the copy's `init` and `step` are named in its mark, as `/// @check init = V::badInit`. Only an `init` or `step` the entry wrote as an expression, which a mark can't hold, is an `action` line that takes the place of the copy's own, and it is listed as such. A name bound inside the expression, as the `x` of `S.forall(x => x > 0)`, and the label of a `match` branch are left as written.

## Expected counterexamples

A known bug can stay in the spec as a property that must break. Mark it `/// @check broken`, and the check passes while the bug is there:

```quint title="specs/vault.qnt"
module vault {
  pure val Max = 3

  var balance: int
  var opened: int

  action init = all { balance' = 0, opened' = 0 }
  action deposit = all { balance < Max, balance' = balance + 1, opened' = opened }
  action withdraw = all { balance > -1, balance' = balance - 1, opened' = opened }
  action step = any { deposit, withdraw }
  action reopen = all { balance' = 0, opened' = opened + 1 }
  action stepForever = any { step, reopen }

  val atMostMax = balance <= Max
  val nonNegative = balance >= 0
}

/// @check
module vaultLimits {
  import vault as V
  action init = V::init
  action step = V::step
  /// @check
  val atMostMax = V::atMostMax
}

/// @check
module vaultKnownBugs {
  import vault as V
  action init = V::init
  action step = V::step
  /// @check
  val atMostMax = V::atMostMax
  /// @check broken
  /// A withdrawal at zero takes the balance below zero.
  val nonNegative = V::nonNegative
}

/// @check
module vaultForever {
  import vault as V
  action init = V::init
  action step = V::stepForever
  /// @check broken
  val nonNegative = V::nonNegative
}
```

The three checks are three modules that import `vault`. `vaultForever` has no end, since `reopen` counts up forever:

```text
pass        vaultLimits  5 states  0 ms  1 rule, 0 runs
pass        vaultKnownBugs  5 states  0 ms  2 rules, 0 runs
  broken  nonNegative  (expected)
pass        vaultForever  8 states  0 ms  1 rule, 0 runs  (every expected counterexample was found)
  broken  nonNegative  (expected)
3 models: 3 pass, 0 fail, 0 unfinished
```

`quint verify --backend tlc` gives the same verdicts: no violation of `atMostMax`, and the counterexample `balance = 0`, then `balance = -1`, for `nonNegative` with either step.

`/// @check broken` marks an invariant (a `val` or `def` of type `bool`), a temporal property or a run. A mark on any other definition makes the check `unreadable` and names it. A property marked so is judged so:

| Its verdict | The expectation | The check |
|---|---|---|
| `broken` | met | passes, if every other property holds |
| `holds` | not met | `fail` |
| `unknown` | not judged | `unfinished`, or `fail` when a fault made it unknown |

A temporal property that earnest checks in parts, `P`, `P#2`, …, is met when at least one part is broken, as `quint verify` expects the property as a whole to have a counterexample.

A met expectation prints one line, `broken  nonNegative  (expected)`, with no path under it. The path is in the JSON and in `earnest report`. One that is not met prints `holds  nonNegative  a counterexample was expected`. In the JSON both keep their verdict and add `"expected": "broken"`; see [the JSON output](/reference/output/#json-output).

### A counterexample in a named state

`/// @check broken` is met by any counterexample. When a rule can break in more than one way, mark `BugState implies Rule` instead of `Rule`: it breaks only in a state where `BugState` is true and `Rule` is false. In this tank, `drain` and `leak` can each take the level below zero, and `drained` is true just after a drain:

```quint title="specs/tank.qnt"
/// @check
module tank {
  var level: int
  var drained: bool

  action init = all { level' = 1, drained' = false }
  action drain = all { level > 0, level' = level - 2, drained' = true }
  action leak = all { level > -1, level' = level - 1, drained' = false }
  action step = any { drain, leak }

  /// @check broken
  /// A drain takes the level below zero.
  val drainKeepsLevel = drained implies level >= 0
}
```

```text
pass        tank  4 states  0 ms  1 rule, 0 runs  (every expected counterexample was found)
  broken  drainKeepsLevel  (expected)
```

When a fix makes `drain` set the level to 0, `drainKeepsLevel` holds and the check fails with `holds  drainKeepsLevel  a counterexample was expected`. A plain `/// @check broken` on `level >= 0` would still pass, because `leak` still breaks it. To start from the state before the bug, name another start in the mark, as in `/// @check broken init = bugStart, drainKeepsLevel` (see [Another start or step](#another-start-or-step)).

### Stopping once every counterexample is found

When every property the check judges is marked `broken` or `reachable` and is an invariant, or a temporal property that earnest reads as one (`always(P)`, or such parts of an `and`), the search stops at the end of the level in which it finds the last of them broken or reached. A state marked `reachable` counts as a counterexample here: it is the counterexample of "no state makes it true". A property in parts stops the search only once every part is broken. The model is `pass`, its count is the states found so far, and the result line ends with `(every expected counterexample was found)`. The search goes breadth first and stops only at the end of a level, so each counterexample is a shortest one, as in a full search. Runs need no search and are played as usual.

A check that also lists an invariant that must hold, or a temporal property about runs such as `eventually(P)`, searches every state: `vaultKnownBugs` above counts all 5. With `--rule nonNegative`, only that rule is judged, so `vaultKnownBugs` stops too. `--rule` that names a run plays the run from the start states with no search, as a check that lists only runs does, so a model without end gives the run's verdict and counts its start states only.

`earnest report` and `earnest chart` stop in the same way. `earnest confirm` searches every state, so its count can be set beside TLC's. On a model with no end that search stops at the state or time limit; `earnest confirm --quint` then searches again, stopping as `earnest verify` does, and compares each expected counterexample with `quint verify`, without comparing state counts, as a count of the whole model never comes. On `vaultKnownBugs` it gives `same`.

## Chart labels

`earnest chart` and `earnest report` label each state with every variable, `base = Set(1), server = Set(1), screen = Set(), ...`, until the model says otherwise. Mark a `val` with `/// @view state` to label each state with that value instead, and a `val` with `/// @view group` to draw each state inside a box labelled with that value:

```quint title="specs/light.qnt"
/// @check
module light {
  type Color = Red | Amber | Green
  var color: Color
  var cars: int
  action init = all { color' = Red, cars' = 0 }
  action change = all {
    color' = match color { | Red => Green | Green => Amber | Amber => Red },
    cars' = cars,
  }
  action arrive = all { cars < 2, cars' = cars + 1, color' = color }
  action pass = all { color == Green, cars > 0, cars' = cars - 1, color' = color }
  action step = any { change, arrive, pass }
  /// @check
  val fewCars = cars <= 2
  /// @view state
  val shown = (color, cars)
  /// @view group
  val side = match color { | Red => "stop" | Amber => "stop" | Green => "go" }
}
```

`earnest chart specs/light.qnt --max-arrows 50` prints, in part:

```text
stateDiagram-v2
    state "stop" as g0 {
        state "(Red, 0)" as s0
        state "(Red, 1)" as s2
        ...
    }
    state "go" as g1 {
        state "(Green, 0)" as s1
        ...
    }
```

- A text prints without quotes. Any other value prints as in [How values print](#how-values-print): `(Red, 0)` for a tuple, `{ retried: 1 }` for a record.
- States with the same label and the same group are drawn as one box, so a label that leaves out a part of the state merges the states that differ only there. A box is drawn as broken when any of its states breaks a rule, and as an end when any of them is one.
- A chart draws 20 arrows unless `--max-arrows` says otherwise, and the boxes those arrows reach. A label that merges many states may still need more: pass `--max-arrows 50` to see every box of a small chart.
- A label that faults in a state, by earnest's own rules for integers (a `/` or `%` by zero) or `getOnlyElement` of a set that is not of one item, prints `?` for that state, and every such state of one group shares one `?` box. `earnest verify` is not affected: a label is evaluated only to draw the chart.
- Quint has no way to join texts or to write a number as text, so a label is either a record or a tuple of the parts to show, or an `if` or `match` that gives a text:

```quint
/// @view state
val seen =
  if (screen == Orders) "all shown"
  else if (screen.size() > 0) "some shown"
  else if (server.size() > 0) "accepted, none shown"
  else if (base.size() > 0) "placed"
  else "nothing placed"
```

- A check uses the `@view state` and `@view group` definitions it sees, its own and those its imports and exports bring, as it sees marked properties. In `module Named { import Spec(Limit = 2) as S ... }` a `@view state` on `Spec`'s `stage` labels `Named`'s states, as `S::stage`.
- A label of the check's own module wins over the labels it imports, for `@view state` and for `@view group` each:

| The check's own module has | It imports | The chart is labelled by |
|---|---|---|
| one `@view state` | any number | its own; the imported ones are not used in this check |
| none | one | the imported one |
| none | two or more, such as `S::shown` and `T::shown` of `import Spec(N = 1) as S` and `import Spec(N = 2) as T` | nothing: the check is `unreadable`, and the message names them and says to mark a `val` of the check to choose |
| two | any number | nothing: the check is `unreadable`, and the message names both |

  So one setup of a spec can label its chart its own way while another takes the spec's labels. A module brought by more than one import of one instance, as `import Spec.*` beside `import Spec as P` and `export P.*`, brings one label; two instances of one spec bring two.
- A label is a `val`, `pure val`, `def` or `pure def` with no parameters, which Quint treats alike: each is a value. A `def` label in a spec leaves its setups built from the file typechecked as Quint, as a `val` does.
- A label never changes what is checked: the verdicts, the state count, the variables searched and the result line are the same with and without the marks. Earnest compiles each label as Quint after the check's invariants as an equality of the label with itself, `--invariant "inRange,seen == seen,retried == retried"`, so that the compiled module keeps the labels' definitions. Quint writes `and(inRange, eq(seen, seen), eq(retried, retried))`, which is well typed for a label of any type and true in every state, and which `quint typecheck` accepts. Earnest takes each `eq(name, name)` out of the compiled JSON again before it reads the invariants, leaving every other byte, numbers among them, as Quint wrote it, and refuses the check when the invariants do not end with those equalities. A setup built from the file typechecked as Quint gets its labels as the same equalities, and stays built from the typecheck, so its imported runs are still played.
- A check that plays only runs searches nothing and draws no chart, so it uses no label. `confirm --quint`, `confirm --tlc` and `earnest tla` leave the labels out.
- A `val` may carry both a `@check` and a `@view` mark: the property is judged, and the chart shows `true` or `false`. The lines of the doc comment other than the marks are the rule's sentence. A `val` holds at most one `@view` mark.
- Each of these is `unreadable`, at the line of the mark:
  - `@view` with no word after it, or a word other than `state` or `group`, such as `@view title`;
  - anything after the word, such as `@view state, phase`;
  - `///@view state` with no space after the slashes, which `quint parse` hands over as `view state`: earnest reads the `///@` in the source line;
  - a second `@view` mark in one doc comment;
  - `@view` on anything but a `val`, `pure val`, `def` or `pure def` with no parameters: a definition with parameters, a `nondet`, an `action`, a `temporal` definition, a `run`, a `var`, a `const`, or a module;
  - a check with two `@view state` definitions of its own, or none of its own and two it imports, and the same for `@view group`: the message names them;
  - `@view` in another letter case, as `/// @View state`, and `@view` in a comment, which Quint does not keep, `// @view state` or `/** @view state */`, on the lines directly above a declaration: the message shows `/// @view state`. A doc line is a mark only when it starts with `@view` or `@check`, so a misspelling such as `/// @vew state` is read as a sentence, and the chart keeps the labels it had;
  - a label that reads a variable that `init`, `step` and the checked properties do not read, since the search does not hold that variable;
  - a label the reader can't read, such as one that uses `chooseSome`: the message is the reader's own, and says what to write;
  - a `@view` definition that no check that searches sees;
  - a check whose compile as Quint fails when it is asked to keep a label as `name == name`, while it compiles without the label: the message gives Quint's error;
  - a label with which a setup can't be built from the file typechecked as Quint while it can without it;
  - a compiled module whose invariants do not end with `eq(name, name)` for each label the check was compiled with. A label is never judged as an invariant.

## Which `.qnt` files are checked

| You run | What is checked |
|---|---|
| `earnest verify` or `earnest verify specs/` | Every module marked `/// @check` in the `.qnt` files below the folders searched |
| `earnest verify specs/clock.qnt` | The marked modules of `clock.qnt` |
| `earnest verify compiled/small.json` | The JSON `quint compile --target json` wrote, read with no Node |

A `.qnt` file named on the command line with no marked module is `unreadable`, and the problem says how to mark one. In a folder, earnest parses a `.qnt` file once, for its marks, when its text holds `@check` or `@view` anywhere and in any case, or `///` followed by `check` or `view`. Such text in a plain word, as in `@checkout`, also gets the file parsed. Any other file is not parsed: it costs the reading of its text, and a mistake in it shows only in a check that imports it.

Folders named `node_modules`, `target`, `dist`, `build`, and any folder starting with `.` are skipped, as for other model files.

## How earnest reads a `.qnt` file

Earnest reads a `.qnt` file with a Quint front end of its own, which writes in memory what Quint 0.33.1's `quint parse`, `quint typecheck` and `quint compile --target json` write, and reads that as it read Quint's output. No `quint` and no Node are needed, and none is started. A project that pins another version of Quint gets Quint 0.33.1's reading from `earnest verify`; [`earnest confirm --quint`](#confirming-a-check-with-quint) runs the project's own Quint, so a difference shows there. A file Quint 0.33.1 refuses is `unreadable` with Quint's code, line and column. The few places where earnest knowingly reads otherwise than Quint, each stricter, are listed in [`tasks/quint/README.md`](https://github.com/cpeaustriajc/earnest/blob/main/tasks/quint/README.md).

Below, each step is named by the `quint` command whose output earnest makes.

First, earnest reads each listed `.qnt` file that may hold a mark once, as `quint parse specs/clock.qnt --out ... --source-map ...` would, to learn which files the module reads and where each definition is.

Then, for each file with a check of a setup module, or a check of runs only whose module declares no `init` or no `step` of its own, it typechecks the file once, as `quint typecheck specs/clock.qnt --out ...` would, whatever the number of checks in the file. A setup module instantiates a spec, with `.*` or under a name (`as C`):

```quint
module Small {
  import Clock(MaxTime = 3, Nodes = Set("a", "b")).*
  val neverLate = time < MaxTime
}
```

For such a check, earnest builds from the file typechecked as Quint the module that `quint compile --main Small` would give. It takes the definitions of `Clock` that the check reaches, under the names Quint gives them (`Small::Clock::time`), with each constant replaced by the expression the import gives it. It adds the definitions of `Small` and the check's `init`, `step`, invariants and temporal properties. A check of runs only gets no `init` or `step` when the module lacks either, so the compile is never asked for one, and its module may also declare variables of its own and import a spec with variables plainly (`import Spec as Main`, `import Spec.*`, with or without `from`), with no instance at all. The runs of a spec imported plainly are played too, as `quint test` plays them (`Main::specTest`, printed `specTest`). No compile runs. Earnest builds a setup module made of any of these:

| In the setup module | Example | Names |
|---|---|---|
| A whole instance | `import Clock(MaxTime = 3).*` | `init`, `time` |
| An instance under a name | `import Clock(MaxTime = 8) as C` | `C::init`, or the setup's own `action init = C::init` |
| A constant given by a name | `import Clock(MaxTime = Limit).*`, with `pure val Limit = 3` in the setup or in a module it imports | |
| Several instances | `import Clock(MaxTime = 3).*` with `import Net(Size = 2).*`, or `import Clock(MaxTime = 2) as P` with `import Clock(MaxTime = 3) as R` | `P::init`, `R::init` |
| An exported instance | `import Clock(MaxTime = 1) as C` with `export C.*` | `init`, as if imported whole |
| A module of definitions | `import Lib.*` or `import Lib as L` | `twice`, `L::twice` |
| Definitions of its own | `val neverLate = time < MaxTime` | `neverLate` |
| A spec imported whole | `import Light.*`, where `Light` has variables, types (of its own or from a types module in another file), `assume`s and helpers imported under a name (`import Lib as L`) | `color`, `L::inc` |
| An instance of a spec that has instances | `import Mid(M = 3).*`, where `Mid` has `import Base(K = M) as B` and `export B.*` | `init`, as `Mid` exports it |
| A module that holds instances | `import Small.*` or `import Small as S`, where `Small` has `import Base(K = 3) as B` and `export B.*` | `init`, `S::init` |

The spec declares constants, variables, definitions, types and `assume`s, and may import whole modules of definitions and types, from its own file or another, at any depth: a types module (`import types.* from "./types"`, `import Types as T`), helpers with `pure def` and `pure val`, helpers that import helpers, one name alone (`import Lib.twice`) and modules with variables (`import Counter.*`), which it may export (`export Counter.*`). It may also instantiate other specs, at any depth, as [Instances of instances](#instances-of-instances) says. A project laid out as a types module, a spec with constants and a file of setups is checked from one parse and one typecheck of each file, and the spec's runs are played in each setup. A module the spec and the setup both import, or two specs, is copied for each, as `quint compile` copies it. Quint 0.33.1's own `quint compile`, and so `quint verify`, stops with an internal error (`Name 'S::Spec::T::Up' not found`) on a spec that imports under a name; earnest reads it as the same spec written with `.*`, and `quint test` plays its runs as earnest does. `init`, `step`, each invariant and each temporal property must name one definition, in the way the setup module sees it: its own, a whole instance's, or `C::name`.

A spec imported whole with `import Spec.*` is built as `quint compile` writes it: its `assume`s are left out, as `quint compile --main` leaves out those of a module it imports and as Quint's TLC run does not check them, so a false one stops nothing there. A setup that imports one name alone itself (`import Limit.L`), and a setup that imports one module both whole and under a name in the same module, are compiled, and the imported modules' runs, which `quint compile` drops, are not played: a check that sees such a run is `unfinished`, as [Runs](#runs) says. Earnest passes `--init` and `--step` from the module's mark, or `init` and `step`, when the module sees them, and otherwise those of a module it imports (`--init Main::init --step Main::step`), so it compiles once. The search is still skipped. Only when every compile fails is the check `unreadable`, with Quint's error and the names to give. Every other check is compiled, one compile for each, up to `--jobs` at a time, as this command would compile it: That covers a module that is not a setup, one name imported alone into the setup itself (`import Limit.L`), and a name Quint would refuse, so that Quint's own error is reported. A typecheck that fails also falls back to a compile for each check of the file, which reports Quint's error:

```sh
quint compile --target json --main Small --init init --step step --invariant inRange --temporal allHeard specs/clock.qnt
```

Several invariants or temporal properties are joined by commas. `--invariant` and `--temporal` are left out when the list is empty. A check with [chart labels](#chart-labels) lists the `@view state` and then the `@view group` definition at the end of `--invariant`, each as `name == name`, and of the module built from the file typechecked as Quint, so that the compiled module keeps them; earnest takes them out of the invariants before it reads the JSON. The JSON is what `quint compile` writes to the standard output: `--out` writes the modules before they are flattened.

A file that does not parse, or names something that is not there, is `unreadable` at the place Quint gives, with its code: ``specs/clock.qnt:4:22  parsing as Quint  [QNT404] Name 'y' not found``. A compile that fails makes its check `unreadable` with the first error line Quint prints, at the line and column Quint gives:

```text
unreadable  specs/clock.qnt  Small
  specs/clock.qnt:4:22  compiling `Small` as Quint  Error [QNT000]: Couldn't unify int and bool
```

When the reader refuses a construct of a compiled module, the source map from `quint parse` gives its line. A construct of the module itself is reported at its own place. One flattened in from an imported module, whose ids `quint parse` never gave, is reported at the definition it is in, found by name. When neither is known, the problem is at line 1, column 1.

Each piece of a check is read on its own: `init`, each action of the step's `any`, each listed invariant, each listed temporal property and each played run. Each piece that holds a construct earnest refuses gives one problem, the first it reaches, so one `earnest verify` shows every piece to change. A construct reached from two pieces, such as an action that the step and a run both play, is listed once. The pieces earnest reads are still judged, as [A check read in part](#a-check-read-in-part) says.

### A check read in part

A check with a piece earnest can't read judges every other piece and never ends `pass`. A property or run that holds a refused construct, or reaches one through a definition it uses, is left out and is not judged. In this file `chooseSome` is refused on purpose, and `small` is still judged:

```quint title="specs/spec.qnt"
module Spec {
  var x: int
  action init = x' = 0
  action step = x' = if (x < 3) x + 1 else 0
  /// @check
  val small = x <= 3
  /// @check
  val picked = Set(1, 2).chooseSome() <= 2
}

/// @check
module S {
  import Spec.*
}
```

`earnest verify specs/spec.qnt` prints the check's result line with `unreadable` as its status, a `note` line that names what was not judged, and each problem, in the order of the file, then exits `1`:

```text
unreadable  S  4 states  0 ms  1 rule, 0 runs
  note  not judged: picked (each reaches what the checker can't read, listed below, so the check does not pass)
  specs/spec.qnt:8:16  `chooseSome`  `chooseSome`, whose choice Quint's backends make differently, is not read: ..., in the definition `picked`
1 model: 0 pass, 0 fail, 0 unfinished, 1 unreadable
```

- A property or run that was read and is broken makes the check `fail`, with the same `note` and problem lines under the result line, then the broken rule. A `/// @check broken` property found broken does not: the check is still `unreadable`.
- A temporal property whose fairness can't be read, such as `strongFair(A, vars)`, is not judged at all. It is never judged without the fairness it names.
- When `init`, the step or one of the step's actions can't be read, nothing is searched: every invariant and temporal property is in `not judged`, whether or not it was read, and the check has no states. Each run whose first action is not `init` and which reaches nothing refused is still played. A run that starts with `init`, or plays a refused action, is not judged.
- A whole check is still `unreadable` with nothing judged when the module itself can't be read, a compile fails, an `assume` is false or has no value, a chart label can't be read, or a mark names a run the module lacks.
- `--rule` with a name that was not judged, or with one that was, prints the same `unreadable` line: a check read in part never passes, whatever is asked.
- In `--json` the check's `status` is `"unreadable"` (or `"fail"`), its `rules` hold what was judged, `notJudged` lists the rest, and the problems are in the top-level `unreadable` list. See [JSON output](/reference/output/#json-output).
- `earnest report` writes the check's section with **unreadable** as its result, and the `note` and problem lines at the top of its block, and exits `1`.
- `earnest confirm --quint` does not compare a check read in part: it says `not compared` and names what was not judged.
- The [result cache](#the-cache) keeps a check read in part as it keeps any other: a second run prints the same lines, ending `(cached)`.

### Instances of instances

A spec may instantiate a module itself, at any depth, with each constant passed down from the check:

```quint title="specs/nested.qnt"
module Base {
  const K: int
  var v: int
  action init = v' = 0
  action step = v' = (v + 1) % K
  run upTest = init.then(step).expect(v == 1)
}
module Mid {
  const M: int
  import Base(K = M) as B
  export B.*
  run midTest = B::init.then(B::step).expect(B::v == 1)
}
/// @check
module Top {
  import Mid(M = 3).*
  run topTest = init.then(step).then(step).expect(v == 2)
}
```

Earnest builds `Top` from the file typechecked as Quint. `K` is `M`, read where `Base(K = M)` is written, and `M` is 3, so `K` is 3. What a spec's own instance holds is seen from the check only through `export B.*`, as Quint sees it, and its runs whose name ends in `Test` are played only then, as `quint test --main Top` plays them: `upTest`, `midTest` and `topTest`. A check module that only imports modules that hold instances, as `module All { import Small.* }`, is built the same way, and so are its properties. Through `import … as`, `.*` and `export`, the constants keep their values at every depth.

Earnest differs from Quint 0.33.1 on purpose here, because Quint loses a constant that the instances do set, and a verdict built on a lost constant is not the model's. Quint's flattener hands on a spec's uninstantiated definitions through `export P.*` of a named instance, open upstream as [quint-co/quint#1148](https://github.com/quint-co/quint/issues/1148) ("Flattening does not support all export use cases"). Earnest judges every run and property that reaches an instance through `export` with that instance's constants, as the same model written flat (`import Spec(N = 3).*` in the check) is judged by `quint test` and `quint verify`:

- `quint compile`, and so `quint verify`, stops with `Internal error while flattening [QNT404] Name 'Top::Mid::K' not found`. Earnest searches the model, with the verdicts and state counts that `quint verify --backend tlc` gives for the same model written flat, `module Flat { import Base(K = 3).* }`.
- `quint compile` of a check that imports a module holding an instance, `import Small.*` where `Small` has `import Base(K = 3) as S` and `export S.*`, keeps `const K` with no value, and TLC stops on it. Earnest gives `K` the value 3.
- `quint test` faults on such a run with `[QNT500]: Uninitialized const K`: `Top::Mid::upTest` above, and every run of a check three instances deep, its own runs included. Earnest plays the run with the value the instances give and reports the verdict that value gives: `upTest` holds. Every other run gets `quint test`'s verdict.

These are the shapes compared, with Quint 0.33.1's answer (`quint test --backend typescript`, `quint verify --backend tlc`) and earnest's. The flat copy gives earnest's answer in every row:

| Shape | Quint 0.33.1 | Earnest |
|---|---|---|
| `Top { import Mid(M = 3).* }`, `Mid { import Base(K = M) as B  export B.* }` | `midTest`, `topTest` pass; `Top::Mid::upTest` `QNT500`; compile stops | 3 runs hold |
| The same with `import Mid(M = 3) as T` | `Top::T::midTest`, `topTest` pass; `upTest` `QNT500` | runs hold, as written |
| Three deep, `X = 3`, `M = X + 2`, `K = M` | every run `QNT500`; compile stops | 5 states; `small`, `wide` hold, `tiny` broken; 4 runs hold |
| `Mid` without `export`, own `init = B::init` | `Top::Mid::midTest`, `topTest` pass; `upTest` not played | the same two runs hold; `upTest` not played |
| `All { import Small.* }`, `Small { import Base(K = 3) as S  export S.* }` | every run `QNT500`; compile keeps `const K` unset, TLC stops | 3 states; `ok`, `small` hold, `low` broken; 3 runs hold |
| `Inside { import Hidden as H }`, `Hidden { import Base(K = 4).* }` | `H::hiddenTest` passes; 4 states | the same |
| A spec with `import Lib.twice`, or with `import Counter.*` of a module with variables | compiled as earnest builds it | the same declarations, in Quint's order |

A spec or a test module that instantiates one module twice, as `import Base(K = 2) as P` with `import Base(K = 3) as R` inside `Mid`, is built with a copy of `Base` for each instance, so `P::v` and `R::v` are two variables and each `K` keeps its own value. A check that only imports test modules, `module All { import CounterTest as CounterTest }`, plays every run `quint test --main All` plays, whether each test module instantiates a spec with constants or imports a stateful spec directly (`import Counter.*`), and also when the test module imports a module that holds an instance of its own, exports one name (`export Lib.double`) or a module under a name (`export Lib as L`, whose runs Quint plays as `T::L::libTest`), or when the check imports one run alone, `import CounterTest.reachesMaxTest`. Like `quint test`, it plays the runs of the modules it imports, not those of modules they import: a run that a played run calls is not played itself, and a check whose runs all sit two imports down plays none and passes, as `quint test` does, and its result line says so (`it plays no run, ...`) and names the module to mark to play them; a check that sees no property and no run in any other way is `unreadable`. Two instances of `Mid` in the check itself, `import Mid(M = 2) as P` with `import Mid(M = 3) as R`, are built the same way.

A check of runs only that earnest still can't build is compiled as Quint, which needs an `init` and a `step` the check's module sees. When no `init` and `step` it sees compiles, the check is `unreadable` at the module's line. When a module it imports has them, but only inside an instance the import does not show, the message names that module, the one that keeps the check from being built when there is one: put the `/// @check` mark on it instead.

### How deep a file may nest

Earnest reads expressions and types nested up to 2,000 deep in the text, such as 2,000 `not(` or `Set(` inside each other, and up to 4,000 deep in Quint's tree, which a flat sum of 4,000 terms already is (`x + x + ...` is a tree as deep as it has terms). A file nested deeper is `unreadable` at the place of the first expression past the bound:

```text
unreadable  specs/deep.qnt
  specs/deep.qnt:7:8015  parsing as Quint  expressions or types here are nested more than 2000 deep, deeper than earnest reads
```

Past the second bound the message ends `nested more than 4000 deep in Quint's tree, deeper than earnest reads`.

A released build of earnest reads files up to these bounds even with 1 MiB of stack. One case is bounded lower: in a debug build of earnest, when earnest can't start its large thread so the command runs on the system's stack, and that stack is 1 MiB (Linux and macOS give 8 MiB), one expression chained more than 3,783 long, such as a sum of more terms, overflows the stack after the check is judged.

These are earnest's bounds, not Quint's. Quint 0.33.1 itself overflows its stack well before them on some shapes, such as a `Set` 1,000 deep or a sum of 1,000 terms; [`confirm --quint`](#confirming-a-check-with-quint) then says `cannot`. A file nested a few hundred deep reads in seconds, but a deep type, such as a `Set` or a record nested 500 deep, can take minutes, as it takes Quint.

### How large a file's types may grow

The types of one file may hold up to 5,000,000 type nodes, each id's type counted whole. Types that many ids share grow fastest: a `match` of n cases over a sum type of n variants holds about 6n² nodes, so earnest reads such a file up to 910 cases and refuses 911. A file past the bound is `unreadable`, and the message ends `more than earnest keeps in memory: this is earnest's guard on memory, not a rule of Quint's`.

This is earnest's guard on memory, not a rule of Quint's. It is set by what `earnest verify` needs for the text Quint's typecheck and compile write, which grows with the square of the cases. At 910 cases a run takes up to 3.8 GB. Quint 0.33.1 itself typechecks a `match` of 2,500 cases.

## What is read today

The reader takes variables of every type but operators: integers, booleans, text, records, tuples, sets, maps, lists and variants, with their operators (`match` among them). It also takes `if`, `let`, `nondet`, actions with parameters, the listed invariants, and the listed temporal properties with the weak fairness they name.

An integer has no size limit, as in `quint test` and `quint run`: sums, products, powers, comparisons, the ends of a range, map keys, set items, paths, the chart, the JSON and `earnest tla` all keep every digit, and a literal past 64 bits is read as written. `assert(2^70 > 2^64)` holds, and a counter that passes `9223372036854775807` goes on to `9223372036854775808`. A model whose numbers fit in 64 bits is searched as fast as before; a number past them is held in a form of its own only where one appears. Three things still stop a check:

- `/` or `%` by zero is a fault (`takes a division or a remainder by zero`), as it has no value.
- A power whose exponent is past 32 bits, such as `2^(2^32)`, is a fault (`computes a number too large to hold`).
- The caps that keep a search finite: a range of more than 1,000,000 numbers built in an expression, a `nondet` over more than 1,000,000 values and `powerset` of 20 items or more.

A TypeScript model keeps JavaScript's safe integers and a Rust model its integer types; see [TypeScript models](/reference/typescript/) and [Rust models](/reference/rust/). TLC holds 32 bits, so `earnest confirm` says `cannot` for a model past them ([When it prints `cannot`](#when-it-prints-cannot)).

### Division and remainder

For every divisor but zero, at any size, `/` and `%` follow one rule:

- `a / b` is the floor of the exact quotient: `(-7) / 2 == -4`, `7 / (-2) == -4`, `(-7) / (-2) == 3`. This is how TLA+ defines `\div` and how Quint's TLC run computes `/`.
- `a % b` is `a - b * (a / b)`, so `a == b * (a / b) + a % b` always holds and the remainder has the sign of `b`: `(-7) % 2 == 1`, `7 % (-2) == -1`, `(-7) % (-2) == -1`.

Quint 0.33.1's own tools disagree with each other where a number is negative:

| Expression | Earnest | `quint test --backend typescript` | `quint verify --backend tlc` |
|---|---|---|---|
| `(-7) / 2` | `-4` | `-3` | `-4` |
| `(-7) % 2` | `1` | `-1` | `1` |
| `7 / (-2)` | `-4` | `-3` | `-4` |
| `(-7) / (-2)` | `3` | `3` | `3` |
| `7 % (-2)` | `-1` | `1` | stops: `The second argument of % should be a positive number` |
| `(-7) % (-2)` | `-1` | `-1` | stops, as above |
| `(-18446744073709551617) / 2` | `-9223372036854775809` | `-9223372036854775808` | stops: `TLC can't handle a number this big.` |
| `7 / 0`, `7 % 0` | fault | stops: `Division by zero` | stops: `The second argument of \div is 0.`, and for `%` the message above |

`quint test` truncates toward zero, at every size. `earnest confirm --quint` names that cause on each run it compares, and names TLC's refusal of `%` by a negative number on each property ([When it prints `cannot`](#when-it-prints-cannot)). `earnest tla` writes `/` and `%` with a positive divisor only, which TLA+ defines (`FlooredDivision(a, b)`, with `(-a) \div (-b)` for a negative `b`), so TLC computes earnest's answers.

Actions may be joined with `all`, `any`, `if (c) A else B` and `match`. Where Quint reads a condition (a `val`, a `def`, an invariant, a guard, an `expect`, an argument, inside `forall` or `filter`), an `all { … }` whose items assign nothing is `and`, and an `any { … }` is `or`, as both `quint run` and `quint verify --backend tlc` read them: `val TypeOK = all { n >= 0, n <= 3 }`. A `match` whose branches are actions, in `init`, in a step or in a run step, is one action for each branch, which can happen only when the value has that branch's variant, with the variant's value bound to the branch's name; a `_` branch covers the variants the earlier branches do not name:

```quint
action step = match order {
  | Move(n) => all { x' = x + n, order' = order }
  | _ => all { x' = x, order' = Move(1) }
}
```

An `assert(P)` inside an action (not as a run step, see [Runs](#runs)) is part of the action's condition. While `P` is true it changes nothing, as in both of Quint's backends. Where it is false, Quint's backends disagree: `quint run` and `quint test` stop with `Assertion failed`, and `quint verify --backend tlc` reads it as a guard that keeps the action from happening. Earnest reports a `fault` finding, "finds an `assert` false", with the path to the state, and the rules it could not judge there are `unknown`.

A temporal property's fairness is `weakFair(A, vars)`, where `A` is the step or one of its top-level actions, and `vars` names some or all of the state variables. `vars` may be any expression that changes whenever one of its variables does: a tuple in any order (`(x, y)`), a record (`{ a: x, b: y }`), a list, `Set(x)` of one variable, any nesting of these, and a `val` that is one, through any chain of `val`s, as Quint's own `val vars = (x, y)`. An expression that can stay the same while a variable changes, such as `x + y`, `Set(x, y)` or `x.size()`, is refused with the expression and a tuple to write instead. As in TLA+, a step counts for the fairness only when it changes one of the variables `vars` names, so `weakFair(tick, (x))` is not met by a `tick` that changes only `y`. At the top of a property, or of what fairness `implies`, `not(eventually(P))` is read as `always(not(P))`, and `not(always(P))` as `eventually(not(P))`: from every start state, every run that is fair as the property says reaches a state where `P` is false.

A property that is an `and` of properties, written `and { … }` or with `and` between them and nested, is checked as each part on its own, in the order written: `P`, `P#2`, `P#3`. Each part has the fairness of its own `implies`, which may be a named `temporal` used by several parts, so `and { always(Q), fair.implies(eventually(R)), fair.implies(leadsTo(S, T)) }` is three rules, and `--rule P` checks all of them. A part with no temporal operator, such as `x == 0`, holds when it holds in every start state, as both of Quint's backends judge it.

`S.forall(x => body)`, where `S` has a value without the state (a written set, a `pure val`, a constant of the setup), is read as the `and` of `body` for each item of `S`: at the top of a property, of a part of its `and`, or inside its fairness, as in `buyers.forall(b => weakFair(A, vars)).implies(…)`. A set of more than 1,000 items is refused, and so is `S.exists(…)` over fairness, since a run is then fair to an item it does not name. Over an empty set the `and` has no parts: a property that is a `forall` over `Set()` is one rule that holds, under its own name, so `--rule` and `/// @check broken` find it, and fairness that is such a `forall` asks for no fairness.

A condition before `implies`, as in `(x == 0).implies(eventually(x == 3))`, is judged in the start states, as TLC and Apalache judge it: where it holds in every start state the property is what follows `implies`, and where it holds in none the property holds. Where it holds in some start states and not in others the property is not read, so the check is `unreadable` with its other pieces judged, and the problem says to write `always((x == 0) implies eventually(…))` to judge it in every state, or to give `init` the start states the property is about.

An action may be given its arguments, as `weakFair(reachDeadline(buyer), (controls, lastBuyer, previousPeer))` inside `buyers.forall(buyer => …)`, where the step reaches it as `nondet buyer = buyers.oneOf()` and then `reachDeadline(buyer)`, or calls it with a value such as `reachDeadline("ann")`. Fairness of an action is about the action's own definition, as TLC reads `WF_vars(reachDeadline(buyer))`: the action is possible in a state where `reachDeadline` alone, given that buyer, has a way through its own conditions and `nondet`s that changes the tuple, whether or not the step around it lets it happen there, and a step of a run counts for the fairness when `reachDeadline` alone, given that buyer, gives that step and it changes the tuple, whichever part of the step took it. A condition the step puts around the call, as in `any { all { open, pay }, toggle }` or `if (open) pay else toggle`, is not part of `pay`: where `pay` alone could happen and the step never lets it, no run is fair to `weakFair(pay, vars)`, and what the fairness implies holds there. Variables `A` does not assign may take any value. `A` may be reached through another action of the step, as in `payG = all { open, nondet b = buyers.oneOf() pay(b) }`, and is read the same way; an action the step never reaches is refused. Each argument must have a value without the state, and the step must pick it from a set that does not change, pass a part of such a pick, or pass it as written, so that its steps can be told apart. A part of a pick is any expression over one `nondet` alone: `nondet p = tuples(BUYERS, ITEMS).oneOf()` then `buy(p._1)`, a record field `buy(r.who)`, or `act(b + 1)`. The TLA+ export writes each such fairness as `WF_<<vars>>(Fair_buy_1)`, where `Fair_buy_1` is `buy` alone given its arguments, with each way through it written out and the variables it does not assign left free. An argument the step never gives the action is refused: TLC holds such a step possible where the step never takes it, which makes the property hold for no reason. `A` may leave variables outside `vars` without their next value, which the rest of the step gives.

A `nondet x = S.oneOf()` may pick from a set that does not change, from a state variable (`pending.oneOf()`), from an expression over the state (`balances.keys().filter(k => balances.get(k) < 3)`, `1.to(left)`), or from a set that reads an earlier `nondet` of the same action or of `init` (`Set("a", "b", "c").exclude(Set(giver))`). In each state the search works the set out and tries every value, with no bound, however large the set grows: a path step prints the value picked, such as `serve  who = "ann"`. Where the set is empty, the action can't happen. Runs and temporal properties try every value in the same way.

The reader also takes:

- `Bool`, the set of both booleans, wherever a set is read: `nondet b = Bool.oneOf()` in a step, in `init` and in a run, `b.in(Bool)`, `Bool.size()`, `Bool.map(...)`, `Bool.powerset()` and `tuples(Bool, S)`.
- `x.in(Nat)` as `x >= 0`, `x.in(Int)` as true, the same through `Nat.contains(x)`, and `S.subseteq(Nat)` as `S.forall(x => x >= 0)`.
- `S.getOnlyElement()`, the item of a set of one. On any other set it is a fault with a path, as Quint's TypeScript evaluator stops with `QNT505`. The fault says the step or rule reads something that is not there; it does not name `getOnlyElement` yet.
- `r.fieldNames()`, the field names of a record as texts, worked out when the file is read from the record's type.
- `l.foldr(z, (item, total) => ...)`, which folds from the last item, with the item first, as Quint's `builtin.qnt` writes it.
- A definition that takes an operator, such as `pure def app(f: int => int, v: int): int = f(v)`, called with a lambda (`app(v => v + 1, x)`), with a named operator (`app(inc, x)`), with a lambda of two parameters, or passing the operator on to another definition. The reader puts the operator in at the call, as it does for a value.
- An action given as an argument, such as `action between(changes: bool): bool = all { b' = b + 1, changes }` called as `between(all { a' = true })`. The argument (an `all { … }`, an assignment, a named action, an action call, a `nondet` block) is put in wherever the parameter stands as an action, also when it is passed on to another action, in a run step, or as a lambda `f: int => bool` called with `v => all { flag' = v > 2 }`.
- `q::debug(message, value)`, read as `value`.

An `assume Positive = N > 0` is read as Quint's TLC run (`quint verify --backend tlc`) reads it. In a module checked directly it is worked out from the constants when the file is read: a true one changes nothing, and a false one makes the check `unreadable`, at the assumption, as Quint's TLC run stops there:

```text
unreadable  specs/lock.qnt  Direct
  specs/lock.qnt:14:3  `assume Positive`  the assumption `Positive` is false, so no state is checked. ...
```

The assumptions of the spec of a setup are left out, as `quint compile` leaves them out: `quint verify --main Bad`, where `Bad` is `import Lock(N = 0).*` and `Lock` assumes `N > 0`, checks every state and says nothing of the assumption, and so does earnest. `quint test` and `quint run` never check an assumption.

The searched state holds only the variables that `init`, `step`, the listed invariants and the listed temporal properties reach. A variable that only a run reaches is no field of the search: `init` need not give it a value, the TLA+ export leaves it out, and the run plays it (see [Runs](#runs)). A variable that `step` or a listed property reads and `init` does not give a value makes the check `unreadable`, as Quint's TLC run stops there.

Only the definitions that `init`, `step`, a listed invariant, a listed temporal property or a played run reaches are read. A helper nothing reaches is never looked at, so a construct earnest refuses in it does not refuse the check. A refusal in a helper names the helper and the check that reaches it: `` `chooseSome` ... in the definition `deeper`, which `reached` reaches through `check` ``.

Still refused, each named in the problem with what to write instead:

- Not read: `Int.oneOf()` and `Nat.oneOf()`, which pick among numbers without end (pick from a range such as `0.to(9)`), `Nat` and `Int` anywhere but `in`, `contains` and `subseteq` (such as `Nat.map(...)`), `powerset`, `setOfMaps`, `allLists` and `allListsUpTo` of a set read from the state, and a `nondet` at the top of a run whose set reads the state.
- Not read: `chooseSome`, `allLists`, `allListsUpTo`, `setOfMaps`, `apalache::generate`, `q::debug` as a run operator, inductive invariants, and in a temporal property `strongFair`, `next`, `orKeep`, `mustChange`, `enabled`, `eventually(always(P))`, `weakFair` of an action inside another, of an action given an argument read from the state or picked from a set that changes, and fairness under `exists`, `not` over anything but `eventually(P)` or `always(P)` of a state condition, and the nestings the temporal report lists.
- An action where Quint wants a value, which Quint's own effect checker allows only in a temporal property: the problem names what was written, an `` `all { … }` `` or `` `any { … }` `` with an assignment in it, an assignment `` `x' = …` ``, or a named action, and says to write the condition without the assignment or to move the assignment into an action.
- Not read: `fieldNames` of a record whose type is left open where it is read, such as `def names(r) = r.fieldNames()` given `m.get(k)`: give the parameter a record type. Given a record written out or a state variable, it is read.
- Limits: a `nondet` over a range or a set of more than 1,000,000 values, and the powerset of a set of more than 19 items.

Quint's typechecker refuses an operator kept as a value (`pure val f = inc`, an `if` that gives an operator, a set of operators), so the reader meets operators only as arguments.

The full lists are in the reports of [the data types](https://github.com/cpeaustriajc/earnest/blob/main/tasks/quint/README.md#refused-by-name) and of [temporal properties](https://github.com/cpeaustriajc/earnest/blob/main/tasks/quint/README.md#slice-5-report).

### Where Quint's backends differ

Quint's TLC run and its TypeScript evaluator give different answers to a few expressions. Earnest gives the answer of the TLC run, or names the expression:

- `range(s, e)` is every number from `s` up to, not including, `e`, so `range(3, 1)` is `[]`, as Quint's TLC run gives. Quint leaves `range` undefined when `s` is greater than `e`, and the TypeScript evaluator gives `[3, 2]`.
- `S.fold(v, f)` takes the items of `S` in the order TLC takes them. A set, a list, a map, a tuple or a record with fewer items comes first, and two of one size are compared item by item: a set's items in this same order, a map's keys and then their values, a tuple's items by position, a record's fields by name. Numbers and booleans go from low to high. Texts and record field names go alphabetically, where TLC takes them in the order it first met them, so a fold over texts whose answer depends on the order can differ from TLC's. A `nondet` that picks from a set that does not change tries its values in the same order.
- `S.setToMap()` where two pairs of `S` have the same key is a fault, because TLC keeps the first pair in its order and the evaluator the last one written: ``the rule `firstKept` gives `setToMap` two pairs with one key, which Quint's backends keep differently (TLC the first in its order, the evaluator the last written) in this state``. With each key once, it is the map of the pairs.
- `weakFair(A, vars)`, where `A` on its own does not give every variable of `vars` its next value, is refused with the first variable it leaves open. TLC stops on such a formula. Fairness of the whole step, and of an action that assigns every variable of `vars`, is read.

`x.in(a.to(b))`, `a.to(b).contains(x)` and `S.subseteq(a.to(b))` compare with the ends of the range and never build it, so `n.in(0.to(1000000000))` costs as much as `0 <= n and n <= 1000000000`. Any other range of more than 1,000,000 numbers is a fault, ``the rule `wide` builds a range (`a.to(b)` or `range(a, b)`) of more than the 1000000 numbers a range may hold in this state``, where it would take the machine's memory.

## Runs

A check plays the `run` definitions it sees whose name ends in `Test`, as `quint test` picks them, and every run marked `/// @check` or `/// @check broken` or named in the check's doc comment, in the order of the file. A compiled `.json` named on the command line plays the runs whose name ends in `Test`.

Each run is listed after the invariants and temporal properties, with `"kind": "witness"`, the run's name as its id, and the `says` text ``Quint run `name` ``, which states no verdict. A run, an invariant or a temporal property with no sentence of its own prints no quoted sentence after `broken`. A broken run shows the path it broke on and a `why` line:

```text
fail        runs  12 states  0 ms
  broken  pickSomeTest
    start  y = 0, picked = 0
    1. pick  v = 1  picked: 0 -> 1
    end    y = 0, picked = 1
    why    what the run expects after step 1 is false here
```

A run starts with its first action, which `quint test` plays from no state. It may be `init`, a helper with arguments (`initWith(2)`, `Fixed::InitOn("up")`), an action through a module name (`Before::init`), an `all { ... }` written in place, or any of them with a `nondet` inside or before it. The states it gives are the run's start states, one for each value of each `nondet`. A run that starts with the check's `init` starts from the search's start states.

Each run is played over its own variables: the ones it reaches through its actions and `expect`s. A variable the run never reaches does not exist for it, so `Before::init.then(Before::step)` is played over `Before::n` alone in a module whose `init` sets only `Fixed::n`. Its path prints only its own variables, from the state its first action gave:

```text
  broken  pickOverTest
    start  Other::n = 3
    1. Other::step  Other::n: 3 -> 4
    end    Other::n = 4
    why    what the run expects after step 1 is false here
```

A first action that can't happen breaks the run with ``the run's first action can't happen: it gives no state to start from``, unless the run is that action alone under `fail()`, or is that action alone after a `nondet` at its top, where the value is skipped (see [below](#a-nondet-at-the-top-of-a-run)). The check's own `init` is such an action when it gives no state, as `all { 1 > 2, x' = 0 }` does. A run that is one condition reads no state, so it is judged the same whatever `init` gives.

Earnest reads these run operators as `quint test` judges them:

| Operator | What earnest does |
|---|---|
| `A.then(B)` | `B` is the next step. A step that can't happen breaks the run, but for the last step after a `nondet` at the top of the run, where the value is skipped |
| `A.expect(P)` | `P` must be true after the step it follows, or on the start state right after the first action |
| `n.reps(i => A(i))` | `n` steps, each with its index. `n` must be a number up to 1000 when the file is read. A count of 0 or less makes no step and changes nothing, as in Quint, and Quint then leaves every variable unset: what comes next must read none (`init`), or the run is broken where it reads one, as `quint test` stops it (QNT502) |
| `A.fail()` | The run's last step must not be able to happen. Around a chain that ends in `reps` or `expect`, the run always breaks, as in Quint. A false `assert` in the run's first action is an error that `fail()` does not turn into a pass |
| `assert(P)` | At the start of a step's `all { ... }`: `P` must be true before the step. In the run's first action, or as the whole run (`run t = assert(f(1) == 2)`), a false `P` breaks the run, as `quint test` fails it |
| a condition with no step, such as `run t = f(1) == 1` | The run holds when the condition is true and is broken when it is false |
| `nondet` and `val` at the top of the run | Each value of the `nondet` is played, and a value the run is false for is skipped, as below; a `val` is a constant |
| a run's name | That run, played in place. A run with a `nondet` of its own is retried inside the call, as [below](#a-run-that-calls-a-run-with-its-own-nondet) |
| a definition that chains steps | Played in place, with its arguments put in, such as `action TwoSteps = init.then(step).then(step)` in `TwoSteps.expect(n == 2)` or `init.then(SeeMoney("money"))` |
| `(nondet n = S.oneOf() A)` written in a chain | Played as a called run with that `nondet`: `n` is tried again while `A` is false, and not for what comes after it |
| `if (c) A else B` between chains | The branch `c` picks. `c` must be known before the run starts: a constant, or the `nondet`s written above it |
| `and { A, B }`, `or { A, B }`, `any { A, B }` of chains | As [below](#runs-joined-by-and-or-and-any) |
| `S.forall(x => A)` as the whole run | `A` is played for each member of `S`, as [below](#a-run-over-each-member-of-a-set) |

A step plays every way its action can happen: each branch of an `any` or a `match` and each value of each `nondet` in it. Where `quint test` samples up to 10,000 random choices, earnest tries every choice, depth first, so it finds every failure sampling finds and those it misses. Whether the step can happen at all is judged as `quint test` judges it, below.

### A run that calls a run with its own `nondet`

A run may call a run whose body starts with a `nondet`, such as `run anyStart = nondet n = 0.to(4).oneOf() init.then(x' = n)`, first in a chain, in the middle, last, inside `reps`, before `expect` or under `fail()`; a `nondet` written in parentheses in a chain, `(nondet n = S.oneOf() A).then(B)`, is played the same way. Quint tries the next value of the called run's `nondet` while the called run is false, and not for what comes after the call, so earnest plays each value and judges them as in a step:

- **Fewer than 100 values:** the called run is false only where it is false for every value. `threeStart.then(all { x == 3, x' = x })` holds where `threeStart` needs `n == 3` in its last step; `anyStart.then(all { x == 3, x' = x })` is broken, since `anyStart` is true for `n` = 0, and the step after it is the run's last.
- **100 values or more:** the called run is false where it is false for one value, since Quint keeps its first pick.
- **What a false called run does:** with something after it (a `then`, a round of `reps`, an `expect`) it is an error that breaks the run, ``…; the run `threeStart` is false for every value its `nondet`s pick, or can be, and something comes after it, so `quint test` stops the run there with an error``. As the run's last part it makes the run false, and a `nondet` at the top of the run tries its next value. Under `fail()` the run is broken where one value gets the called run through.

Earnest takes the strict side for what comes after a call: a run false after the call counts for any value the called run gets through with, since Quint never goes back into the call, so `anyStart.then(all { x == 3, x' = x })` is broken, as `quint test` fails it, though `n` = 3 gets it through. A called run nested in another follows the same rule, level by level. Quint plays the next try from the state the false one left, after that try's steps, so earnest plays a called run of two steps or more over fewer than 100 values only where its first step reads no variable, as `init`; one that reads the state is refused (see below). A called run of one action is that action, with its `nondet`, as a step.

### Runs joined by `and`, `or` and `any`

`and`, `or` and `any` of chains are played as Quint plays them, under the `nondet`s and `if`s at the top of a run:

- **`any { A, B }`:** Quint tries its branches in a random order until one is true, so it is played as a `nondet` over the branches: false only where every branch can be, and broken by an error in any branch. A broken run names the branch from 1, ``with `any` = 2: …``. An `any` of chains may also be a step in the middle of a chain, where it is a called run.
- **`or { A, B }`:** Quint plays `A`, and `B` only where `A` is false, so `B` counts only where `A` can be false: `or { init.then(step), init.then(high).then(step) }` holds though its second part ends in an error. A broken run names the part, ``with `or` = 2: …``.
- **`and { A, B }`:** where `A` is false the run is false; where it is true `B` is played. Quint gives `B`'s first action the state `A` started its last step from, so that action must read no variable, as `init`.

Quint refuses an `and` or an `or` of chains followed by `then` (`QNT000`, its effect checker), so they are the run's last part.

### A run over each member of a set

A run that plays the same chain from several starts is written as a `forall` over a set, with the chain as the body:

```quint
run heatedTest = Set(0, 1).forall(n => initAt(n).then(heat).expect(level == n + 1))
```

Earnest plays the chain once for each member, with the member in its arguments and its `expect` conditions. The run holds when the chain holds for every member, and over an empty set. A member whose chain breaks breaks the run, as `quint test` fails it (QNT508, QNT511 or QNT513), and the run names the member, ``with `n` = 2: what the run expects after step 1 is false here``. Members are played in the order of their values, so when several members break, the one named is the first in that order. `quint test` reports no member, and its order differs for some sets, such as strings.

The set may be written out, a `pure val`, a constant of the setup, or any value built from them, such as `0.to(2).map(n => n + 1)`. A `forall` may sit directly inside another, as `Set(0, 1).forall(n => Set(false, true).forall(twice => ...))`, and each pair of members is played. The body may be any chain that earnest plays as a run, a definition that chains steps, a run's name, or one action. A `fail()` at the end of the body applies to each member's chain.

Quint plays each member after the first from the state the member before left, and refuses a `forall` of chains inside `then` (`QNT000`). Earnest plays each member from its own start, so the body must start with an action that gives every variable a value without reading one, as `init` or `initAt(n)` do. These shapes are refused, each with a problem that names it:

- **A body that starts with an action that reads a variable**, or that leaves one without a value.
- **A set that reads the state.** Quint reads the set before the run's first step, where no variable has a value yet (QNT502).
- **`S.exists(x => A)`.** Quint plays the members one after another, and a member whose `expect` is false stops the run as an error, so it does not mean that some member passes.
- **A body that picks with a `nondet` before its steps,** joins chains with `and`, `or` or `any`, calls a run with a `nondet` of its own, or makes a `reps` of 0 rounds. A `nondet` inside a step is played as in any run.
- **A `forall` under a `nondet` or an `or` at the top of the run,** and a `forall` of chains inside a chain.

### A `nondet` inside a step

`quint test` plays a step's `nondet` as it plays one at the top of a run: it picks a value, and where the action is false for it, it tries the next value of a set of fewer than 100 values and keeps the first one of a set of 100 values or more. An `any` tries its branches in a random order until one can happen. Earnest judges each step the same way, from every state the run reaches, and takes the strict side where Quint samples:

- **Fewer than 100 values:** the `nondet` is false only where the action is false for every value, as before.
- **100 values or more:** the `nondet` is false where the action is false for one value, since Quint can pick that one first. The step is still played for every value it can happen with.
- **Nested `nondet`s** follow the rule level by level: `nondet a = 0.to(9).oneOf() nondet b = 0.to(199).oneOf() all { a == 3 or b == 7, x' = a }` can always happen, since Quint tries `a` = 3 in the end; with `b == 7` alone it can be false for every `a`. An `any` or an `if` is false only where each branch can be.
- **A set read from the state** (`s.oneOf()`) is counted in each state the step is played from, so the same step can be retried in one state and not in another.

A step that can be false so is then what a false step is in a run: an error that breaks it in the middle of a chain (the first part of a `then`, a round of `reps`, the action of an `expect`), and false where it is the run's last step or its only action, where a `nondet` at the top of the run tries its next value as above. A broken run names the value:

```text
  broken  midPickTest
    start  x = 0
    why    with `n` = 0, step 1, `midPickTest`, can't happen here, and `quint test` tries no other value of a `nondet` over 100 values or more
```

The run's first action is judged the same way, with ``with `n` = 0, the run's first action can't happen, …``, the check's `init` too. Under `A.fail()` only the values the step can happen with count: the run is broken where one exists, whatever Quint picks first. The search is not changed: `init`, `step`, invariants and temporal properties take every value of a `nondet`, as `quint verify` does.

As at the top of a run, earnest counts the values of the whole set, where Quint counts each part of a set of tuples, maps or records apiece: `tuples(0.to(9), 0.to(19))`, of 200 values, is not retried, and a step false for one pair can break a run that `quint test` passes.

### A `nondet` at the top of a run

Quint plays a `nondet` at the top of a run as it plays one in a step: where the run is false for the value it picked, it tries the next value, and where the run ends in an error, it stops and fails the run. Earnest plays every combination of the values and judges them the same way. For each combination, the run is:

- **false**, and skipped, where its last step can't happen (the last part of a `then` chain, or its only action), where it ends in `A.fail()` and `A` gets through, or where it is a condition that is false, such as `nondet n = S.oneOf() n > 2` for `n` = 1, or picks from an empty set.
- **an error**, which breaks the run with the values and the path, where a step in the middle of a chain can't happen (the first part of a `then`, Quint's QNT513), where a round of `reps` can't happen (the last one too), where the action of an `expect` can't happen or its condition is false (QNT508), and on a false `assert`.

The run holds when no combination ends in an error and at least one gets it through. It is broken when one ends in an error, or when every one is false, with ``the run is false for every value its `nondet`s pick, or can be, so `quint test` fails it`` after the first false one:

```text
  broken  allFalseTest
    start  no state: the first action gives none
    why    with `n` = 1: the run's first action can't happen: it gives no state to start from; the run is false for every value its `nondet`s pick, or can be, so `quint test` fails it
```

So `nondet n = Set(1, 2, 3).oneOf() init.then(all { n < 3, x' = n })` holds, as `quint test` passes it: `n` = 3 is skipped. With the same guard on the first action and a `then(step)` after it, the run is broken with `n` = 3, as `quint test` fails it with QNT513. A `nondet` inside another tries its values for each value of the outer one.

Where a step picks a value of its own, as in `init.then(pick).then(last)`, Quint samples that value, so for one combination some samples can get the run through and others leave it false. Earnest takes the strict side, so that it never says `holds` where a sample of `quint test` can fail: the run holds only when no choice anywhere ends in an error and some combination gets the run through whatever the steps pick. A combination that gets through only for some picks is skipped, as a false one is.

Quint tries the other values only of a set of fewer than 100 values (its `QUINT_RETRY_NONDET_SMALLER_THAN`). Over a larger set it keeps the first value it picked, so there a value the run is false for breaks it, with ``the run is false here, and `quint test` tries no other value of a `nondet` over 100 values or more``. Quint counts the values of each part of a set of tuples, maps or records apiece, so it retries `tuples(1.to(20), 1.to(20))`, of 400 values; earnest goes by the number of values in the whole set and so breaks such a run where one value is false, which is the strict side again.

A run with no `nondet` at its top is false where `quint test` fails it, so a false run and an error both break it, as before.

A run with more than 100,000 branches from one start state is `unknown`, and its model is `unfinished`, with the reason ``the run `name` has more than 100000 branches from one start state``.

The `nondet`s written at the top of a run, together with those of the runs it calls and the branches of its `any`s and `or`s of chains, may pick among at most 1,000 combinations, since each one is played as a run of its own. Past that the run is not read, so the check is `unreadable` with its other pieces judged, and the problem says to pick from smaller sets or to pick inside a step, where every value is tried too.

A run that reads a variable its first action gives no value is not read, with the run, the action and the variable named, where `quint test` stops with `Variable y not set`: a first action that reads a variable (`incX.then(...)`), and one that sets only some of the variables a later step or `expect` reads (`setX.then(xFromY)`). In [`tasks/quint/first/Unset.qnt`](https://github.com/cpeaustriajc/earnest/blob/main/tasks/quint/first/Unset.qnt) four runs do so and `partialTest` is played:

```text
unreadable  Unset  0 ms  0 rules, 1 run
  note  not judged: readFirstTest, partialReadTest, partialExpectTest, guardReadsTest (each reaches what the checker can't read, listed below, so the check does not pass)
  specs/Unset.qnt:12:23  `x`  the run starts with `incX`, which reads this variable before anything gives it a value, ..., in the run `readFirstTest`
  specs/Unset.qnt:14:25  `y`  the run reads this variable, and it starts with `setX`, which gives it no value, so Quint stops the run where it is read ("not set"): start the run with an action that assigns it too, in the run `partialReadTest`
  ...
```

A definition that chains steps may be called at the start of a run, in the middle, inside `reps`, from another such definition, and followed by `expect`, `fail` or `then`. Its arguments must be known before the run starts, such as a constant or the run's own `nondet`. Quint refuses a `def` that chains steps (`Use action instead`), so these are `action`s or `run`s. Used as `init`, `step` or in a property, a chain is refused: it is a run, not one step.

Also refused, each named in the problem and reported at its line in the `.qnt` file: a `reps` count that is not a number up to 1000 when the file is read, a `fail()` that is not the run's last operator (inside a part of an `and` too), an `assert` after another part of a step, `q::test`, `q::testOnce`, `q::debug`, and an operator defined inside a run.

These shapes of run are refused too, each with a problem that names it, because earnest can't yet mirror Quint's answer for them:

- **A chain that Quint tries again, whose first step reads the state:** a run called after a step with a `nondet` over fewer than 100 values, a branch of an `any` or a part of an `and` after the first, which starts with an action that reads a variable (`step.then(...)`). Quint plays the next try from the state the false one left, which earnest does not follow. Start it with an action that reads no variable, as `init`.
- **A called run's `nondet` over a set read from the state,** before a chain of steps. Pick inside the step that uses it.
- **An `if` between chains whose condition reads the state,** such as `init.then(if (x > 0) A else B)`. Quint reads it where the run gets to it; write the condition inside a step.
- **An `or` of chains after a step or inside a called run**, and an `and` of chains under `fail()` or as the last part of a called run with a `nondet`.
- **An `and` whose first part is one action, under a `nondet` at the top of the run:** where that action is false the run is false, which earnest does not tell apart from a first action that gives no state. Write it as the first step of a chain.
- **A `fail()` over a called run whose `nondet` picks from an empty set.**
- **A chain of steps inside one action**, such as `all { step.then(step) }`: the problem names what holds it, ``a chain of steps (`then`) inside an `all { ... }`, where Quint wants one action``.

The runs of the spec module are played in a setup that earnest builds from the file typechecked as Quint, as `quint test --main Small` plays them: the runs of `Clock` whose name ends in `Test` and those of `Small`, and the marked runs of either (`tickTwice`, or `C::tickTwice` under a name). They are named by their short names, `tickTwice` for `Small::Clock::tickTwice`.

With two instances of one spec, `import Base(K = 2) as P` and `import Base(K = 3) as R`, the run `P::upTest` starts with `P::init` and is played over `P::v` alone, as `quint test --main Pair` plays it.

A check that plays a run declared in a module it imports, one whose name ends in `Test` or one that is marked or named, is built from the file typechecked as Quint when its imports are of a shape earnest builds, `import Spec.*` among them, so the run is played as `quint test --main` plays it. A setup that is compiled holds only the runs written in the checked module itself, because `quint compile` drops the runs of the modules it imports. Those runs are not played there, so the check does not pass: a check that would pass is `unfinished`, with `(runs not played: specTest)` on its line, followed by the declaration that kept the checker from building it and its line when the checker knows it, and exits `1`; a broken rule still makes it `fail`. A marked or named run the compiled module does not hold is one of those runs, and the check's properties are still judged. The check plays the runs the compiled module holds that `quint test --main` plays (a module that writes `export Spec.specTest` holds `Spec`'s other runs too, and they are not played), and says which runs `quint test --main` would play that it did not, named as `quint test` names them: for `import Spec.specTest` only `specTest`, for `import Spec.*`, `import Spec as S` and an instance every run of `Spec` whose name ends in `Test`, and the runs a module reaches through `export`; a module reached only through another module's imports adds none: a `note` line under the result line, and the [`runsNotPlayed`](/reference/output/#json-output) key in JSON. A compiled `.json` named on the command line plays the runs it holds, with no note. A module that writes `import Spec as S` and `export S.*` holds each run of `Spec` once, and earnest plays it once, under its short name (`specTest`), where `quint test` plays it twice, as `S::specTest` and `specTest`: the two are one run, with one verdict.

A check that imports a module one name at a time, as `import Spec.specTest` with `import Spec.init`, `import Spec.step` and `import Spec.v`, is built, and plays `specTest` and its own runs, as `quint test --main` does, and not the runs of `Spec` it does not name.

## How values print

A Quint check prints its values as Quint's REPL writes them, in a path, a `why` line, the chart and `earnest report`:

| Quint value | Printed | In the JSON |
|---|---|---|
| tuple `(1, 5)`, unit `()` | `(1, 5)`, `()` | `{"#tup": [1, 5]}`, `{"#tup": []}` |
| variant `Some(3)`, `None` | `Some(3)`, `None` | `{"tag": "Some", "value": 3}`, `{"tag": "None", "value": {"#tup": []}}` |
| record | `{ a: 1, b: "x" }` | `{"a": 1, "b": "x"}` |
| set | `Set(1, 2)`, `Set()` | `[1, 2]` |
| map | `Map("a" -> 1)`, `Map()` | `[["a", 1]]` |
| list | `[1, 2]` | `[1, 2]` |
| text, integer, boolean | `"a"`, `-3`, `true` | `"a"`, `-3`, `true` |
| integer past 64 bits | `18446744073709551616` | `{"#bigint": "18446744073709551616"}` |

A step of a path prints each field it changes as `field: before -> after`. When a field is a map, a record, a set or a list and at most three of its parts changed, the step prints only those parts, in forms that read like Quint, when that is shorter:

| Changed | Printed |
|---|---|
| a key's value, a field of it | `balances.get("ann"): 3 -> 4`, `peers.get("a").status: "idle" -> "waiting"` |
| a key added, a key removed | `balances: + "cy" -> 0`, `balances: - "cy"` |
| a field of a record | `door.open: false -> true` |
| an item added to or removed from a set | `seen: + 4`, `seen: - 4` |
| a list appended to, a list's head taken off, an item replaced | `queue: + 3 at the end`, `net: - Request("a") at the head`, `queue[2]: 5 -> 6` |

The `start` and `end` lines keep every value whole, and so does the JSON. A step that changes more parts prints the whole values. A run whose first action can't happen prints `start  no state: the first action gives none`.

The JSON of a tuple, a variant and an integer past 64 bits is the one Quint's ITF traces use (`quint run --out-itf`), since a JSON number past 64 bits is not read back exactly; sets, maps and lists keep earnest's JSON. The items of a set and the keys of a map are in earnest's order: Quint's for numbers, texts, records and tuples, item by item for a set of sets.

A module that itself writes a record whose fields are exactly `tag` and `value`, or only `_1`, `_2`, ..., would print that record as a variant or a tuple. Earnest looks for such a record in the compiled module, and when it finds one, prints every value of that kind as a record instead, as `{ tag: "Plain", value: () }`.

## Names

Quint names what it flattens from an instance after the instance: `Small::Clock::time`. Earnest prints each field, action, rule, temporal property and run by its last segment, `time`, when no other name of its kind in the model ends the same way. When two do, each keeps the shortest end that tells them apart: a check of `module Large { import Clock(MaxTime = 8) as C  temporal allHeard = C::allHeard }` that lists both `allHeard` and `C::allHeard` prints them so, where Quint names the second `Large::C::allHeard`. Invariants, temporal properties and runs count as one kind, because `--rule` selects among all of them.

`--rule` takes the printed name. The TLA+ export uses the same names.

A setup's own definition and one of its spec's with the same name are told apart the same way: in `module named { import doors(...) as D  run pingTest = ... }`, the setup's run prints `pingTest` and the spec's `D::pingTest`, which `quint test` names `named::D::pingTest`. Two specs' runs of one name print `A::upTest` and `B::upTest`. A run the module has counts even when the check does not play it: with `"runs": ["M::aTest"]` in a module that has its own `aTest`, the played run prints `M::aTest`. A message that names a definition uses the same short name: ``in the definition `picked` ``, where Quint's name is `Few::C::picked`.

Each branch of a `match` in an action is an action named after the action and the branch's variant: `deliver Request`, `deliver Grant`, and `deliver _` for a `_` branch, in a path step and in the JSON's `action`; `weakFair(deliver, vars)` still covers every branch. Two paths of one branch, from an `if` or a `nondet` inside it, keep the number of the repeat: `deliver Request#2`. An action of two `match`es side by side is named after both branches: `both A C`. The TLA+ export writes `Action_deliver_Request`.

An action called with a value that does not change is named after the action and the value of each such parameter, in a path step and in the JSON's `action`: `buy(1)` and `buy(R.who)` with `R.who` equal to 2 in one `any` print `buy  buyer = 1` and `buy  buyer = 2`, as a `nondet` argument prints `buy  b = 1`. The written arguments come after the branch of a `match`, in a run as in a search path: `handle Req  w = 1`. Fairness still goes by the action's name.

## Confirming a check with Quint

`earnest confirm --quint` runs Quint's own `quint verify --backend tlc` and `quint test` on each check, and prints `same`, `differs` or `cannot` for it, as [`earnest confirm --tlc`](/reference/tla/#confirm-with-tlc-or-tla-rs) does. It exits `1` unless every line is `same`. `quint` is found as [`earnest verify` finds it](#how-quint-is-found), and `quint verify --backend tlc` needs Java on `PATH`.

```sh
earnest confirm --quint specs/
```

```text
same     Small  16 states  fail  (Quint)
cannot   As  16 states  fail  (Quint)
  states: the checker found 16, `quint verify` gave no count
    Quint can't confirm this: Quint stopped: Error: Internal error while flattening [QNT404] Name 'twice' not found,...
```

### What `--quint` and `--tlc` each confirm

| | `confirm --tlc` | `confirm --quint` |
|---|---|---|
| What the other program reads | the TLA+ module earnest writes from the model it read | the `.qnt` file, read by Quint itself |
| A fault in earnest's search | found | found |
| A fault in earnest's reading of the Quint file | not found: TLC checks the model as earnest misread it | found, when it changes a state count or a verdict |
| Runs | not compared | compared with `quint test` |

Neither is a proof. `same` says that two programs gave the same state count and the same verdicts on this model, with these constants. A fault that both programs share, or one that changes nothing on this model, is not found.

### How `quint` is found

`earnest confirm --quint` is the one command that starts Quint. Earnest never installs or downloads anything. It takes the first of:

1. The program named by the environment variable `EARNEST_QUINT`.
2. `node_modules/.bin/quint` in the folder of the `.qnt` file or the nearest folder above it.
3. `quint` on `PATH`.

When none is found, the check prints `not compared`, with ``` `quint` was not found: install it with `npm install --save-dev @informalsystems/quint`, or set `EARNEST_QUINT` ``` under it. Quint 0.33.1 is the version earnest is tested with.

### The jobs it starts

For each check that searches, earnest starts one `quint verify --backend tlc` with every invariant and temporal property of the check, in `.earnest/confirm/quint/`:

```sh
quint verify /work/specs/clock.qnt --main Small --backend tlc --init init --step step --temporal timeAdvances --invariants timeBounded skewOk
```

That job gives TLC's state count and, when it finds no violation, the verdict of every property. TLC stops at the first violation and does not say which property broke, so when the job finds one, or stops with an error, each property gets a job of its own, and the line names the property Quint refused. A property marked `broken` gets its own job from the start. When no job finishes without a violation, one more job with no property gives the count. A check whose properties all hold costs one job, and each job starts Java, about 7 seconds.

For each check that plays runs, earnest starts one `quint test --backend typescript --main Small`, with `--match 'Test$'` when the check plays only the runs whose name ends in `Test`, or a `--match` of the runs it plays when one of them is marked or named. Each run's verdict is compared: `ok` is `holds`, `failed` is `broken`. A run that `quint test` plays and the checker does not differs. A run the checker lists as [not played](#runs) is never `same`: it differs when `quint test` breaks it, since the check then passes a run Quint breaks, and is `cannot` when `quint test` passes it. The names are compared whole, `setup::spec::upTest` against `setup::spec::upTest`.

### When it prints `cannot`

A difference prints `cannot`, with `Quint can't confirm this:` and the reason under it, when one of Quint's backends is known to answer otherwise, or when there is no answer to compare:

| Case | Reason printed |
|---|---|
| No `quint` is found, [as above](#how-quint-is-found) | ``` `quint` was not found: install it with ... ``` |
| Java is not on `PATH` | `Java was not found on PATH, and quint verify --backend tlc needs it ...` |
| `quint` stops with an error, such as Quint 0.33.1 on `import X as A` inside an instantiated spec | `Quint stopped:` and Quint's error |
| The model declares, or the search computes, a number outside 32 bits, such as `2^64` | TLC's integers hold 32 bits; when Quint's TLC run stops on the number, `Quint stopped: TLC can't handle a number this big.` |
| The checker could not judge a property or a run, such as `/` or `%` by zero, which is a fault | `the checker could not judge it` |
| Quint's TLC run meets `%` by a negative number or zero, which TLC refuses | `Quint stopped: TLC refuses % by a divisor below 1 ...`, where the checker takes `a % b` as `a - b * (a / b)` |
| A run the check plays reaches `/` or `%`; only the comparison with `quint test` | `quint test` truncates toward zero, where the checker takes the floor ([Division and remainder](#division-and-remainder)) |
| A run `quint test` passed after more than one sample, which the checker breaks | `quint test` tries random choices of a run, and the checker tries every choice |
| A run the check plays reaches `range`; only the comparison with `quint test` | `quint test` answers otherwise when `range` starts above its end ([listed above](#where-quints-backends-differ)) |
| `init`, `step`, a property or a run reaches a `fold` over a set of anything but numbers or booleans, or over a set whose kind of items is not in Quint's types | TLC may take the set in another order than the checker |
| `quint test` plays a run under a second name, `M::B::upTest`, that ends like a run the checker played, as `export B.*` gives | the checker can't tell whether it is that run |
| The search stopped at `--max-states` or `--time-limit` | there is no full result to compare |
| A model that is not a Quint check | Quint has nothing to run |

Only what the check reaches counts: a `range`, a `/`, a `%` or a `fold` in another module of the file, or in a definition nothing calls, changes nothing. Any other difference prints `differs`. A run with no choice is played once by `quint test` (`passed 1 test(s)`), so a run the checker breaks and Quint passes once differs.

## The cache

Earnest keeps nothing of Quint's: each run reads the `.qnt` files again, in memory, which takes milliseconds. A `.earnest/quint/` folder left by an older build, which kept what `quint` wrote, is no longer read and can be deleted; earnest leaves it alone, except the `base-<hash>/` copies below.

- With `--base <git ref>`, nothing is kept. A `.qnt` file that differs from the base, or whose imported files do, is read at the base from a copy of the base's `.qnt` files, written under `.earnest/quint/` for the run and removed when it ends. A file that is the same at the base and now, imports included, is not read at the base at all. See [Rule changes](/reference/output/#quint-checks) for what is listed.

The [result cache](/reference/cli/#caching) works on top: a check whose compiled JSON and whose marks, sentences and chart labels among them, are unchanged is served from it and its line ends with `(cached)`. `--no-cache` checks every model again.

## Compiled JSON

`earnest verify` also reads a module compiled beforehand with Quint:

```sh
quint compile --target json --main counter --invariant inRange,tooBig counter.qnt > counter.json
earnest verify counter.json
```

A `.json` file is read only when it is named on the command line and is what `quint compile --target json` writes. A folder search does not pick up `.json` files. The compiled JSON has no line numbers, so each problem of such a file is at line 1, column 1. The one exception is a file whose `{` and `[` nest more than 8,008 deep, twice the 4,000 levels of an expression and room for the module around them: it is refused before it is read, at the place of the first bracket past the bound, with `the JSON is nested more than 8008 deep here, deeper than earnest reads: a compiled module's expressions may nest up to 4000 deep`.
