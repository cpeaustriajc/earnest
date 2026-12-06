"""Print what TLC says of the value probes in crates/earnest_tla_values/tests/tlc_values.rs.

    python3 -I tasks/tla/values.py <workdir>

Each probe is a TLA+ expression TLC prints with `PrintT`, or the error TLC stops with. The
output lists each probe and TLC's answer, to compare with the expected text in the tests.
Needs Java.
"""

import pathlib
import subprocess
import sys
import urllib.request

TLA_TOOLS = "https://github.com/tlaplus/tlaplus/releases/download/v1.8.0/tla2tools.jar"

HEADER = """EXTENDS Integers, TLC
CONSTANTS M1, M2, p_1, p_2, q_1
"""

CONFIGURATION = "CONSTANTS M1 = M1\nM2 = M2\np_1 = p_1\np_2 = p_2\nq_1 = q_1\n"

PRINTED = [
    '{"zq", "aq", "mq"}',
    '{<<1, 2>>, [i \\in 1..2 |-> i], <<>>, <<3>>}',
    "{[fz |-> 1, fa |-> 2], [fa |-> 1]}",
    "[fz |-> 1, fa |-> 2]",
    "3 :> 1 @@ 1 :> 2",
    "1 :> 1 @@ 2 :> 2",
    "2 :> 1 @@ 3 :> 2",
    '[x \\in {"zq", "aq"} |-> 0]',
    '[x \\in {"a b", "zq"} |-> 0]',
    '[x \\in {"WF_x", "zq"} |-> 0]',
    '[x \\in {"_", "zq"} |-> 0]',
    '"a\\tb\\\\c"',
    "{1..3, {1, 2, 3}, 2..1, {}}",
    "{{}, 2..1}",
    "{<<>>, [fa |-> 1]}",
    "<<1, 2>> = (1 :> 1 @@ 2 :> 2)",
    '[fa |-> 1] = ("fa" :> 1)',
    "<<>> = [x \\in {} |-> 1]",
    "{M2, M1, 1}",
    "{1, M2, M1}",
    "M1 = 1",
    "1 = M1",
    "{p_2, M1, p_1}",
    "{p_1, M1}",
    "{{1, 2}, {3}, {0, 0, 1}, {}}",
    "{<<1, 2>>, <<1>>, <<0, 5, 6>>}",
    "{TRUE, FALSE}",
    "{(2 :> 0 @@ 3 :> 0), <<0, 0>>, (0 :> 1 @@ 1 :> 0)}",
    "{-1..0, 5..6, {1, 2}}",
]

REFUSED = [
    '{1, "aq"}',
    '{"aq", 1}',
    "{[fa |-> 1], 1}",
    "{(2 :> 1 @@ 3 :> 1), 1}",
    "{TRUE, 1}",
    "{1..2, 1}",
    "<<1>> = {1}",
    "{1} = <<1>>",
    '1 = "aq"',
    '"aq" = 1',
    "TRUE = 1",
    "{1} = 1",
    "[fa |-> 1] = <<1>>",
    "<<1>> = [fa |-> 1]",
    "{p_1, 1}",
    "{1, p_1}",
    "p_1 = 1",
    "1 = p_1",
    "{p_1, q_1}",
    "p_1 = q_1",
]


def fetch(url, path):
    if not path.exists():
        urllib.request.urlretrieve(url, path)
    return path


def run_module(jar, work, name, assumptions):
    lines = [f"---- MODULE {name} ----", HEADER]
    lines.extend(f"ASSUME PrintT({expression})" for expression in assumptions)
    lines.append("====")
    (work / f"{name}.tla").write_text("\n".join(lines) + "\n")
    (work / f"{name}.cfg").write_text(CONFIGURATION)
    result = subprocess.run(
        ["java", "-cp", str(jar), "tlc2.TLC", "-nowarning", name],
        cwd=work,
        capture_output=True,
        text=True,
        check=False,
    )
    output = result.stdout.split("\n")
    start = next(i for i, line in enumerate(output) if line.startswith("Starting..."))
    answer = []
    for line in output[start + 1 :]:
        if line.startswith(("Computing initial states", "Finished in", "The behavior")):
            break
        answer.append(line)
    return answer


def main():
    work = pathlib.Path(sys.argv[1])
    work.mkdir(parents=True, exist_ok=True)
    jar = fetch(TLA_TOOLS, work / "tla2tools.jar")
    printed = run_module(jar, work, "Printed", PRINTED)
    for expression, answer in zip(PRINTED, printed, strict=False):
        print(f"{expression}\n    {answer}")
    for i, expression in enumerate(REFUSED):
        answer = run_module(jar, work, f"Refused{i}", [expression])
        message = [line for line in answer if not line.startswith("Error: Evaluating")]
        print(f"{expression}\n    " + "\n    ".join(message))


if __name__ == "__main__":
    main()
