// Chains of values and of definitions that each read the one before three times.
module chainVals {
  var total: int
  action init = total' = 0
  action step = {
    val v0 = total + 1
    val v1 = if (v0 > 3) v0 - 3 else v0
    val v2 = if (v1 > 3) v1 - 3 else v1
    val v3 = if (v2 > 3) v2 - 3 else v2
    val v4 = if (v3 > 3) v3 - 3 else v3
    val v5 = if (v4 > 3) v4 - 3 else v4
    val v6 = if (v5 > 3) v5 - 3 else v5
    val v7 = if (v6 > 3) v6 - 3 else v6
    val v8 = if (v7 > 3) v7 - 3 else v7
    all { total < 3, total' = v8 }
  }
  val small = total >= 0 and total < 9
}

module chainDefs {
  var total: int
  action init = total' = 0
  pure def f0(x: int): int = x + 1
  pure def f1(x: int): int = if (f0(x) > 3) f0(x) - 3 else f0(x)
  pure def f2(x: int): int = if (f1(x) > 3) f1(x) - 3 else f1(x)
  pure def f3(x: int): int = if (f2(x) > 3) f2(x) - 3 else f2(x)
  pure def f4(x: int): int = if (f3(x) > 3) f3(x) - 3 else f3(x)
  pure def f5(x: int): int = if (f4(x) > 3) f4(x) - 3 else f4(x)
  pure def f6(x: int): int = if (f5(x) > 3) f5(x) - 3 else f5(x)
  pure def f7(x: int): int = if (f6(x) > 3) f6(x) - 3 else f6(x)
  pure def f8(x: int): int = if (f7(x) > 3) f7(x) - 3 else f7(x)
  action step = all { total < 3, total' = f8(total) }
  val small = total >= 0 and total < 9
}
