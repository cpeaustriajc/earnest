/// @check FewJars
module Pantry {
  type Jar = { labels: Set[str], sealed: bool, dusty: bool }
  var jars: List[Jar]
  var lastShelved: { kept: bool, sealedOne: bool, dustyOne: bool }

  def wiped(j: Jar, wanted: Set[str]): Jar =
    if (j.dusty and j.labels.exists(l => wanted.contains(l))) { ...j, dusty: false } else j

  action shelve(wanted: Set[str], sealed: bool): bool = {
    val tidy = jars.foldl([], (acc, j) => acc.append(wiped(j, wanted)))
    val kept = tidy.indices().exists(i => tidy[i].labels == wanted)
    all {
      kept or tidy.length() < 3,
      jars' = if (kept) tidy else tidy.append({ labels: wanted, sealed: sealed, dusty: false }),
      lastShelved' = {
        kept: kept,
        sealedOne: tidy.indices().exists(i => tidy[i].sealed),
        dustyOne: tidy.indices().exists(i => tidy[i].dusty),
      },
    }
  }

  action stock(wanted: Set[str]): bool = shelve(wanted, false)

  action stockSealed(wanted: Set[str]): bool = shelve(wanted, true)

  action gatherDust: bool = all {
    jars' = jars.foldl([], (acc, j) => acc.append({ ...j, dusty: true })),
    lastShelved' = lastShelved,
  }

  action init = all {
    jars' = [],
    lastShelved' = { kept: false, sealedOne: false, dustyOne: false },
  }

  action step = any {
    nondet wanted = Set(Set("a"), Set("b"), Set("a", "b")).oneOf()
    stock(wanted),
    nondet wanted = Set(Set("a"), Set("b"), Set("a", "b")).oneOf()
    stockSealed(wanted),
    gatherDust,
  }

  val FewJars = jars.length() <= 3
}
