module Meters {
  var a: int
  var b: int
  var c: int
  var d: int

  pure val Full = 24

  action init = all { a' = 0, b' = 0, c' = 0, d' = 0 }
  action turnA = all { a < Full, a' = a + 1, b' = b, c' = c, d' = d }
  action turnB = all { b < Full, a' = a, b' = b + 1, c' = c, d' = d }
  action turnC = all { c < Full, a' = a, b' = b, c' = c + 1, d' = d }
  action turnD = all { d < Full, a' = a, b' = b, c' = c, d' = d + 1 }
  action step = any { turnA, turnB, turnC, turnD }

  val inside = a <= Full and b <= Full and c <= Full and d <= Full

  temporal fair = and {
    turnA.weakFair((a, b, c, d)),
    turnB.weakFair((a, b, c, d)),
    turnC.weakFair((a, b, c, d)),
    turnD.weakFair((a, b, c, d)),
  }

  /// @check
  temporal fills = fair.implies(eventually(a == Full and b == Full and c == Full and d == Full))
}
