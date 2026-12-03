module Dials {
  var dials: List[int]

  action init = dials' = [0, 0, 0, 0, 0]

  action turn(i: int): bool = {
    val turned = dials.indices().fold([], (acc, j) => acc.append(if (j == i) (dials[j] + 1) % 10 else dials[j]))
    all {
      turned != dials,
      dials' = turned,
    }
  }

  action step = {
    nondet i = 0.to(4).oneOf()
    turn(i)
  }

  val inside = dials.length() == 5
}
