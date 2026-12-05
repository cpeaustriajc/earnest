/// @check CratesFit, NoTreeGoesNegative, TallyNamesARealTree, NoGroupOutweighsTheRest
module Orchard {
  type Crate = { tree: int, size: int, early: bool }
  pure val Trees = 0.to(2)
  pure val MostCrates = 3
  pure val Full = 2

  type Ledger = { top: int, mixed: bool, even: bool, heavy: int, lone: int, spread: int, firsts: int, light: Set[int] }

  var fruit: int -> int
  var crates: List[Crate]
  var tally: Ledger
  var wind: int

  action init = all {
    fruit' = Trees.mapBy(t => Full),
    crates' = [],
    tally' = { top: -1, mixed: false, even: true, heavy: 0, lone: -1, spread: 0, firsts: 0, light: Set() },
    wind' = 0,
  }

  def left(f: int -> int, group: Set[int]): int =
    group.fold(0, (sum, t) => sum + f.get(t))

  def packed(cs: List[Crate], t: int): int =
    cs.foldl(0, (n, c) => if (c.tree == t) n + c.size else n)

  def weightOf(f: int -> int, cs: List[Crate], group: Set[int]): int =
    group.fold(0, (sum, t) => sum + packed(cs, t) * 2 + f.get(t))

  def heaviestGroup(f: int -> int, cs: List[Crate]): int =
    Trees.powerset().fold(0, (best, g) => {
      val w = weightOf(f, cs, g) - left(f, g)
      if (w > best) w else best
    })

  def evenGroups(f: int -> int, cs: List[Crate]): bool =
    Trees.powerset().forall(g =>
      g.size() != 2 or weightOf(f, cs, g) <= weightOf(f, cs, Trees.exclude(g)) + 4
    )

  def loneTree(f: int -> int, cs: List[Crate]): int =
    Trees.fold(-1, (found, t) =>
      if (packed(cs, t) > 0 and Trees.exclude(Set(t)).forall(u => packed(cs, u) == 0)) t else found
    )

  def topTree(f: int -> int, cs: List[Crate]): int =
    Trees.fold(-1, (found, t) =>
      if (Trees.forall(u => weightOf(f, cs, Set(u)) <= weightOf(f, cs, Set(t)))) t else found
    )

  def ledger(f: int -> int, cs: List[Crate], t: int): Ledger = {
    top: topTree(f, cs),
    mixed: Trees.exists(u => u != t and packed(cs, u) > 0),
    even: evenGroups(f, cs),
    heavy: heaviestGroup(f, cs),
    lone: loneTree(f, cs),
    spread: weightOf(f, cs, Trees) - weightOf(f, cs, Set(t)),
    firsts: cs.foldl(0, (n, c) => if (c.early) n + 1 else n),
    light: Trees.filter(u => weightOf(f, cs, Set(u)) < weightOf(f, cs, Set(t))),
  }

  action pick(t: int): bool = {
    val crate = { tree: t, size: if (left(fruit, Trees) > 4) 2 else 1, early: packed(crates, t) == 0 }
    val after = crates.append(crate)
    val rest = fruit.set(t, fruit.get(t) - 1)
    all {
      crates.length() < MostCrates,
      ledger(rest, after, t).heavy >= ledger(fruit, crates, t).heavy,
      ledger(rest, after, t).light.size() <= ledger(fruit, crates, t).light.size() + 3,
      ledger(rest, after, t).spread >= ledger(fruit, crates, t).spread - 6,
      fruit' = rest,
      crates' = after,
      tally' = ledger(rest, after, t),
      wind' = wind,
    }
  }

  action ship: bool = all {
    crates.length() > 0,
    crates' = crates.tail(),
    fruit' = fruit,
    tally' = tally,
    wind' = wind,
  }

  action gust: bool = all {
    wind' = (wind + 1) % 3,
    fruit' = fruit,
    crates' = crates,
    tally' = tally,
  }

  action step = any {
    nondet t = Trees.filter(u => fruit.get(u) > 0).oneOf()
    pick(t),
    ship,
    gust,
  }

  val inside = wind < 3 and Trees.forall(t => fruit.get(t) <= Full)
  val CratesFit = crates.length() <= MostCrates
  val NoTreeGoesNegative = Trees.forall(t => fruit.get(t) >= 0)
  val NoGroupOutweighsTheRest = Trees.powerset().forall(g => weightOf(fruit, crates, g) <= weightOf(fruit, crates, Trees))
  val TallyNamesARealTree = tally.lone == -1 or tally.lone.in(Trees)
}
