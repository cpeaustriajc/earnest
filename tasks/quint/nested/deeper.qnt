module Counter {
  const Max: int
  var n: int
  action init = n' = 0
  action step = if (n < Max) n' = n + 1 else n' = n
}

module L1 {
  import Counter(Max = 2) as C
  run aTest = C::init.then(C::step).expect(C::n == 1)
}
module L2 {
  import L1 as One
}
/// @check
module W {
  import L2 as Two
}
