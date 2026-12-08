---
trigger: glob
globs: "**/crates/earnest_check/src/**, **/crates/earnest_ir/src/**"
description: "Speed budgets, callgrind count rules, and equivalence checks for search and IR code."
---

- Much of this code runs for every state of a search, so a change can make the search slower
  with every test still passing. When you change what a search runs, run `just counts` and
  `just benchmark` before you keep it. Each holds a budget, and no limit is raised to pass it.
- Run `just same-answers <commit>` against the commit before your change. It must find 0
  differences.
- For a change made for speed, read `tasks/benchmark/TRIED.md` first. It lists what was
  measured and not kept, with the numbers, and how to judge a speed change.
- Say what result keeps a speed change before you measure it, and take the change back when it
  misses.
- A count that rises is explained before it is recorded: name the functions that grew, from a
  callgrind diff by function against the commit before, not "the compiler moved the loop".
- Code for a fast path stays out of what the general path runs in every state: give it a
  function of its own that is not inlined, chosen by one test, as `Codec::put_laid` is. The
  `quint/grid_1m` cases of `just counts` run only the general path and catch such a cost.
