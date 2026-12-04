module Tides {
  var harbor: { tide: int, wave: int, shells: Set[int] }
  var moon: int
  var storms: int

  pure val Full = 14

  action init = all { harbor' = { tide: 0, wave: 0, shells: Set() }, moon' = 0, storms' = 0 }
  action rise = all {
    harbor' = { ...harbor, tide: (harbor.tide + 1) % (Full + 1) },
    moon' = moon,
    storms' = storms,
  }
  action roll = all {
    harbor' = { ...harbor, wave: (harbor.wave + 1) % (Full + 1), shells: harbor.shells.union(Set(harbor.wave % 9)) },
    moon' = moon,
    storms' = storms,
  }
  action wax = all { harbor' = harbor, moon' = (moon + 1) % (Full + 1), storms' = storms }
  action brew = all { storms < 4, harbor' = harbor, moon' = moon, storms' = storms + 1 }
  action step = any { rise, roll, wax, brew }

  val inside = harbor.tide <= Full and harbor.wave <= Full and moon <= Full

  temporal fair = and {
    rise.weakFair(harbor),
    roll.weakFair(harbor),
    wax.weakFair(moon),
    brew.weakFair(storms),
  }

  /// @check
  temporal turns = 0.to(Full).forall(i => fair.implies(leadsTo(moon == i, harbor.tide == i)))
}
