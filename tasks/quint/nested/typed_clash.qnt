module A {
  const K: int
  type T = int
  var a: T
  action init = a' = 0
  action step = a' = if (a < K) a + 1 else a
}
module B {
  const K: int
  type T = str
  var b: T
  action init = b' = "x"
  action step = b' = if (K > 0) "y" else b
}
module CounterTest {
  import A(K = 2) as P
  import B(K = 1) as Q
  import A(K = 3) as R
  run pTest = P::init.then(P::step).expect(P::a == 1)
  run qTest = Q::init.then(Q::step).expect(Q::b == "y")
  run rTest = R::init.then(R::step).then(R::step).then(R::step).expect(R::a == 3)
}
/// @check
module W {
  import CounterTest as T
}
