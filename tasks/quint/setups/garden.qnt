module Plots {
  type Bed = { beans: int, peas: int }
  pure val Empty: Bed = { beans: 0, peas: 0 }
}

module Season {
  pure val Rows = 2
}

/// @check tidy, watered
module Garden {
  import Season.*
  import Plots as P

  var bed: P::Bed
  var rain: int
  var hose: bool

  val watered = (if (hose) 1 else 0) + rain <= Rows + 1
  val tidy = bed.beans + bed.peas <= Rows

  action init = all { bed' = P::Empty, rain' = 0, hose' = false }
  action sowBean = all { bed.beans < Rows, bed' = { ...bed, beans: bed.beans + 1 }, rain' = rain, hose' = hose }
  action pour = all { rain < 2, rain' = rain + 1, bed' = bed, hose' = hose }
  action spray = all { hose' = not(hose), bed' = bed, rain' = rain }
  action step = any { sowBean, pour, spray }
}
