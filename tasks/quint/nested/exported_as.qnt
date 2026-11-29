module Counter {
  const Max: int
  var n: int
  action init = n' = 0
  action step = if (n < Max) n' = n + 1 else n' = n
}

module Lib {
  pure def double(x: int): int = 2 * x
  var m: int
  action mInit = m' = 0
  run libTest = mInit.expect(m == 0)
}

module CounterTest {
  import Lib.*
  export Lib as L
  import Counter(Max = 2) as C

  run reachesMaxTest = C::init.then(C::step).then(C::step).expect(C::n == double(1))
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
