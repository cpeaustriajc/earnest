import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


CASES = """
DieHard DieHardTLA DieHardTLAPA PossibleTest PossibleCountsTest
PossibleFailActionTest PossibleFailStateTest PossibleFailMixedTest PossibleFailNoTransTest
PostConditionsTest PostConditionsFailTest
ActionLevelPropA ActionLevelPropB ActionLevelPropC ActionLevelPropD ActionLevelPropE
AssignmentInit AssignmentNext AssignmentNext2 AssignmentNext3 ConstantOperatorConfiguration
EmptySetEqStates EmptySubsetEq EmptySetEqAssume Test2 Test3 Test4
Github1515DoubleEval Github1515Enabled Github1515EnabledSafe Github1515Initial
Github1515InitialSafe Github1515Liveness Github1515LivenessSafe Github1515Nested
Github1515Successor Github1515SuccessorSafe
""".split()


def arguments(name):
    module = {
        "DieHardTLAPA": "DieHardTLA",
        "PostConditionsFailTest": "PostConditionsTest",
    }.get(name, name)
    for prefix in ("ActionLevelProp", "PossibleFail"):
        if name.startswith(prefix):
            module = prefix
    flags = ["-workers", "1", "-noGenerateSpecTE"]
    if name.startswith(("PostConditions", "ActionLevelProp", "PossibleFailNoTrans")):
        flags.append("-deadlock")
    return [*flags, "-config", name + ".cfg", module]


def outcome(process):
    output = process.stdout
    result = {"exit": process.returncode}
    for field, pattern in {
        "counts": r"^(\d+) states generated, (\d+) distinct states found, (\d+) states left on queue",
        "depth": r"^The depth of the complete state graph search is (\d+)",
        "errors": r"^Error: (Invariant \w+|Temporal property \w+|Postcondition \w+|The _POSSIBLE predicate \w+|Deadlock reached|Assumption|The formula)",
        "success": r"^Model checking completed. No error has been found",
        "prints": r'^"ARG-EVALUATED"',
    }.items():
        result[field] = re.findall(pattern, output, re.MULTILINE)
    if process.returncode in (11, 12):
        result["trace"] = [
            sorted(re.findall(r"^(?:/\\ )?(\w+ = .*)$", state, re.MULTILINE))
            for state in re.split(r"^State \d+:|violated by the initial state:", output, flags=re.MULTILINE)[1:]
        ]
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--jar", required=True, type=Path)
    parser.add_argument("--models", required=True, type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/tlc"))
    parser.add_argument("--timeout", type=float, default=15)
    parser.add_argument("--case", action="append", choices=CASES)
    options = parser.parse_args()
    cases = options.case or CASES
    reference = ["java", "-Xmx512m", "-cp", str(options.jar.resolve()), "tlc2.TLC", "-fp", "71"]
    native = [str(options.binary.resolve())]
    matched = 0
    with tempfile.TemporaryDirectory() as directory:
        for pattern in ("*.tla", "*.cfg"):
            for source in options.models.glob(pattern):
                shutil.copyfile(source, Path(directory) / source.name)
        for name in cases:
            try:
                expected, actual = [
                    outcome(subprocess.run(
                        command + arguments(name), cwd=directory, timeout=options.timeout,
                        text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                    ))
                    for command in (reference, native)
                ]
            except subprocess.TimeoutExpired as error:
                print(name, "timeout", error.cmd[0], flush=True)
                continue
            differences = {key: (value, actual[key]) for key, value in expected.items() if value != actual[key]}
            if differences or not (expected["success"] or expected["errors"]):
                print(name, differences or "unclassified reference result", flush=True)
            else:
                matched += 1
                print(name, "match", actual["exit"], flush=True)
    print(f"{matched}/{len(cases)} matched")
    return int(matched != len(cases))


if __name__ == "__main__":
    raise SystemExit(main())
