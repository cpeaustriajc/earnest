# TLC's standard modules

These are the standard modules that ship inside TLC 1.8.0's `tla2tools.jar`
(`tla2sany/StandardModules/`), copied unchanged from the build that reports
`Version 2026.12.03.193208`. They are under the MIT license in `LICENSE`, from
[tlaplus/tlaplus](https://github.com/tlaplus/tlaplus).

`earnest_tla_syntax` reads them when a spec names one and no file of that name is found, as SANY
does. Many of their definitions are placeholders that TLC replaces with Java code; a later slice of
#178 gives each its meaning.
