module Counter {
  const Max: int
  var n: int
  action init = n' = 0
  action step = if (n < Max) n' = n + 1 else n' = n
}

module CounterTest {
  import Counter(Max = 2) as C

  run reachesMaxTest = C::init.then(C::step).then(C::step).expect(C::n == 2)
}

module CounterSuite {
  import CounterTest as T

  run suiteTest = T::reachesMaxTest
}

/// @check
module CounterWitnesses {
  import CounterSuite as S
}
