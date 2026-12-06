---
title: Earnest, TLA+ and Quint on real apps
description: Compare earnest with TLC, Quint and everystate on five open-source apps, scaling models and everystate's own benchmark.
---

We gave an agent one sentence for each of four open-source apps: "find all implicit state machines to the <app> using `earnest`". Nothing else: no models to start from, no hints about where to look. Each agent cloned the app, read its code, wrote the machines it found as earnest models in the app's own language, and ran `earnest verify`. We then ran TLC on earnest's TLA+ export of every model.

An implicit state machine is a status that many parts of the code change directly, with no one place that says which changes are allowed. For example, zellij stores a tab switch that you press while a new tab loads, and a different function applies it later.

## What the agents found

The models are not in this repository. The table gives the results at each app's named commit.

| App | Language | Commit | Models | Models with a broken rule | Time for the agent |
|---|---|---|---|---|---|
| [zellij](https://github.com/zellij-org/zellij) | Rust | `62cfa6c` | 4 | 4 | 11 min |
| [helix](https://github.com/helix-editor/helix) | Rust | `1a3fdfd` | 5 | 4 | 12 min |
| [excalidraw](https://github.com/excalidraw/excalidraw) | TypeScript | `9c2e462` | 7 | 6 | 15 min |
| [t3code](https://github.com/pingdotgg/t3code) | TypeScript | `9de4ec1` | 2 | 2 | 17 min |

The agents also listed 66 more machines that they didn't model.

Each broken rule comes with the shortest path to it, step by step. We checked these four in the code:

- **zellij, a tab switch goes one tab too far.** While a tab loads, `GoToTab` stores a 1-based index (`screen.rs:13032`). The code that applies it later adds 1 again (`screen.rs:12962`). Path: a new tab starts loading, you press `GoToTab 1`, the tab finishes, and the second tab is active.
- **helix, the register stays in the macro.** Typing `"a` and then `Q` to stop a recording leaves `"a` at the end of the macro, because `record_macro` drops only the last key (`commands.rs:6970`).
- **excalidraw, the crop editor stays open on a deleted image.** Delete never clears `croppingElementId` (`actionDeleteSelected.tsx:300`).
- **t3code, a run that ended starts again.** A `failed` run can go back to `preparing` (`Orchestrator.ts:12762`), while `isTerminalRunStatus` treats `failed` as final (`ThreadManagementService.ts:585`). A failing test in t3code's own test harness shows one effect. A scheduled task fails its worktree setup, the user presses Retry, and the agent starts. The Schedules page still shows the run as Failed, because `ScheduledTaskService.ts:962` writes `failed` once and never looks again.

## Zed: the Git panel can run two commits at once

A fifth agent modelled the Git panel of [Zed](https://github.com/zed-industries/zed) at commit `d31d107`. The model `GitPanelCommit` has 39 states, and `earnest verify` breaks its rule "At most one commit or uncommit runs at a time" in two steps: click **Commit**, then press the Commit key.

![earnest's output for GitPanelCommit next to the three lines of crates/git_ui/src/git_panel.rs that cause it: the button refuses a second commit at line 7102, the Commit key checks only focus at line 4205, and commit_changes replaces the pending commit at line 4429.](../../../assets/compare/zed-git-panel.png)

The button checks `pending_commit` (`git_panel.rs:7102`), but the Commit key checks only focus (`git_panel.rs:4205`). Then `commit_changes` replaces the pending commit (`git_panel.rs:4429`), so the first task is dropped while its git job still runs. We confirmed this by reading the source. We have not run it in Zed. The Zed model is not one of the 18 in the charts below.

## TLC agrees on every model

TLC 1.8.0 found the same states and the same verdict as earnest on all 18 models.

![Verdicts that TLC confirms: 18 of 18. Higher is better.](../../../assets/compare/tlc-agreement.png)

## Speed, memory and install size

Real app machines are small. The largest of the 18 has 148 states. At that size, most of TLC's time is Java starting up.

![Time to check every model of each app. Lower is better. earnest 0.1.0: 11 ms for zellij, 8.2 ms for helix, 5.9 ms for excalidraw and 7.5 ms for t3code. TLC 1.8.0: 1,392 ms, 1,606 ms, 2,698 ms and 778 ms.](../../../assets/compare/time-per-app.png)

![Peak memory for each app. Lower is better. earnest 0.1.0: 5.2 to 7.1 MB. TLC 1.8.0: 137 to 162 MB.](../../../assets/compare/memory-per-app.png)

We ported the two zellij models to Quint by hand and timed all three tools on them.

![Time to find both zellij bugs with the same two models in each tool. Lower is better. earnest 0.1.0: 4.2 ms. TLC 1.8.0: 696 ms. Quint 0.33.1 run: 878 ms. Quint 0.33.1 verify: 5,865 ms.](../../../assets/compare/time-three-tools.png)

![Download size on macOS of what you install to check every state. Lower is better. earnest 0.1.0: 5 MB. TLC 1.8.0 with JDK 27: about 300 MB. Quint 0.33.1 with Apalache and JDK 27: about 527 MB.](../../../assets/compare/install-size.png)

The Quint size leaves out Node. `quint verify` downloads Apalache on its first run, because it translates Quint to TLA+ through Apalache.

Method: hyperfine 2.0.0, with 2 warm-up runs and 10 measured runs. The three-tool chart used 1 warm-up run. Every run was on a 10-core Apple silicon Mac. TLC ran on one worker, on earnest's TLA+ export of each model, and its time includes Java starting up.

## Scaling from 1,000 to 10,000,000 states

The app models above are small, so Java's start dominates TLC's time. This section checks larger state spaces. All three tools check the same four benchmark models: `grid_1k`, `grid_100k`, `grid_1m` and `grid_10m` from `tasks/benchmark/models/`. Each model turns 3 to 7 wheels of 10 notches, so it has 10^3 to 10^7 states.

TLC checks earnest's TLA+ export of each model. Quint checks the same models written in Quint (`tasks/benchmark/models/quint/`). Earnest, TLC and Quint's TLC backend found the same number of distinct states in every run.

![Wall time and peak memory against the number of states, 4 workers each, for earnest 0.1.0, TLC 1.8.0 and Quint 0.33.1 with its TLC backend. Lower is better. Median wall time at 1,000, 100,000, 1,000,000 and 10,000,000 states: earnest 5 ms, 24 ms, 142 ms, 837 ms; TLC 795 ms, 1.92 s, 12.0 s, 124.4 s; Quint with TLC 5.60 s, 6.47 s, 13.0 s, 88.6 s. Peak memory: earnest 6 MiB, 9 MiB, 28 MiB, 194 MiB; TLC 118 MiB, 270 MiB, 731 MiB, 1.49 GiB; Quint with TLC 141 MiB, 462 MiB, 2.33 GiB, 3.22 GiB.](../../../assets/compare/scaling-trajectory.svg)

Median wall time with 4 workers:

| States | earnest | TLC | Quint with TLC |
|---:|---:|---:|---:|
| 1,000 | 5 ms | 795 ms | 5.60 s |
| 100,000 | 24 ms | 1.92 s | 6.47 s |
| 1,000,000 | 142 ms | 12.0 s | 13.0 s |
| 10,000,000 | 837 ms | 124.4 s | 88.6 s |

Median wall time with 1 worker:

| States | earnest | TLC | Quint with TLC | Quint with Apalache |
|---:|---:|---:|---:|---:|
| 1,000 | 6 ms | 766 ms | 5.58 s | stopped at 900 s |
| 100,000 | 18 ms | 1.46 s | 6.46 s | not run |
| 1,000,000 | 216 ms | 7.31 s | 14.8 s | not run |
| 10,000,000 | 3.11 s | 89.3 s | 114.8 s | not run |

Peak memory with 4 workers:

| States | earnest | TLC | Quint with TLC |
|---:|---:|---:|---:|
| 1,000 | 6 MiB | 118 MiB | 141 MiB |
| 100,000 | 9 MiB | 270 MiB | 462 MiB |
| 1,000,000 | 28 MiB | 731 MiB | 2.33 GiB |
| 10,000,000 | 194 MiB | 1.49 GiB | 3.22 GiB |

Peak memory with 1 worker:

| States | earnest | TLC | Quint with TLC | Quint with Apalache |
|---:|---:|---:|---:|---:|
| 1,000 | 6 MiB | 117 MiB | 137 MiB | stopped at 900 s |
| 100,000 | 7 MiB | 311 MiB | 493 MiB | not run |
| 1,000,000 | 27 MiB | 1,018 MiB | 2.12 GiB | not run |
| 10,000,000 | 188 MiB | 1.94 GiB | 2.77 GiB | not run |

At 10,000,000 states with 4 workers, earnest took 837 ms and 194 MiB. TLC took 124.4 s and 1.49 GiB, and Quint with TLC took 88.6 s and 3.22 GiB. The fastest run of either tool at that size, Quint with TLC and 4 workers, took 106 times as long as earnest.

Quint has two ways to check every state. `quint verify --backend=tlc` translates the model to TLA+ and runs the TLC that ships inside Apalache. Its own start (Node, the translation, Java) adds about 5 s, which dominates up to 100,000 states. It starts Java with an 8 GiB heap, and at 10,000,000 states with 4 workers it was faster than plain TLC with Java's default heap. `quint verify` with Apalache, its default, is a bounded symbolic check. It reaches every state only when `--max-steps` is at least the longest path, which is 27 steps in `grid_1k`. With 27 steps it ran past the 900 s limit on `grid_1k` and gave no answer, so the larger models were not run with Apalache. `quint run` samples random paths and doesn't check every state, so it isn't measured here.

TLC was faster with 1 worker than with 4 at every size. At 10,000,000 states it took 89.3 s with 1 worker.

Method:

- Machine: a cloud Linux VM with 4 vCPUs (Intel Xeon @ 2.10GHz), 15.7 GiB of memory, Ubuntu 24.04, Linux 6.18.
- Tools: earnest 0.1.0 built with `cargo build --release --locked -p earnest-cli`. TLC 1.8.0 (`tla2tools.jar` from the `v1.8.0` release, SHA-256 `fdffef24...353fa6713`) on OpenJDK 21.0.13 with the JVM's default heap. Quint 0.33.1 from npm on Node 22, with Apalache 0.62.4, which `quint verify` downloads on its first run.
- Runs: 1 unmeasured run, then 5 measured runs with 4 workers and 3 with 1 worker. The tables give the median wall time and the largest peak resident set of any measured run. For Quint that is the larger of the Node and Java processes, not their sum.
- Wall time runs from starting the process to its exit, so it includes starting Java and Node and reading the model file.
- earnest ran `earnest verify --no-cache --json --jobs <n> --max-states 20000000`. TLC ran `java -cp tla2tools.jar tlc2.TLC -workers <n>` on the exported module and its `.cfg`. Quint ran `quint verify --backend=tlc --tlc-config <file> --invariant inside`, with the file setting `workers` to `<n>`, and `quint verify --max-steps 27 --invariant inside` for Apalache.

Rerun the whole measurement and redraw the chart with these commands:

```sh
cargo build --release --locked -p earnest-cli
npm install --prefix target/tools @informalsystems/quint@0.33.1
python3 -I tasks/benchmark/scaling.py measure target/release/earnest target/tools/tla2tools.jar 5 4 tasks/benchmark/scaling.json target/tools/node_modules/.bin/quint
python3 -I tasks/benchmark/scaling.py measure target/release/earnest target/tools/tla2tools.jar 3 1 tasks/benchmark/scaling.json target/tools/node_modules/.bin/quint
python3 -I tasks/benchmark/scaling.py chart tasks/benchmark/scaling.json apps/docs/src/assets/compare/scaling-trajectory.svg
```

The script needs Linux, Java, Node and GNU time (`/usr/bin/time`). It fails if two tools count different states. The raw numbers of every run are in `tasks/benchmark/scaling.json`.

Limits:

- The grid models are simple on purpose: every action changes one number. A model with sets, maps or many inputs per action costs more per state in every tool.
- TLC and Quint ran with their own defaults. Their memory follows the JVM heap: a quarter of the machine's memory for plain TLC, 8 GiB under Quint. Another `-Xmx` changes their peak memory and can change their time.
- Apalache answers a different question well: it checks bounded paths symbolically and can handle values too large to list. A wide grid of small numbers is a poor fit for it.
- This is one machine on one day. A shared cloud VM adds noise, and the [benchmark notes](https://github.com/cpeaustriajc/earnest/blob/main/tasks/benchmark/README.md) show the same earnest build running up to 1.9 times slower on another machine of the same size.

## everystate on its own benchmark

[everystate](https://github.com/mattzcarey/everystate) is a TLA+ model checker written in Rust. It reads `.tla` and `.cfg` files and needs no Java. Its `BENCHMARK.md` times 15 TLA+ models against TLC. Agents ported 14 of them to earnest Rust models (`tasks/benchmark/models/everystate/`), so that each port finds the same number of distinct states as everystate.

Earnest was faster on all 14 models, with 1 worker and with 4, and used less memory on all 14.

| Model | Distinct states | everystate, 1 worker | earnest, 1 worker | everystate, 4 workers | earnest, 4 workers | everystate time / earnest time, 4 workers | Peak memory, 4 workers: everystate / earnest |
|---|---:|---:|---:|---:|---:|---:|---:|
| Commit | 282,251 | 3.95 s | 843 ms | 1.58 s | 234 ms | 6.8 | 108 / 19 MiB |
| Philosophers | 128,889 | 845 ms | 660 ms | 439 ms | 226 ms | 1.9 | 65 / 15 MiB |
| Queue | 44,044 | 93 ms | 19 ms | 98 ms | 16 ms | 6.1 | 40 / 15 MiB |
| TCommit | 34 | 33 ms | 7 ms | 34 ms | 6 ms | 5.2 | 40 / 15 MiB |
| ACP_SB_TLC | 54,944 | 340 ms | 142 ms | 204 ms | 58 ms | 3.5 | 57 / 15 MiB |
| StaleShrinkV6Wait2x | 43,348 | 335 ms | 262 ms | 190 ms | 109 ms | 1.7 | 55 / 15 MiB |
| Barriers, no `PROPERTY` | 29,279 | 901 ms | 430 ms | 521 ms | 153 ms | 3.4 | 47 / 15 MiB |
| SimpleRegular | 277,726 | 3.68 s | 2.01 s | 1.89 s | 568 ms | 3.3 | 137 / 18 MiB |
| Paxos, no `SYMMETRY` or `PROPERTY` | 48,514 | 5.28 s | 2.36 s | 1.60 s | 934 ms | 1.7 | 63 / 15 MiB |
| VoteProof, no `PROPERTIES` | 6,962 | 2.84 s | 1.56 s | 845 ms | 439 ms | 1.9 | 47 / 15 MiB |
| MCNanoMedium, no `VIEW` | 552,991 | 22.38 s | 17.23 s | 7.67 s | 4.81 s | 1.6 | 436 / 78 MiB |
| MCLamportMutex | 724,274 | 11.02 s | 5.92 s | 3.58 s | 1.60 s | 2.2 | 220 / 42 MiB |
| MCbtree | 374,727 | 13.42 s | 5.44 s | 5.07 s | 1.51 s | 3.4 | 384 / 54 MiB |
| GameOfLife | 65,536 | 10.48 s | 896 ms | 2.85 s | 271 ms | 10.5 | 65 / 18 MiB |

A ratio above 1 means earnest was faster. With 1 worker, the ratio runs from 1.3 (Philosophers, StaleShrinkV6Wait2x and MCNanoMedium) to 11.7 (GameOfLife).

Most of these states are maps, sets and sequences of records, such as `network: Map<Link, Sequence<Msg, 3>>` in MCLamportMutex. Earnest lays out such a field as bits of its packed row: a bit for each item a set may hold, a present bit and a value for each key a map may hold, and a length and room for a sequence. A set of more than 64 possible items, such as MCNanoMedium's `received`, is stored as the number of that set in a table of the sets met, so the row stays fixed in size. Rules, ends and actions over these fields run as steps over 64-bit registers, without building a value for each step. A step that could fault, leave 32 bits or give a value outside the field's domain hands the state back to the general evaluator, which gives the answer it gave before. Rust and TypeScript models declare each field's finite domain and get packed rows whenever the domain fits; Quint models get packed rows for variables whose finite domain the reader can prove from `init` and `step`, and store an integer with no proven bound in a guessed range of 65,536 values, keeping a state that holds a value outside it whole, on the general evaluator. Before this change, earnest was slower than everystate on Philosophers, MCNanoMedium, MCLamportMutex and MCbtree with 4 workers: MCNanoMedium took 23.67 s and MCLamportMutex 12.76 s.

What the ports leave out:

- **MCBakery** is not ported. Its `.cfg` uses `SPECIFICATION ISpec`, so every one of its 655,200 states that satisfies `Inv` is a start state. Earnest builds start states only from each field's `#[initial]` values.
- **Paxos** uses `SYMMETRY` and **MCNanoMedium** uses `VIEW`. Earnest has neither, so both tools ran a copy of the `.cfg` without that entry. With it, everystate finds 1,207 and 530,587 states.
- **Barriers**, **Paxos** and **VoteProof** each have a temporal property in the `.cfg` (`BSpec`, `PaxosConsistency`, `Refines`). Earnest can't state them, so both tools ran a copy of the `.cfg` without them and checked the invariants only.
- **`TypeOK`** is shorter in most ports. A Rust type already limits what a field can hold, so a port's `type_ok` rule checks only what the type doesn't, and in GameOfLife it is `true`. everystate evaluates the whole TLA+ `TypeOK` in every state, which is more work per state.
- **`CONSTRAINT`** has no earnest form. Queue and MCLamportMutex write it as a guard on the action. In MCLamportMutex that guard leaves some states with no action, which earnest reports as stuck, so the port marks those states as ends.

Method:

- Machine: the cloud Linux VM of the section above, with 4 vCPUs (Intel Xeon @ 2.10GHz) and 15.7 GiB of memory.
- Tools: earnest 0.2.1 (`0d5d9b1d`) built with `cargo build --release -p earnest-cli` and rustc 1.100.0, and everystate 0.4.2 from npm.
- Models: the TLA+ files are the commits that everystate's `scripts/fetch-refs.sh` pins: `aidenybai/tla-ts` at `779361f` for Commit, Philosophers and Queue, and `tlaplus/Examples` at `334c398` for the rest.
- Runs: each tool runs once unmeasured, then 3 times in turn. The table gives the median wall time and the largest peak resident set. Before timing, the script stops if the two tools find different numbers of distinct states.
- earnest ran `earnest verify --no-cache --json --jobs <n> --max-states 20000000`. everystate ran `everystate -json -workers <n> -config <cfg> <module>.tla` in the spec's folder.

Rerun it with these commands. Clone the two checkouts into `<refs>` as `tla-ts` and `Examples`, at the commits above:

```sh
cargo build --release -p earnest-cli
npm install --prefix target/tools everystate@0.4.2
python3 -I tasks/benchmark/everystate_suite.py measure target/release/earnest target/tools/node_modules/.bin/everystate <refs> 1,4 tasks/benchmark/everystate_suite.json
```

The raw times of every run are in `tasks/benchmark/everystate_suite.json`.

Limits:

- Agents wrote the ports from the TLA+ files, and nobody tuned them for speed. A port written another way can be faster or slower.
- This is one VM on one day, with 3 measured runs a row. Rows under 100 ms mostly measure process start.
- everystate's own tables were measured on another 4-core Linux VM, so its published times differ from the times here.

## Other checkers

- **TLA+ checkers in Rust or TypeScript.** [tlx](https://github.com/tlaplus-x/tlx), [TLA++](https://github.com/zoratu/tlaplusplus), [statehound](https://github.com/allthingssecurity/statehound), [tlc-rs](https://github.com/polvi/tlc-rs) and [tla-ts](https://github.com/aidenybai/tla-ts) also check `.tla` files without Java. Like everystate, they take a TLA+ spec, not a model in the app's language. We haven't measured them.
- **The Stately skill.** [Stately's skill for coding agents](https://stately.ai/blog/2026-11-23-stately-skill) finds state machines in code, reviews pull requests for state bugs and checks rules on a flow. Its default checker uses XState v6 semantics and "tries every sequence of events within its bounds". Earnest runs under XState's own tests through the [XState integration](/integrations/xstate/). We haven't measured the skill.

## The same machine in three tools

This is the zellij tab switch. The rule says that once no tab is loading, the active tab is the one you asked for. All three tools report the same four steps to the bug: a new tab starts, you press `GoToTab 1`, the tab is applied, and the active tab is 1, not 0.

Earnest, in Rust, the language of the app:

```rust
#[action("the user presses GoToTab with a 1-based index")]
fn go_to_tab(&self, #[one_of(1, 2)] index: u8) -> Option<Self> {
	if !self.tab_loading {
		return Some(Self { active_position: index - 1, wanted_position: Some(index - 1), ..self.clone() });
	}
	Some(Self { stored: Some(index), wanted_position: Some(index - 1), ..self.clone() })
}

#[rule("Once no tab is loading, the active tab is the one the user last asked for")]
fn lands_where_asked(&self) -> bool {
	self.tab_loading || self.wanted_position.map_or(true, |wanted| wanted == self.active_position)
}
```

Quint:

```
action go_to_tab(index: int): bool =
	if (not(tab_loading)) all {
		active_position' = index - 1, wanted' = index - 1,
		tab_loading' = tab_loading, loaded_once' = loaded_once, stored' = stored,
	} else all {
		stored' = index, wanted' = index - 1,
		active_position' = active_position, tab_loading' = tab_loading, loaded_once' = loaded_once,
	}

val lands_where_asked = tab_loading or wanted == -1 or wanted == active_position
```

TLA+, written by hand:

```text
GoToTab(index) ==
	/\ wanted' = index - 1
	/\ IF loading
		THEN stored' = index /\ UNCHANGED active
		ELSE active' = index - 1 /\ UNCHANGED stored
	/\ UNCHANGED <<loading, loadedOnce>>

LandsWhereAsked == loading \/ wanted = None \/ wanted = active
```

The Quint and TLA+ versions must say what every other variable does in each step. The earnest version names only the fields that change, and the app's own type checker reads it.

## Where earnest fits

Earnest is an explicit-state model checker, like TLC and Quint. Other methods check other things, and they work well together:

| Method | Examples | Checks | Coverage | Trade-off |
|---|---|---|---|---|
| Example-based tests | Vitest, `cargo test`, Playwright | Running code | The paths you script | High fidelity, misses orders you didn't script |
| Property-based tests and UI fuzzing | Bombadil, `fast-check`, `proptest` | Running code or a live UI | Random paths and inputs | Tests real code, can't show that no other path fails |
| Explicit-state model checking | earnest, TLC, Quint | A finite model | Every reachable state of the model | Covers every order, but the model can drift from the code |
| Deductive proofs of code | Verus, Kani, Dafny | The code itself | All inputs, unbounded too | Strongest guarantee, most proof effort |

## What differs

| | earnest | TLA+ with TLC | Quint |
|---|---|---|---|
| Language of the model | TypeScript or Rust, the app's own | TLA+ | Quint |
| Checked with the app's own type checker and linter | Yes | No | No |
| Setup | One binary, no Java, no network | Java and `tla2tools.jar` | Node, plus Java and Apalache for `verify` |
| Checks every state | Yes | Yes | Yes with `verify`. `run` samples paths |
| Checks "eventually" properties | Yes, under weak fairness only | Yes | Yes |
| Can export to TLA+ | Yes, and TLC confirms the result | Not applicable | Yes, through Apalache |

Earnest checks rules that must hold in every state, and states where nothing can happen. A model can also say that every run comes to a state ([`m.eventually`](/reference/typescript/#rules-about-runs) in TypeScript, [`#[eventually]`](/reference/rust/#rules-about-runs-witnesses-and-setups) in Rust), under weak fairness of each step and of each action marked `fair`, and `earnest confirm --tlc` compares those verdicts with TLC. Earnest has no strong fairness and no other temporal formulas. When the t3code agent found that a run can stay `waiting` after 5 failed checkpoint captures, earnest had no rules about runs, so the agent couldn't model it. For a property earnest can't state, export the model and use TLC.

## Limits of this comparison

- An agent wrote every model by reading the code, so a model can be wrong about the app. A broken rule is a lead to check in the code, not proof of a bug.
- "All" means what each agent's search found. Each agent modelled 2 to 7 machines and only listed the rest.
- One t3code bug is reproduced by a failing test. The other bugs, Zed's among them, are confirmed only by reading the source. None of them has been reported to its project.
- The models are not in this repository, so you can't rerun these numbers from it.
- One agent stopped on its first try because "the helix" named no repository. With `helix-editor/helix`, it went ahead.
