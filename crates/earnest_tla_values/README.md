# earnest_tla_values

The values TLC computes with, compared, normalized and printed as TLC 1.8.0 does. It is the first
part of earnest's own TLC evaluator: issue #178 keeps the rest.

A `Value` is a boolean, a 32-bit integer, a string, a model value, a set, an interval, a tuple, a
record, a function with a finite domain, a set TLC implements in Java (`Nat`, `Int`, `STRING`,
`ANY`, `Seq(S)`), which only answers whether a value is in it, or a lazy set, which TLC keeps as
the expression that made it (`SUBSET S`, `[S -> T]`, `[a : S]`, `S \X T`, and `\cup`, `\cap`,
`\` and `UNION` that can't be listed yet). Each behaves as TLC's class of the same kind:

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

- `contains`, `enumerate`, `size`, `is_empty_set` and `is_finite` ask each kind of set as TLC
  asks it: a record is in `[a : S]` by its fields, a function in `[S -> T]` by its domain and
  values, `ANY` accepts every value and refuses comparison even with itself, and a lazy set is
  listed only when it must be, in TLC's order (the last set of a product changes fastest; `SUBSET S`
  goes by size). `union`, `intersection`, `difference` and `big_union` compute at once only where
  TLC does.
- A lazy set compares as the set it lists, apart from two lazy sets of one kind, which compare
  by the sets that make them, so `SUBSET Nat = SUBSET Nat` holds.
- `print` lists a small lazy set (`SUBSET S` for `S` under 7 elements, a set of functions,
  records or tuples under 2000) and writes a larger one as its expression. `describe`, which
  TLC's messages use, also writes it as its expression when listing it fails.
- `pretty` lays out a printed value longer than 80 columns as TLC's `Values.ppr` does for
  `PrintT` and its messages: one element per line, by reading the printed text back as TLC does,
  so text TLC can't read back, such as a model value `p_1`, stays on one line.
- `Fingerprint` and `Value::fingerprint` hash values and state sequences using TLC's 64-bit
  `FP64` polynomial table (`FP64.Polys[0]`), matching TLC 1.8.0's state fingerprints bit for bit.

`tests/tlc_values.rs` and `tests/fingerprints.rs` hold TLC 1.8.0's outputs; `tasks/tla/values.py`
runs the value probes through TLC again.

Not yet here:

- the sets TLC keeps as a predicate or a function of a lazy domain, `{x \in S : P}` and
  `[x \in S |-> e]`, which need the evaluator,
- a name with non-ASCII letters: `print` asks Rust's Unicode tables whether it is a record field,
  where TLC asks Java's.
