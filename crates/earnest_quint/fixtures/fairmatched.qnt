module heater {
  var heat: int
  var lid: bool
  var notes: Set[int]

  val vars = (heat, lid, notes)

  action init = all { heat' = 0, lid' = false, notes' = Set() }
  action warm = all { heat < 3, heat' = heat + 1, lid' = lid, notes' = notes }
  action boost = all { heat <= 2, heat' = heat + 1, lid' = lid, notes' = notes }
  action flip = all { heat' = heat, lid' = not(lid), notes' = notes }
  action note(p: int): bool = all { not(notes.contains(p)), heat' = heat, lid' = lid, notes' = notes.union(Set(p)) }
  action cool = all { heat > 0, heat' = 0, lid' = lid, notes' = notes }

  temporal warmed = weakFair(warm, (heat)).implies(eventually(heat == 3))
  temporal boosted = weakFair(boost, (heat)).implies(eventually(heat == 3))
  temporal warmedForLid = weakFair(warm, (lid)).implies(eventually(heat == 3))
  temporal opened = weakFair(warm, vars).implies(eventually(lid))
  temporal noted = Set(1, 2).forall(p => weakFair(note(p), (notes))).implies(eventually(notes == Set(1, 2)))
  temporal notedOne = weakFair(note(1), Set(notes)).implies(eventually(notes.contains(2)))
  temporal cooled = weakFair(cool, (heat, lid)).implies(leadsTo(heat == 3, heat == 0))
  temporal flipped = weakFair(flip, { h: heat, l: lid }).implies(always(eventually(lid)))
}

/// @check
module Direct {
  import heater.*
  action step = any { warm, boost, flip, nondet p = Set(1, 2).oneOf() note(p), cool }
  /// @check
  temporal rules = and { warmed, boosted, warmedForLid, opened, noted, notedOne, cooled, flipped }
}

/// @check
module Wrapped {
  import heater.*
  action step = any {
    all { heat >= 0, warm },
    all { heat >= 0, boost },
    all { heat >= 0, flip },
    nondet p = Set(1, 2).oneOf() all { heat >= 0, note(p) },
    all { heat >= 0, cool },
  }
  /// @check
  temporal rules = and { warmed, boosted, warmedForLid, opened, noted, notedOne, cooled, flipped }
}
