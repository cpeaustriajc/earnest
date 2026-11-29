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
  import Counter(Max = 2).*
  run tTest = init.then(step).then(step).expect(n == 2)
}
/// @check
module W {
  import T as X
}
