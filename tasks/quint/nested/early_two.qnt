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
  import Counter(Max = 4) as Big

  run reachesMaxTest = C::init.then(C::step).then(C::step).expect(C::n == 2)
  run bigTest = Big::init.then(Big::step).then(Big::step).then(Big::step).expect(Big::n == 3)
}

/// @check
module CounterWitnesses {
  import CounterTest as T
}
