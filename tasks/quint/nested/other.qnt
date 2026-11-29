module Counter {
  const Max: int
  var n: int
  action init = n' = 0
  action step = if (n < Max) n' = n + 1 else n' = n
}

module CounterEarly {
  import Counter(Max = 1).*

  run earlyTest = init.then(step).expect(n == 1)
}

module CounterTest {
  import CounterEarly as Early
  import Counter(Max = 2) as C

  run reachesMaxTest = C::init.then(C::step).then(C::step).expect(C::n == 2)
}

module CounterOther {
  import Counter(Max = 3) as D

  run otherTest = D::init.then(D::step).expect(D::n == 1)
}

/// @check
module CounterWitnesses {
  import CounterOther as O
  import CounterTest as T
}
