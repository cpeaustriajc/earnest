module Counter {
  const Max: int
  var n: int
  action init = n' = 0
  action step = if (n < Max) n' = n + 1 else n' = n
}

module CounterTest {
  import Counter(Max = 2) as C
  import Counter(Max = 4) as Big

  run reachesMaxTest = C::init.then(C::step).then(C::step).expect(C::n == 2)
  run bigReachesFourTest = Big::init.then(Big::step).expect(Big::n == 1)
  run bigPassesTwoTest = Big::init.then(Big::step).then(Big::step).then(Big::step).expect(Big::n == 3)
  run bothTest = all { C::init, Big::init }.then(all { C::step, Big::step }).expect(C::n == Big::n)
}

/// @check
module CounterWitnesses {
  import CounterTest as T
}
