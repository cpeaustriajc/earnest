module Shelf {
  type Box = { labels: Set[str], sealed: bool, flagged: bool, age: int }
  var boxes: List[Box]
  var note: { merged: bool, sealedOne: bool, changed: bool, full: bool, old: bool, flaggedOne: bool }

  def checked(b: Box, wanted: Set[str]): Box =
    if (b.flagged and b.labels.exists(l => wanted.contains(l))) { ...b, flagged: false } else b

  action add(wanted: Set[str]): bool = {
    val seen = boxes.foldl([], (acc, b) => acc.append(checked(b, wanted)))
    val merges = seen.indices().exists(i => seen[i].labels == wanted and seen[i].sealed)
    val after = if (merges) seen else seen.append({ labels: wanted, sealed: false, flagged: false, age: 0 })
    all {
      after.length() <= 3,
      boxes' = after,
      note' = {
        merged: merges,
        sealedOne: seen.indices().exists(i => seen[i].sealed),
        changed: seen != boxes,
        full: seen.length() == 3,
        old: seen.indices().exists(i => seen[i].age > 1),
        flaggedOne: seen.indices().exists(i => seen[i].flagged),
      },
    }
  }

  action roundEnds: bool = all {
    boxes' = boxes.foldl([], (acc, b) => acc.append({ ...b, age: b.age + 1 })),
    note' = note,
  }

  action init = all {
    boxes' = [],
    note' = { merged: false, sealedOne: false, changed: false, full: false, old: false, flaggedOne: false },
  }

  action step = any {
    nondet wanted = Set(Set("a"), Set("b"), Set("a", "b")).oneOf()
    add(wanted),
    roundEnds,
  }

  val FewBoxes = boxes.length() <= 3
}
