# TLA+ compared with SANY

Earnest's TLA+ parser (`crates/earnest_tla_syntax`) must read every module SANY reads and refuse
every module SANY can't parse. `sany.py` records what SANY says, and an ignored test compares:

```sh
python3 -I tasks/tla/sany.py target/sany
EARNEST_TLA_SANY=target/sany/sany.tsv cargo test -p earnest_tla_syntax --test sany -- --ignored
```

The script needs Java and git and takes about 3 minutes on 4 cores. It fetches:

- `tla2tools.jar` from TLC's `v1.8.0` release. That release is rebuilt as TLC changes; the run
  below used the build that reports `Version 2026.12.03.193208`, SHA-256 `05d74114...bb32f63e`.
- [tlaplus/Examples](https://github.com/tlaplus/Examples) at `efba04f`, 433 `.tla` files.
- the tlapm library at `945cbf9` and CommunityModules `202612012002`, on SANY's `TLA-Library`
  path, so the proofs and the community modules the examples use are found.

It runs SANY on every example, and on 3 broken copies of each: one edit each, picked with a fixed
seed from a list of edits that remove a bracket, swap `/\` and `\/`, chain `=`, repeat an operator,
drop a keyword and the like. SANY's answer is one of four:

| Verdict | Meaning | Earnest must |
|---|---|---|
| `OK` | SANY reads it | read it |
| `FAIL` | SANY can't parse it | refuse it |
| `SEMANTIC` | SANY parses it and refuses it in its semantic phase | either; both refuse the module |
| `SKIP` | SANY crashes, or a module it imports is missing | nothing |

The 70 modules of TLC's standard library, CommunityModules and the tlapm library are listed as
`OK` without running SANY.

## Results on 2026-12-05

| Files | Verdict | Earnest agrees |
|---|---|---:|
| Library modules | `OK` | 70 of 70 |
| Examples | `OK` | 431 of 431 |
| Broken copies | `OK` | 294 of 294 |
| Broken copies | `FAIL` | 447 of 447 |
| Broken copies | `SEMANTIC` | earnest reads 28 of 30 |
| Examples and copies | `SKIP` | not compared: 2 examples import `Apalache`, 4 copies crash SANY or lose an import |

The two `SEMANTIC` copies earnest refuses are the known difference in
`crates/earnest_tla_syntax/README.md`: an infix operator written before a bulleted list. The
parse of all 1,272 files takes 0.4 s in a release build.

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

This compares only whether a module parses. Whether earnest's tree groups each expression as
SANY's does is checked by the tests in `crates/earnest_tla_syntax/tests/parse.rs`, each case
checked against SANY by hand; a comparison with SANY's whole tree comes with the semantic phase.
