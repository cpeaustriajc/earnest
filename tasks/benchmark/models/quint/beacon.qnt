module Beacon {
  var lamps: List[int]
  var watch: int

  action init = all { lamps' = [0, 0, 0, 0], watch' = 0 }

  pure def glow(ls: List[int]): int = ls.foldl(0, (s, l) => s + l + 1)

  val turned = range(0, 4).foldl([], (acc, j) => acc.append(
    if (lamps[j] == 0) 1 else if (lamps[j] == 1) 2 else if (lamps[j] == 2) 3 else if (lamps[j] == 3) 0
    else if (lamps[j] == 4) 5 else if (lamps[j] == 5) 6 else if (lamps[j] == 6) 7 else if (lamps[j] == 7) 4
    else if (lamps[j] == 8) 9 else if (lamps[j] == 9) 10 else if (lamps[j] == 10) 11 else if (lamps[j] == 11) 8
    else if (lamps[j] == 12) 13 else if (lamps[j] == 13) 14 else if (lamps[j] == 14) 15 else 12
  ))

  action tend(i: int, w: int): bool = all {
    glow(turned) >= glow(lamps) - 12,
    glow(turned) <= glow(lamps) + 12,
    glow(turned) + w > 0,
    glow(turned) - w < 99,
    glow(turned) * 4 >= glow(lamps),
    glow(turned) % 2 + glow(turned) % 3 >= 0,
    glow(turned) != glow(lamps) + 99,
    lamps' = lamps.replaceAt(i, turned[i]),
    watch' = (watch + w + glow(turned) * 0) % 3,
  }

  action step = any {
    tend(0, 1), tend(0, 2), tend(0, 3), tend(0, 4), tend(0, 5), tend(0, 6),
    tend(0, 7), tend(0, 8), tend(0, 9), tend(0, 10), tend(0, 11), tend(0, 12),
    tend(1, 1), tend(1, 2), tend(1, 3), tend(1, 4), tend(1, 5), tend(1, 6),
    tend(1, 7), tend(1, 8), tend(1, 9), tend(1, 10), tend(1, 11), tend(1, 12),
    tend(2, 1), tend(2, 2), tend(2, 3), tend(2, 4), tend(2, 5), tend(2, 6),
    tend(2, 7), tend(2, 8), tend(2, 9), tend(2, 10), tend(2, 11), tend(2, 12),
    tend(3, 1), tend(3, 2), tend(3, 3), tend(3, 4), tend(3, 5), tend(3, 6),
    tend(3, 7), tend(3, 8), tend(3, 9), tend(3, 10), tend(3, 11), tend(3, 12),
  }

  val inside = lamps.length() == 4
}
