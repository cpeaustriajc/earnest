// A value that faults and is read many times, each time only where Quint does not evaluate it.
module held {
  var x: int
  pure val xs = [1, 2, 3]
  pure val m: int -> int = Map(1 -> 10)

  pure def many(bad: int): bool = bad + bad + bad + bad + bad + bad + bad + bad > 0

  pure def underFalseIf(n: int): bool = {
    val bad = xs[n + 5] + xs[n + 6] * xs[n + 7]
    if (n > 100) many(bad) and bad > 1 else true
  }
  pure def untakenAnd(n: int): bool = {
    val bad = xs[n + 5] + xs[n + 6] * xs[n + 7]
    not(n > 100 and many(bad) and bad > 1)
  }
  pure def untakenOr(n: int): bool = {
    val bad = m.get(n + 5) + m.get(n + 6) * m.get(n + 7)
    n < 100 or many(bad) or bad > 1
  }
  pure def untakenImplies(n: int): bool = {
    val bad = xs[n + 5] + xs[n + 6] * xs[n + 7]
    n > 100 implies (many(bad) and bad > 1)
  }
  pure def emptyLambda(n: int): bool = {
    val bad = xs[n + 5] + xs[n + 6] * xs[n + 7]
    n.to(n - 1).forall(y => y + bad + bad + bad + bad + bad + bad + bad > bad)
  }
  pure def readFirst(n: int): bool = {
    val bad = xs[n + 5] + xs[n + 6] * xs[n + 7]
    if (bad > 1) many(bad) else many(bad + 1)
  }
  pure def otherFaultFirst(n: int): bool = {
    val bad = (n + 1) / n + (n + 2) / n * (n + 3) / n
    if (m.get(n) > 0) many(bad) else many(bad + 1)
  }
  pure def otherFaultBefore(n: int): bool = {
    val bad = (n + 1) / n + (n + 2) / n * (n + 3) / n
    xs[n + 9] + bad + bad + bad + bad + bad + bad + bad > 0
  }
  pure def faultingTestOneBranch(n: int): bool = {
    val bad = (n + 1) / n + (n + 2) / n * (n + 3) / n
    if (xs[n] > 5) many(bad) else true
  }

  pure def eight(v: int): int = v + v + v + v + v + v + v + v
  pure def heldBeforeHeld(n: int): bool = {
    val missing = xs[n + 5] + xs[n + 6] * xs[n + 7]
    val byZero = (n + 1) / n + (n + 2) / n * (n + 3) / n
    missing + eight(byZero) > 0
  }
  pure def heldBeforeHeldTurned(n: int): bool = {
    val byZero = (n + 1) / n + (n + 2) / n * (n + 3) / n
    val missing = xs[n + 5] + xs[n + 6] * xs[n + 7]
    byZero + eight(missing) > 0
  }
  pure def heldInATestAfterHeld(n: int): bool = {
    val byZero = (n + 1) / n + (n + 2) / n * (n + 3) / n
    val missing = m.get(n + 5) + m.get(n + 6) * m.get(n + 7)
    val safe = n * 2 + n * 3 + n * 4 + n * 5 + 1
    byZero + (if (missing > 0) eight(safe) else 0) > 0
  }
  pure def firstPlusEight(first: int, second: int): int = first + eight(second)

  val falseIf = underFalseIf(x)
  val falseAnd = untakenAnd(x)
  val trueOr = untakenOr(x)
  val falseImplies = untakenImplies(x)
  val emptySet = emptyLambda(x)
  val faultsWhenRead = readFirst(x)
  val earlierFault = otherFaultFirst(x)
  val earlierSibling = otherFaultBefore(x)
  val testThatCanFault = faultingTestOneBranch(x)
  val earlierHeld = heldBeforeHeld(x)
  val earlierHeldTurned = heldBeforeHeldTurned(x)
  val earlierHeldInATest = heldInATestAfterHeld(x)
  val earlierArgument = firstPlusEight(xs[x + 5] + xs[x + 6] * xs[x + 7], (x + 1) / x + (x + 2) / x * (x + 3) / x) > 0

  action init = x' = 0
  action guarded = {
    val bad = xs[x + 5] + xs[x + 6] * xs[x + 7]
    all { x > 100, if (x > 200) many(bad) else true, x' = bad + bad + bad + bad + bad + bad + bad }
  }
  action stay = x' = x
  action step = any { guarded, stay }
}
