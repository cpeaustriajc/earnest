# earnest_tla_values

The values TLC computes with, compared, normalized and printed as TLC 1.8.0 does. It is the first
part of earnest's own TLC evaluator: issue #178 keeps the rest.

A `Value` is a boolean, a 32-bit integer, a string, a model value, a set, an interval, a tuple, a
record, a function with a finite domain, or `Nat` or `Int`, which TLC keeps as names that only
answer whether a value is in them. Each behaves as TLC's class of the same kind:

- `compare` and `equals` follow TLC's `compareTo` and `equals` case for case. TLC asks the left
  value, so `{1, "a"}` fails as a string compared with an integer and `{"a", 1}` as an integer
  compared with a string, with TLC's messages. A tuple, a record and a function compare as
  functions when their domains allow it, so `<<1, 2>>` equals `[i \in 1..2 |-> i]`.
- Strings, model values and field names order by when they were first interned, not
  alphabetically: TLC sorts `{"zz", "aa"}` as `{"zz", "aa"}` when `"zz"` is written first. An
  `InternTable` gives each string its place.
- An untyped model value sorts before every other value and equals none of them. A typed one,
  such as `p_1`, refuses every value but a model value of its type or an untyped one.
- A set is normalized as TLC normalizes it: each element is placed by a binary search, and an
  element equal to one already placed is dropped, so `{1..3, {1, 2, 3}}` keeps `1..3`. A record
  and a function sort their domains by insertion, and refuse a field or a domain value given
  twice.
- `print` writes a value on one line as TLC does: `1..3`, `<<>>` for an empty function, a
  function over `1..n` as a tuple, a function over names as a record, any other as
  `(d :> v @@ ...)`.

- `pretty` lays out a printed value longer than 80 columns as TLC's `Values.ppr` does for
  `PrintT` and its messages: one element per line, by reading the printed text back as TLC does,
  so text TLC can't read back, such as a model value `p_1`, stays on one line.

`tests/tlc_values.rs` holds each probe's output from TLC 1.8.0; `tasks/tla/values.py` runs the
probes through TLC again.

Not yet here:

- the sets TLC keeps unenumerated, such as `SUBSET S`, `[S -> T]` and `S \X T`: the evaluator
  brings them,
- fingerprints,
- a name with non-ASCII letters: `print` asks Rust's Unicode tables whether it is a record field,
  where TLC asks Java's.
