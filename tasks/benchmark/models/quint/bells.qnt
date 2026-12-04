module Bells {
  var bells: int -> int

  pure val Bells = 1.to(3)

  action init = bells' = Bells.mapBy(_ => 0)

  action tick(b: int): bool = bells' = bells.set(b, (bells.get(b) + 1) % 10)

  action ring(b: int, k: int, n: int): bool = {
    val bell = bells.get(b)
    val same = bells.keys().filter(x => x != b and bells.get(x) == k)
    all {
      bell == k,
      if (same == Set())
        bells' = bells.set(b, (bell + n) % 10)
      else {
        val top = same.fold(0, (most, x) => if (x > most) x else most)
        if (bells.get(top) + n > 9)
          bells' = bells.set(b, 0)
        else if (top > b)
          bells' = bells.set(b, (bell + 1) % 10)
        else if (n == 1)
          bells' = bells.set(top, (bell + 2) % 10)
        else
          bells' = bells.set(b, (bell + n) % 10)
      },
    }
  }

  action step = any {
    nondet b = Bells.oneOf()
    tick(b),
    nondet b = Bells.oneOf()
    nondet k = 0.to(9).oneOf()
    nondet n = 1.to(3).oneOf()
    ring(b, k, n),
  }

  val inside = Bells.forall(b => bells.get(b) >= 0 and bells.get(b) <= 9)
}
