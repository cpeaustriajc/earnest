module Counter {
  const Max: int
  type Pos = { x: int, y: int }
  type Moves = List[Pos]
  var at: Pos
  var trail: Moves
  action init = all { at' = { x: 0, y: 0 }, trail' = [] }
  action step = if (at.x < Max) all { at' = { ...at, x: at.x + 1 }, trail' = trail.append(at) } else all { at' = at, trail' = trail }
  pure def origin: Pos = { x: 0, y: 0 }
}

module CounterTest {
  import Counter(Max = 2) as C
  import Counter(Max = 4) as B

  run cTest = C::init.then(C::step).expect(C::at.x == 1 and C::trail.length() == 1)
  run bTest = B::init.then(B::step).then(B::step).then(B::step).expect(B::at.x == 3 and B::trail[0] == B::origin)
}

/// @check
module CounterWitnesses {
  import CounterTest as T
}
