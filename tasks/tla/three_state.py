"""Independently check stability verdicts and fair counterexamples for all three-state graphs."""

import argparse
from itertools import product
from pathlib import Path
import re
import subprocess
import tempfile


STATES = frozenset(range(3))
SUBSETS = [frozenset(i for i in STATES if mask & (1 << i)) for mask in range(8)]
SPECIFICATIONS = ("Base", "Weak", "Strong")


def literal(values):
    return "{" + ", ".join(map(str, sorted(values))) + "}"


def module(edges, goal):
    return rf"""---- MODULE Triple ----
VARIABLE x
Next == x' \in IF x = 0 THEN {literal(edges[0])}
               ELSE IF x = 1 THEN {literal(edges[1])} ELSE {literal(edges[2])}
Progress == Next /\ x' = 2
Base == x = 0 /\ [][Next]_x
Weak == Base /\ WF_x(Progress)
Strong == Base /\ SF_x(Progress)
Stable == <>[](x \in {literal(goal)})
====
"""


def reachable(edges, start, allowed):
    seen = {start}
    while True:
        larger = seen.union(*(edges[state] & allowed for state in seen))
        if seen == larger:
            return seen
        seen = larger


def fair(specification, enabled, recurring, takes_progress):
    if specification == "Base" or takes_progress:
        return True
    if specification == "Weak":
        return bool(recurring - enabled)
    return not recurring.intersection(enabled)


def possible_cycles(edges, enabled, specification):
    reached = reachable(edges, 0, STATES)
    for recurring in SUBSETS[1:]:
        if not recurring <= reached:
            continue
        if any(reachable(edges, state, recurring) != recurring for state in recurring):
            continue
        takes_progress = 2 in recurring and bool(enabled.intersection(recurring))
        if fair(specification, enabled, recurring, takes_progress):
            yield recurring


def valid_trace(output, edges, enabled, specification, goal):
    lines = [line for line in output.splitlines() if line.strip()]
    first = next((i for i, line in enumerate(lines) if line.startswith("State ")), None)
    if first is None:
        return False
    states = []
    index = first
    while index < len(lines):
        number = len(states) + 1
        line = lines[index]
        loop = re.fullmatch(r"Back to state (\d+)", line)
        if loop:
            start = int(loop[1]) - 1
            break
        if line == f"State {number}: Stuttering":
            start = len(states) - 1
            break
        if not re.fullmatch(rf"State {number}: <.+>", line) or index + 1 >= len(lines):
            return False
        value = re.fullmatch(r"x = ([012])", lines[index + 1])
        if not value:
            return False
        states.append(int(value[1]))
        index += 2
    else:
        return False
    if not states or states[0] != 0:
        return False
    if any(line.startswith(("State ", "Back to state ", "x = ")) for line in lines[index + 1:]):
        return False
    if not 0 <= start < len(states):
        return False
    steps = list(zip(states, [*states[1:], states[start]], strict=True))
    if any(a != b and b not in edges[a] for a, b in steps):
        return False
    recurring = set(states[start:])
    takes_progress = any(a != b and b == 2 for a, b in steps[start:])
    return bool(recurring - goal) and fair(specification, enabled, recurring, takes_progress)


def check(binary, directory, edges, goal, enabled, specification, violation):
    (directory / "Triple.tla").write_text(module(edges, goal))
    (directory / "Triple.cfg").write_text(
        f"SPECIFICATION {specification} PROPERTY Stable CHECK_DEADLOCK FALSE\n"
    )
    try:
        result = subprocess.run(
            [binary, "-workers", "1", "-noGenerateSpecTE", "Triple"], cwd=directory,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=10,
        )
    except subprocess.TimeoutExpired:
        return "timeout"
    if violation:
        if result.returncode != 13 or "Temporal property Stable was violated" not in result.stdout:
            return f"expected violation, exit {result.returncode}"
        if not valid_trace(result.stdout, edges, enabled, specification, goal):
            return "invalid counterexample"
    elif result.returncode or "Model checking completed. No error has been found" not in result.stdout:
        return f"expected success, exit {result.returncode}"
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    options = parser.parse_args()
    binary = options.binary.resolve()
    failures = 0
    total = 0
    violations = 0
    with tempfile.TemporaryDirectory() as directory:
        for edges in product(SUBSETS, repeat=3):
            enabled = {source for source in STATES - {2} if 2 in edges[source]}
            for specification in SPECIFICATIONS:
                cycles = list(possible_cycles(edges, enabled, specification))
                for goal in SUBSETS:
                    violation = any(recurring - goal for recurring in cycles)
                    error = check(binary, Path(directory), edges, goal, enabled, specification, violation)
                    total += 1
                    if error:
                        print(*map(literal, edges), literal(goal), specification, error, flush=True)
                        failures += 1
                    elif violation:
                        violations += 1
    print(f"{total - failures}/{total} met independent expectations, {violations} verified traces")
    return int(failures != 0)


if __name__ == "__main__":
    raise SystemExit(main())
