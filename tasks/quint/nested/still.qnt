module Counter {
  const Max: int
  type Step = int
  var n: Step
  action init = n' = 0
  action step = if (n < Max) n' = n + 1 else n' = n
}

module CounterTest {
  import Counter(Max = 2) as C
  import Counter(Max = 4) as B

  run cTest = C::init.then(C::step).expect(C::n == 1)
  run bTest = B::init.expect(B::n == 0)
}

module helper {
  var h: int
}

/// @check
module CounterWitnesses {
  import CounterTest as T
  import helper.*
  import helper as H
}
