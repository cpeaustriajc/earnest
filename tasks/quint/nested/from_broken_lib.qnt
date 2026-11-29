module Counter {
  const Max: int
  var n: int
  action init = n' = 0
  action step = if (n < Max) n' = n + 1 else n' = n
}

module Early {
  import Counter(Max = 1) as E
  run eTest = E::init.then(E::step).expect(E::n == 1)
}
module T {
  import Early as Ea
  import Counter(Max = 2) as C
  run tTest = C::init.then(C::step).expect(C::n == 5)
}
