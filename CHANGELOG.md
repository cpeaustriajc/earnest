# Changelog

Changes to Earnest on `main`, newest first. Nightly builds update this file automatically. For curated user-facing highlights, see the [docs changelog](https://earnest.cpeaustriajc.dev/changelog/).

## v0.5.0-nightly - 2026-12-31

### Maintenance & Dependencies
- Bump the cargo group across 1 directory with 7 updates ([#206](https://github.com/cpeaustriajc/earnest/issues/206))
- Bump the bun group with 8 updates ([#205](https://github.com/cpeaustriajc/earnest/issues/205))

## v0.5.0-nightly - 2026-12-26

### Documentation
- Add Earnest logo and favicons to docs and README ([#207](https://github.com/cpeaustriajc/earnest/issues/207))

## v0.4.1-nightly - 2026-12-10

### Changed
- Flatten speed rules into .agents/rules/ with Antigravity glob frontmatter ([100426b](https://github.com/cpeaustriajc/earnest/commit/100426bf9057c6e746daf2293f5a219ea8ed2178))
- Standardize agent tooling under .agents/ and remove redundant guardrails ([ab9cd38](https://github.com/cpeaustriajc/earnest/commit/ab9cd386df10a5f8d4071a137251ebe5c4fa4690))

## v0.4.1-nightly - 2026-12-07

### Changed
- Stop a release before it publishes when a crate or package is new to its registry ([#195](https://github.com/cpeaustriajc/earnest/issues/195))

## v0.4.0-nightly - 2026-12-07

### Changed
- Fail a check with no start state, read repeated runs once, and stop reading runs at the time limit ([#192](https://github.com/cpeaustriajc/earnest/issues/192)) ([#193](https://github.com/cpeaustriajc/earnest/issues/193))
- Keep SUBSET, [S -> T], records, \X, Seq and STRING lazy as TLC does (#178, slice 4c part 2) ([#191](https://github.com/cpeaustriajc/earnest/issues/191))
- Wrap long values as TLC's Values.ppr does (#178, slice 4b) ([#190](https://github.com/cpeaustriajc/earnest/issues/190))
- Evaluate a TLA+ spec's assumptions as TLC does (#178, slice 4c part 1) ([#189](https://github.com/cpeaustriajc/earnest/issues/189))
- Announce the breaking renames of 0.4.0 in the docs and the release notes ([#188](https://github.com/cpeaustriajc/earnest/issues/188))

## v0.4.0-nightly - 2026-12-06

### Changed
- Name the flags of which input combinations are enabled ([#187](https://github.com/cpeaustriajc/earnest/issues/187))

## v0.3.5-nightly - 2026-12-04

### Changed
- Play a run that repeats a chain of steps for each member of a set ([#159](https://github.com/cpeaustriajc/earnest/issues/159))
- Keep a let's first reading when no other end of its value gives one that can be followed ([#156](https://github.com/cpeaustriajc/earnest/issues/156))
- Typecheck a Quint check once and copy less of it while it is prepared ([#155](https://github.com/cpeaustriajc/earnest/issues/155))
- Grow the total of a fold that only adds, pushes or puts into it in place ([#154](https://github.com/cpeaustriajc/earnest/issues/154))

## v0.1.0-nightly - 2026-11-29

### Added
- Check Quint models, and add witness runs, eventually rules and setups ([#21](https://github.com/cpeaustriajc/earnest/issues/21)) ([#102](https://github.com/cpeaustriajc/earnest/pull/102))

### Changed
- Build Quint test modules whose specs define types, and name the cause when a check is not built ([#113](https://github.com/cpeaustriajc/earnest/pull/113))
- Merge pull request #112 ([#112](https://github.com/cpeaustriajc/earnest/pull/112))
- Build Quint test modules that hold two instances of one spec ([#107](https://github.com/cpeaustriajc/earnest/issues/107)) ([#109](https://github.com/cpeaustriajc/earnest/pull/109))
- Publish each nightly under a dated tag that is never replaced ([#75](https://github.com/cpeaustriajc/earnest/issues/75)) ([#81](https://github.com/cpeaustriajc/earnest/pull/81))
- Quint reader fixes ([#105](https://github.com/cpeaustriajc/earnest/pull/105))
- Disable automatic commit and PR attribution in agent settings ([0a1d2b4](https://github.com/cpeaustriajc/earnest/commit/0a1d2b41256580316d640e522deaa5235d8bb931))
- Write an XState machine out as a model file with modelFileOf ([#41](https://github.com/cpeaustriajc/earnest/issues/41)) ([#55](https://github.com/cpeaustriajc/earnest/pull/55))

### Fixed
- Fix the checkout of `main` on Windows: no `:` in a fixture's file name ([#103](https://github.com/cpeaustriajc/earnest/issues/103)) ([#106](https://github.com/cpeaustriajc/earnest/pull/106))

### Maintenance & Dependencies
- Bump the cargo group across 1 directory with 8 updates ([#52](https://github.com/cpeaustriajc/earnest/issues/52))
- Bump the github-actions group across 1 directory with 5 updates ([#28](https://github.com/cpeaustriajc/earnest/issues/28))
- Bump the bun group across 1 directory with 2 updates ([#29](https://github.com/cpeaustriajc/earnest/issues/29))
- Generate CHANGELOG.md and nightly release notes with git-cliff ([#104](https://github.com/cpeaustriajc/earnest/pull/104))

## v0.1.0-nightly - 2026-11-26

### Added
- Check XState and smlang state machines with Earnest's search ([#26](https://github.com/cpeaustriajc/earnest/issues/26)) ([#42](https://github.com/cpeaustriajc/earnest/pull/42))
- Publish to crates.io and npm under @earnestjs, GPL/LGPL licensed ([#23](https://github.com/cpeaustriajc/earnest/pull/23))
- Build the command line each night and install it with a script that checks its checksum ([#17](https://github.com/cpeaustriajc/earnest/pull/17))
- Replace archsnap with earnest version 1, a model checker for agents ([#11](https://github.com/cpeaustriajc/earnest/pull/11))

### Changed
- Write a TypeScript model part as a function of m that takes the model ([#13](https://github.com/cpeaustriajc/earnest/pull/13))
- Rename the tool to Earnest: crate earnest-cli, command earnest ([#2](https://github.com/cpeaustriajc/earnest/pull/2))

### Performance
- Store states as packed rows, merge levels on all threads and run prepared code ([#15](https://github.com/cpeaustriajc/earnest/pull/15))

### Fixed
- Show the value when a test finds a list that should be empty ([#12](https://github.com/cpeaustriajc/earnest/pull/12))

### Documentation
- Lead the README with why, and chart earnest, TLC and Quint from 1k to 10M states ([#31](https://github.com/cpeaustriajc/earnest/pull/31))
- Add adaptive overview SVG, verification comparison, and prioritized README ([#25](https://github.com/cpeaustriajc/earnest/pull/25))
- Trim README and move reference docs to Starlight site ([#22](https://github.com/cpeaustriajc/earnest/pull/22))
- Add a Starlight docs site whose quickstart leads with a prompt for coding agents, and show the TLA+ and Quint comparison as charts ([#19](https://github.com/cpeaustriajc/earnest/pull/19))

### Maintenance & Dependencies
- Run just check at a stop only when the tree changed since the last pass ([#32](https://github.com/cpeaustriajc/earnest/pull/32))
- Publish through trusted publishing, with no registry secrets ([#24](https://github.com/cpeaustriajc/earnest/pull/24))
- Run every tool and dependency on its newest release ([#27](https://github.com/cpeaustriajc/earnest/pull/27))
- Name the nightly release after the workspace version: v0.1.0-nightly ([#20](https://github.com/cpeaustriajc/earnest/pull/20))
- Build the check job with Rust 1.100.0 ([#16](https://github.com/cpeaustriajc/earnest/pull/16))
- Update permissions in settings.json ([82b88d3](https://github.com/cpeaustriajc/earnest/commit/82b88d3d121cd7776a70322af5039a739cf785cd))
- Lock the behavior tests and add the check recipes and hooks ([#9](https://github.com/cpeaustriajc/earnest/pull/9))
- Run just check in CI on every pull request ([#8](https://github.com/cpeaustriajc/earnest/pull/8))
- Prove the cron weekday index with Verus ([#7](https://github.com/cpeaustriajc/earnest/pull/7))
- Property tests for the scanner, import resolution and snapshot diff ([#6](https://github.com/cpeaustriajc/earnest/pull/6))
- Remove every comment and add the ast-grep comment rule ([#5](https://github.com/cpeaustriajc/earnest/pull/5))
- Add the agent setup: project skills, test guard and compact hooks ([#4](https://github.com/cpeaustriajc/earnest/pull/4))
