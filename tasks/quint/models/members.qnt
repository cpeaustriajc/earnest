/// @check
module members {
  var water: int
  var boiling: bool

  pure val Sizes = Set(1, 2)

  action fill(n: int): bool = all { water' = n, boiling' = false }
  action pour(n: int): bool = all { n <= 3, water' = n, boiling' = false }
  action init = fill(0)
  action boil = all { water < 3, water' = water + 1, boiling' = true }
  action step = boil
  action topUp = all { water' = water + 1, boiling' = true }
  action splash = {
    nondet drop = Set(1, 2).oneOf()
    all { water' = water + drop, boiling' = true }
  }

  run boiledOnce(n: int): bool = fill(n).then(boil)
  run eachSize = Sizes.forall(n => fill(n).then(boil).expect(water == n + 1))

  run literalPassesTest = Set(0, 1, 2).forall(n => fill(n).expect(water == n))
  run literalFailsTest = Set(0, 1, 2).forall(n => fill(n).then(boil).expect(water < 3))
  run namedPassesTest = Sizes.forall(n => fill(n).then(boil).expect(water == n + 1))
  run namedFailsTest = Sizes.forall(n => fill(n).then(boil).expect(water == 2))
  run builtPassesTest = 0.to(1).map(n => n + 1).forall(n => boiledOnce(n).expect(water == n + 1))
  run builtFailsTest = 0.to(2).map(n => n + 1).forall(n => boiledOnce(n).expect(water > n))
  run nestedPassesTest = Set(0, 1).forall(n => Set(false, true).forall(twice =>
    fill(n).then(if (twice) boil.then(boil) else boil).expect(boiling)))
  run nestedFailsTest = Set(0, 1, 2).forall(n => Set(false, true).forall(twice =>
    fill(n).then(if (twice) boil.then(boil) else boil).expect(boiling)))
  run emptyPassesTest = Set().forall(n => fill(n).expect(false))
  run guardFailsTest = Set(1, 5).forall(n => pour(n).expect(true))
  run oneActionPassesTest = Set(1, 3).forall(n => pour(n))
  run oneActionFailsTest = Set(1, 5).forall(n => pour(n))
  run failPassesTest = Set(3, 4).forall(n => fill(n).then(boil.fail()))
  run failFailsTest = Set(2, 3).forall(n => fill(n).then(boil.fail()))
  run repsPassesTest = Set(0, 1).forall(n => fill(n).then((3 - n).reps(_ => boil)).expect(water == 3))
  run repsFailsTest = Set(0, 1).forall(n => fill(n).then(3.reps(_ => boil)).expect(water == 3))
  run splashPassesTest = Set(0, 1).forall(n => fill(n).then(splash).expect(water <= n + 2))
  run splashFailsTest = Set(0, 1).forall(n => fill(n).then(splash).expect(water == n + 1))
  run calledPassesTest = eachSize
  run pairsPassesTest = Set((0, 1), (1, 2)).forall(((n, after)) => fill(n).then(boil).expect(water == after))
  run pairsFailsTest = Set((0, 1), (1, 3)).forall(((n, after)) => fill(n).then(boil).expect(water == after))
  run conditionPassesTest = Set(1, 2).forall(n => all { n > 0, n < 3 })
  run someConditionPassesTest = Set(0, 1).exists(n => all { n > 0, n < 3 })

}

/// @check
module membersUnread {
  var water: int
  var boiling: bool

  action fill(n: int): bool = all { water' = n, boiling' = false }
  action init = fill(0)
  action boil = all { water < 3, water' = water + 1, boiling' = true }
  action step = boil
  action topUp = all { water' = water + 1, boiling' = true }

  run someSizeTest = Set(0, 1, 2).exists(n => fill(n).expect(water == 2))
  run fromStateTest = Set(water).forall(n => fill(n).expect(water == n))
  run carriedTest = Set(0, 1).forall(n => (if (n == 0) fill(0) else topUp).expect(water == n))
  run pickedFirstTest = Set(0, 1).forall(n => {
    nondet extra = Set(1, 2).oneOf()
    fill(n + extra).expect(water <= n + 2)
  })
  run zeroRoundsTest = Set(2, 3).forall(n => fill(n).then((3 - n).reps(_ => boil)).expect(water == 3))
  run underPickTest = {
    nondet extra = Set(0, 1).oneOf()
    Set(0, 1).forall(n => fill(n + extra).expect(water >= n))
  }
}
