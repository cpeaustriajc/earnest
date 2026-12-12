import argparse
from itertools import product
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import time
import tempfile


COLLISIONS = ["Collision", "UnicodeStringFingerprint", "UnicodeFunctionFingerprint", "UnicodeRecordFingerprint"]


CASES = """
DiffTrace DiffTraceAlias DiffTraceTypeChange DepthFirstErrorTrace
Test2a Test2PostCondition SetPredValue DieHardAliasSub DieHardAliasSub2 DieHardAliasSup
DiffTraceThreeStates DiffTraceTwoStates DiffTraceMixedAlias DiffTraceFailingAlias
DiffTraceLasso DiffTraceAliasLasso DiffTraceMixedAliasLasso DiffTraceTypeChangeLasso
DiffTraceSafetyProp DiffTraceAliasSafetyProp AliasSafetyProp TLCSetInit
Github725 Github725b Github725c Github725d Github725e Github725f Github725g Github725h
Github1389 Github1389Violated Github1389ViolatedB Github1389Counting Github1389ViolatedC
DieHard DieHardTLA DieHardTLAPA PossibleTest PossibleCountsTest
PossibleFailActionTest PossibleFailStateTest PossibleFailMixedTest PossibleFailNoTransTest
PostConditionsTest PostConditionsFailTest
ActionLevelPropA ActionLevelPropB ActionLevelPropC ActionLevelPropD ActionLevelPropE
AssignmentInit AssignmentNext AssignmentNext2 AssignmentNext3 ConstantOperatorConfiguration
EmptySetEqStates EmptySubsetEq EmptySetEqAssume Test2 Test3 Test4
Github1515DoubleEval Github1515Enabled Github1515EnabledSafe Github1515Initial
Github1515InitialSafe Github1515Liveness Github1515LivenessSafe Github1515Nested
Github1515Successor Github1515SuccessorSafe
AssignmentInitNeg Continue DepthFirstTerminate EmptyOrderOfSolutions BagsTest
Continue/continue Github1515Enabled/continue AssignmentInit/continue
NoFairnessButLivePropA NoFairnessButLivePropB NoFairnessButLivePropD
NoFairnessButLivePropG NoFairnessButLivePropH NoFairnessButLivePropO NoFairnessButLivePropP
""".split()


def arguments(case):
    name, _, mode = case.partition("/")
    module = {
        "AliasSafetyProp": "Alias",
        "Github725h": "Github725g",
        "Test2PostCondition": "Test2",
        "DiffTraceThreeStates": "DiffTrace",
        "DiffTraceTwoStates": "DiffTrace",
        "DiffTraceTypeChangeLasso": "DiffTraceTypeChange",
        "DieHardTLAPA": "DieHardTLA",
        "PostConditionsFailTest": "PostConditionsTest",
    }.get(name, name)
    if name.startswith("DiffTrace") and module == name and name not in ("DiffTrace", "DiffTraceTypeChange"):
        module = "DiffTraceAlias"
    for prefix in ("DieHardAlias", "ActionLevelProp", "PossibleFail", "NoFairnessButLiveProp"):
        if name.startswith(prefix):
            module = prefix
    flags = ["-workers", "1", "-noGenerateSpecTE"]
    if name.startswith("DiffTrace") and name.endswith(("Lasso", "SafetyProp")):
        flags.append("-deadlock")
    if name == "TLCSetInit":
        flags.append("-deadlock")
    if mode == "continue":
        flags.extend(["-continue", "-metadir", "states"])
    if name.startswith(("PostConditions", "ActionLevelProp", "PossibleFailNoTrans")):
        flags.append("-deadlock")
    return [*flags, "-config", name + ".cfg", module]


def temporal_trace(output, status, difftrace=False):
    states = []
    closing = None
    for line in output.splitlines():
        if match := re.fullmatch(r"State (\d+): (.*)", line):
            if closing or int(match[1]) != len(states) + 1:
                return None
            if match[2] == "Stuttering":
                closing = ("stutter", len(states))
            else:
                states.append([])
        elif match := re.fullmatch(r"Back to state (\d+)(?::.*)?", line):
            if closing:
                return None
            closing = ("back", int(match[1]))
        elif states and not closing and (assignment := re.fullmatch(r"(?:/\\ )?(\w+ = .*)", line)):
            states[-1].append(assignment[1])
    if not states or not states[0] or (not difftrace and not all(states)):
        return None
    if status == 12 and closing is None:
        return [sorted(state) for state in states], None
    if status != 13 or not closing or not 1 <= closing[1] <= len(states):
        return None
    return [sorted(state) for state in states], closing


def incomplete_reason(process):
    if process.returncode == 255 or re.search(
        r"(?m)Incomplete:|Unsupported|^(?:Error: |: )(?:TLC cannot handle the temporal formula|"
        r"The current version of TLC does not support)|not supported", process.stdout,
    ):
        return "unsupported or incomplete"
    if process.returncode < 0 or process.returncode == 101 or re.search(
        r"StackOverflowError|OutOfMemoryError|java\.lang\.NullPointerException|stack overflow|"
        r"thread '[^']+' panicked at", process.stdout,
    ):
        return "aborted or failed internally"
    return None


def initial_candidates(output):
    candidates = []
    for block in re.split(r"^While working on the initial state:\n", output, flags=re.MULTILINE)[1:]:
        assignments = []
        for line in block.splitlines():
            if not line or re.match(r"^(?:Error: |\d+ states generated|The number of states generated:)", line):
                break
            if assignments and line[0].isspace():
                assignments[-1] += "\n" + line
            else:
                assignments.append(line)
        candidates.append(sorted(assignments))
    return candidates


def outcome(process):
    output = process.stdout
    result = {"exit": process.returncode}
    for field, pattern in {
        "iterative": r"^(\d+) states generated, (\d+) distinct states found\.$",
        "simulation": r"^The number of states generated: (\d+)",
        "seed": r"^Simulation using seed (-?\d+) and aril (\d+)",
        "counts": r"^(\d+) states generated, (\d+) distinct states found, (\d+) states left on queue",
        "depth": r"^The depth of the complete state graph search is (\d+)",
        "errors": r"^Error: (Attempted to compare the differently-typed model values [^\n]+|Attempted to check equality of integer [^\n]+ with non-integer:\n[^\n]+|The second argument of \\div is 0\.|The first argument of Assert evaluated to FALSE|The operator \w+, which equals line [^\n]+,\ncannot be used as a spec|The configuration file substitutes constant \w+ with non-constant \w+|Property \w+ is violated by the initial state|Action property \w+|Evaluating (?:action property|invariant) [\w!]+|Invariant \w+|Temporal property \w+|Postcondition \w+|The _POSSIBLE predicate \w+|Deadlock reached|Evaluating assumption line [^\n]+ failed\.|Assumption|The formula|The (?:invariant|property) [\w!]+ is a theorem that TLC cannot check|The view function \w+ cannot be a constant|The (?:action constraint|constraint|invariant|rlreward|periodic) \w+ specified in the configuration file|TLC requires .* not to take any argument, but one was given: \w+|Temporal formula is a tautology|TLC cannot handle the temporal formula|Evaluating postcondition \w+)",
        "recursion": r"^Error: (This was a Java StackOverflowError[^\n]*|Recursive temporal guard[^\n]*|Recursive or deeply nested temporal formula)",
        "missing_variables": r"^does not seem to contain the state variable (\w+)",
        "success": r"^Model checking completed. No error has been found",
        "prints": r'^"(?:ARG-EVALUATED|TLCSet works\.)"',
    }.items():
        result[field] = re.findall(pattern, output, re.MULTILINE)
    result["exception"] = re.findall(r"^Error: TLC threw an unexpected exception\.", output, re.MULTILINE)
    result["initial candidate"] = initial_candidates(output)
    result["errors"].extend(re.findall(
        r"^Error: (No next state actions defined to generate successor states from\.|"
        r"The spec is trivially false because [\w!]+ is false\.|"
        r"The constant parameter [\w!]+ is not assigned a value by the configuration file\.|"
        r"The invariant [\w!]+ is not a state predicate \(one with no primes or temporal operators\)\.|"
        r"A non-function \([^\n]+\) was applied as a function\.|"
        r"Attempted to apply function:\n[^\n]+\nto argument [^\n]+, which is not in the domain of the function\.|"
        r"Attempted to check if the value:\n[^\n]+\nis an element of (?:Nat|Int|STRING)\.)$",
        output, re.MULTILINE,
    ))
    result["errors"].extend(re.findall(
        r"^(?:Error: |: )?(TLC expected a boolean value, but did not find one\. "
        r"line \d+, col \d+ to line \d+, col \d+ of module [\w!]+)$",
        output, re.MULTILINE,
    ))
    if process.returncode == 75:
        result["printed pairs"] = re.findall(r'^".*"  .+$', output, re.MULTILINE)
    if process.returncode == 151:
        initial = re.findall(
            r"^Error: (In evaluation, the identifier [^\n]+ is either undefined or not an operator\.)\n"
            r"(line [^\n]+)\nWhile working on the initial state:\n"
            r"((?:(?:/\\ )?\w+ = [^\n]+\n)+)(?=\n|\d+ states generated)",
            output, re.MULTILINE,
        )
        if initial:
            result["evaluation"] = [
                (reason, location, sorted(assignments.splitlines()))
                for reason, location, assignments in initial
            ]
    if process.returncode == 75:
        result["errors"].extend(re.findall(
            r"^Error: (Successor state is not completely specified by "
            r"(?:the next-state action|action [\w!]+ of the next-state relation)\. "
            r"The following (?:variable is|variables are) not defined: [\w, ]+\.)$",
            output, re.MULTILINE,
        ))
        result["evaluation"] = sorted(set(re.findall(
            r"Attempted to check if the value:\n[^\n]+\nis in the integer interval [^\n]+", output
        )))
    if any(error.startswith("Evaluating invariant ") for error in result["errors"]):
        result["cause"] = re.findall(r"^Error: Evaluating invariant [\w!]+ failed\.\n([^\n]+)", output, re.MULTILINE)
    if any(error.startswith("Evaluating assumption ") for error in result["errors"]):
        result["cause"] = re.findall(r"^Error: Evaluating assumption [^\n]+ failed\.\n([^\n]+)", output, re.MULTILINE)
    if process.returncode == 14:
        result["assertion"] = re.findall(r"^Error: The first argument of Assert evaluated to FALSE; the second argument was:\n([^\n]+)", output, re.MULTILINE)
    if process.returncode in (11, 12, 14, 75) or any(error.startswith(("Invariant ", "Property ", "Action property ", "Evaluating invariant ")) for error in result["errors"]):
        result["trace"] = [
            sorted(re.findall(r"^(?:/\\ )?(\w+ = .*)$", state, re.MULTILINE))
            for state in re.split(r"^State (?:\d+)?:|violated by the initial state:", output, flags=re.MULTILINE)[1:]
        ]
    return result


def members(mask):
    return {state for state in range(2) if mask & (1 << state)}


def literal(states):
    return "{" + ", ".join(map(str, sorted(states))) + "}"


def two_state_cases(directory):
    for initial, left, right, allowed in product(range(1, 4), range(4), range(4), range(4)):
        name = f"Finite_{initial}_{left}_{right}_{allowed}"
        module = rf"""---- MODULE {name} ----
VARIABLE x
Init == x \in {literal(members(initial))}
Next == x' \in IF x = 0 THEN {literal(members(left))} ELSE {literal(members(right))}
Safe == x \in {literal(members(allowed))}
====
"""
        (directory / f"{name}.tla").write_text(module)
        (directory / f"{name}.cfg").write_text("INIT Init NEXT Next INVARIANT Safe\n")
        reachable = members(initial)
        for state in members(initial):
            reachable.update(members((left, right)[state]))
        status = 0 if reachable <= members(allowed) else 12
        yield name, ["-deadlock", "-workers", "1", "-noGenerateSpecTE", name], status


def regression_cases(directory):
    root = Path(__file__).resolve().parent
    flags = ["-workers", "1", "-noGenerateSpecTE"]
    for source in sorted((root / "regressions").glob("*.tla")):
        if source.stem in COLLISIONS:
            continue
        shutil.copyfile(source, directory / source.name)
        config = source.with_suffix(".cfg")
        if config.exists():
            shutil.copyfile(config, directory / config.name)
            yield source.stem, [*flags, source.stem], None
    for name in ("PartialSuccessor", "PartialInline", "PartialAlias", "PartialAbsent"):
        alias = " ALIAS Display" if name in ("PartialAlias", "PartialAbsent") else ""
        (directory / f"{name}.cfg").write_text(f"INIT Init NEXT Next{alias}\n")
        yield name, [*flags, name], 75
        yield f"{name}/dfid", [*flags, "-dfid", "4", name], 75
        for depth in ("5", "-1"):
            yield f"{name}/simulate/{depth}", [
                *flags, "-simulate", "num=1", "-seed", "5", "-depth", depth, name,
            ], 75
    for action in ("Indirect", "Quantified", "Grouped"):
        for alias in ("", " ALIAS Display"):
            name = "Partial" + action + ("Alias" if alias else "")
            config = directory / f"{name}.cfg"
            config.write_text(f"INIT Init NEXT {action}{alias}\n")
            yield name, [
                *flags, "-simulate", "num=1", "-seed", "5", "-config", config.name, "PartialActions",
            ], 75
    for directive, predicate, status in (
        ("CONSTRAINT", "AlwaysBad", 75),
        ("CONSTRAINT", "BadFunction", 75),
        ("INVARIANT", "AlwaysBad", 75),
        ("CONSTRAINT", "Later", 75),
        ("INVARIANT", "Later", 76),
        ("ACTION_CONSTRAINT", "Edge", 75),
    ):
        config = directory / f"PredicateValues{directive}{predicate}.cfg"
        config.write_text(f"INIT Init NEXT Next {directive} {predicate}\n")
        yield config.stem, [*flags, "-config", config.name, "PredicateValues"], status
        yield f"{config.stem}/simulation", [
            *flags, "-simulate", "num=1", "-seed", "1", "-config", config.name, "PredicateValues",
        ], status
    for name, options in [
        ("InitialAssertion", "INIT Bad NEXT Next"),
        ("InitialInvariantError", "INIT Init NEXT Next INVARIANT Invalid"),
        ("InitialConstraintError", "INIT Init NEXT Next CONSTRAINT Invalid"),
    ]:
        config = directory / f"{name}.cfg"
        config.write_text(options + "\n")
        yield name, [*flags, "-config", config.name, "InitialDiagnostics"], 75
    for name, options, status in [
        ("InitialOnly", "INIT Init PROPERTY Zero", 0),
        ("InitialFailure", "INIT Several PROPERTY Zero", 13),
        ("KnownTarget", "INIT Init PROPERTY Increasing", 13),
        ("FilteredTarget", "INIT Init CONSTRAINT Zero PROPERTY Decreasing", 13),
        ("ActionEvaluation", "INIT Init PROPERTY BadComparison", 75),
        ("FilteredAlias", "INIT Init CONSTRAINT Zero PROPERTY Alias", 13),
        ("FilteredConjunction", "INIT Init CONSTRAINT Zero PROPERTY Both", 13),
        ("FilteredArgument", "INIT Init CONSTRAINT Zero PROPERTY Indirect", 13),
        ("MixedProperty", "INIT Init PROPERTY Mixed", 13),
        ("PropertyLeaves", "INIT Init PROPERTY Leaves", 0),
        ("FilteredUniversal", "INIT Init CONSTRAINT Zero PROPERTY Every", 13),
        ("BoundArgument", "INIT Init CONSTRAINT Zero PROPERTY Parametric", 13),
    ]:
        config = directory / f"{name}.cfg"
        config.write_text(f"NEXT Next {options}\n")
        yield name, [*flags, "-config", config.name, "SafetyProperties"], status
    (directory / "Conditional.cfg").write_text("SPECIFICATION Spec CONSTRAINT Zero PROPERTY Conditional\n")
    yield "Conditional", [*flags, "-config", "Conditional.cfg", "SafetyProperties"], 13
    for property_name, status in [("Stuck", 12), ("Unrelated", 151)]:
        config = directory / f"{property_name}.cfg"
        config.write_text(f"SPECIFICATION Spec PROPERTY {property_name}\n")
        yield property_name, [*flags, "-config", config.name, "NamedTheorems"], status
    for property_name, status in [("Prop", 0), ("Wrong", 13)]:
        config = directory / f"Guard{property_name}.cfg"
        config.write_text(f"INIT Init NEXT Next PROPERTY {property_name}\n")
        yield config.stem, [*flags, "-config", config.name, "Guard"], status
    for name, options, status in [
        ("Inline", "PROPERTY Inline", 12),
        ("StateView", "VIEW Same PROPERTY Inline", 0),
        ("ConstantView", "VIEW One", 151),
    ]:
        config = directory / f"{name}.cfg"
        config.write_text(f"INIT Init NEXT Next CONSTRAINT Limit {options}\n")
        yield name, [*flags, "-config", config.name, "Boxed"], status
    for kind in ("ACTION_CONSTRAINT", "CONSTRAINT", "INVARIANT", "_PERIODIC", "_RL_REWARD"):
        for predicate in ("Typo", "Arg"):
            name = f"{kind}_{predicate}"
            config = directory / f"{name}.cfg"
            config.write_text(f"INIT Init NEXT Next CHECK_DEADLOCK FALSE {kind} {predicate}\n")
            yield name, [*flags, "-config", config.name, "Predicates"], 151
    for source in (root / "models").glob("Count.*"):
        shutil.copyfile(source, directory / source.name)
    (directory / "Boundary.cfg").write_text("SPECIFICATION Spec CONSTRAINT Limit\n")
    for name, extra, status in [("Boundary", [], 11), ("BoundaryNoDeadlock", ["-deadlock"], 0)]:
        yield name, [
            *flags, *extra, "-simulate", "num=1", "-seed", "1", "-depth", "3",
            "-config", "Boundary.cfg", "Count"
        ], status
    for depth, status in [(2, 0), (3, 12)]:
        yield f"CountSimulation{depth}", [
            *flags, "-simulate", "num=1", "-seed", "1", "-depth", str(depth), "Count"
        ], status
    (directory / "Unbounded.cfg").write_text("INIT Init NEXT Next INVARIANT Inv\n")
    yield "Unbounded", [
        *flags, "-simulate", "-depth", "3", "-seed", "1", "Unbounded"
    ], 0
    for name, depth in (
        ("SimMetrics", 3),
        ("SimHistory", 4),
        ("SimBranches", 3),
        ("SimQuantifiedBranches", 3),
        ("SpecBranches", 3),
        ("SimDynamic", 3),
    ):
        (directory / f"{name}.cfg").write_text("INIT Init NEXT Next INVARIANT Inv\n")
        yield name, [
            *flags, "-simulate", "num=2", "-depth", str(depth), "-seed", "1", name
        ], 0
    for spec, predicate in (("Spec", "One"), ("Direct", "Two"), ("Named", "AliasCheck")):
        config = directory / f"SpecBounds{spec}.cfg"
        config.write_text(f"SPECIFICATION {spec} POSTCONDITION {predicate}\n")
        yield config.stem, [*flags, "-config", config.name, "SpecBounds"], 0
    for action in ("Shared", "Negative", "Tup", "Ranges", "Empty"):
        config = directory / f"SpecBindings{action}.cfg"
        config.write_text(f"INIT Init NEXT {action} POSTCONDITION Check{action}\n")
        status = 11 if action == "Empty" else 0
        yield config.stem, [*flags, "-config", config.name, "SpecBindings"], status
    for name in ("ProductDraws", "EmptyFunctionDraws", "PowerDraws", "SetDraws"):
        (directory / f"{name}.cfg").write_text("INIT Init NEXT Next INVARIANT Inv\n")
        yield name, [*flags, "-seed", "1", name], 0
    (directory / "OffsetTrace.cfg").write_text("INIT Init NEXT Next INVARIANT Inv\n")
    (directory / "ProjectedSimulation.cfg").write_text(
        "INIT Init NEXT Next PROPERTY P VIEW V INVARIANT Inv\n"
    )
    yield "ProjectedSimulationFirst", [
        *flags, "-simulate", "num=1", "-depth", "-1", "-seed", "1", "ProjectedSimulation"
    ], 12
    for depth, status in [("-1", 12), ("4", 0)]:
        yield f"ProjectedSimulation{depth}", [
            *flags, "-simulate", "num=2", "-depth", depth, "-seed", "1", "ProjectedSimulation"
        ], status
    yield "TerminalOnly", [
        *flags, "-simulate", "num=1", "-depth", "-1", "-seed", "1",
        "-aril", "5", "OffsetTrace"
    ], 12
    for offset in ("-1", "0", "1", "5", "417"):
        yield f"OffsetTrace{offset}", [
            *flags, "-simulate", "num=1", "-depth", "5", "-seed", "1",
            "-aril", offset, "OffsetTrace"
        ], 12
    for name in ("SimChoice", "SimBound"):
        (directory / f"{name}.cfg").write_text("INIT Init NEXT Next INVARIANT Inv\n")
        for seed in (1, -5, 417):
            yield f"{name}{seed}", [
                *flags, "-simulate", "num=1", "-depth", "6", "-seed", str(seed), name
            ], 12
    for name, seed in [("SimRegister", "0"), ("SimLocal", "2"), ("SimNested", "6")]:
        (directory / f"{name}.cfg").write_text("INIT Init NEXT Next INVARIANT Inv\n")
        yield name, [*flags, "-simulate", "num=1", "-depth", "1", "-seed", seed, name], 12
    for initial, invariant in [("Init", "MixedInv"), ("Rounded", "RoundedInv")]:
        config = f"{invariant}.cfg"
        (directory / config).write_text(f"INIT {initial} NEXT Next INVARIANT {invariant}\n")
        yield invariant, [*flags, "-seed", "0", "-config", config, "MixedDraw"], 12
    (directory / "Seeded.cfg").write_text("INIT Init NEXT Next INVARIANT Inv\n")
    for index, seed in product((0, 71), (1, -5, 417)):
        yield f"SeededFP{index}Seed{seed}", [
            *flags, "-fp", str(index), "-seed", str(seed), "Seeded"
        ], 12
    yield "CountIterative", [*flags, "-dfid", "4", "Count"], 12
    yield "CountNegativeSeed", [
        *flags, "-simulate", "num=3", "-seed", "-9223372036854775808", "-depth", "2", "Count"
    ], 0
    yield "CountThreeTraces", [
        *flags, "-simulate", "num=3", "-seed", "1", "-depth", "2", "Count"
    ], 0


def seeded_cases():
    flags = ["-workers", "1", "-noGenerateSpecTE"]
    for module, seed, extra in (
        ("RandomElement", 8006803340504660123, []),
        ("RandomElement", 15041980, []),
        ("RandomElement", 8006803340504660123, ["-simulate", "num=1"]),
        ("RandomElementXandY", 8006642976694192746, []),
        ("RandomSubsetNext", 15041980, []),
    ):
        mode = "simulation" if extra else "bfs"
        yield f"{module}/{mode}/{seed}", [*flags, "-seed", str(seed), *extra, module], 12

    for module, status in (
        ("Github648", 0),
        ("RandomElement", 12),
        ("RandomElementXandY", None),
        ("RandomSubset", 12),
        ("RandomSubsetEmpty", 0),
        ("RandomSubsetNext", 12),
        ("RandomSubsetNextTuples", 12),
        ("RandomSubsetSetOfFcns", 0),
    ):
        for seed in (0, 1, -5, 417):
            yield f"{module}/bfs/{seed}", [*flags, "-seed", str(seed), module], status


def collision_expectation(name):
    if name == "Collision":
        return {
            "exit": 12, "errors": ["Invariant Inv"], "counts": [("2", "2", "0")],
            "trace": [['x = "A"'], ['x = "Ł"']], "success": [],
        }
    return {"exit": 0, "errors": [], "counts": [("4", "2", "0")],
            "success": ["Model checking completed. No error has been found"]}


def compare(name, flags, commands, directory, options, status):
    if "-fp" not in flags:
        flags = ["-fp", "71", *flags]
    durations = {checker: [] for checker in commands}
    for trial in range(options.runs):
        results = {}
        aborted = False
        for checker in reversed(commands) if trial % 2 else commands:
            started = time.perf_counter()
            process = subprocess.run(
                commands[checker] + flags, cwd=directory, timeout=options.timeout,
                text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            )
            durations[checker].append(time.perf_counter() - started)
            if reason := incomplete_reason(process):
                print(name, checker, reason, process.returncode, flush=True)
                aborted = True
            results[checker] = outcome(process)
            if options.temporal_traces and any(
                error.startswith("Temporal property ") for error in results[checker]["errors"]
            ):
                trace = temporal_trace(process.stdout, process.returncode, "-difftrace" in flags)
                if trace is None:
                    print(name, checker, "missing or malformed temporal trace", flush=True)
                    aborted = True
                results[checker]["temporal trace"] = trace
        if aborted:
            return False
        expected = results["java"]
        actual = results["native"]
        if options.collisions:
            if not expected["counts"] or expected["exit"] not in (0, 12):
                print(name, "invalid reference run", expected, flush=True)
                return False
            print(name, "java", expected["exit"], expected["counts"],
                  "native", actual["exit"], actual["counts"], flush=True)
            expected = collision_expectation(name)
            actual = {key: actual.get(key) for key in expected}
        differences = {
            key: (expected.get(key), actual.get(key)) for key in sorted(expected.keys() | actual.keys())
            if expected.get(key) != actual.get(key)
        }
        if status is not None and expected["exit"] != status:
            differences["expected exit status"] = (status, expected["exit"])
        if differences or not (expected["success"] or expected.get("simulation") or expected["errors"] or expected.get("evaluation")):
            print(name, differences or "unclassified reference result", flush=True)
            return False
    medians = " ".join(
        f"{checker}={statistics.median(times):.4f}s" for checker, times in durations.items()
    )
    print(name, "oracle" if options.collisions else "match", actual["exit"], medians, flush=True)
    return True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--jar", required=True, type=Path)
    parser.add_argument("--models", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/tlc"))
    parser.add_argument("--timeout", type=float, default=15)
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--temporal-traces", action="store_true",
                        help="also compare temporal state assignments and loop closure")
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--case", action="append", choices=CASES)
    selection.add_argument("--module", action="append")
    selection.add_argument("--difftrace", action="store_true", help="compare reduced traces for the upstream DiffTrace cases")
    selection.add_argument("--seeded", action="store_true")
    selection.add_argument("--regressions", action="store_true")
    selection.add_argument("--collisions", action="store_true")
    selection.add_argument("--two-state", action="store_true")
    options = parser.parse_args()
    if not (options.two_state or options.regressions or options.models):
        parser.error("--models is required unless --two-state or --regressions is specified")
    if options.runs < 1:
        parser.error("--runs must be positive")
    cases = COLLISIONS if options.collisions else options.module or options.case or CASES
    if options.difftrace:
        cases = [case for case in CASES if case.startswith("DiffTrace")]
        options.temporal_traces = True
    reference = ["java", "-Xmx512m", "-cp", str(options.jar.resolve()), "tlc2.TLC"]
    native = [str(options.binary.resolve())]
    matched = 0
    with tempfile.TemporaryDirectory() as directory:
        if options.regressions:
            checks = list(regression_cases(Path(directory)))
        elif options.two_state:
            checks = list(two_state_cases(Path(directory)))
        else:
            for pattern in ("*.tla", "*.cfg"):
                for source in options.models.glob(pattern):
                    shutil.copyfile(source, Path(directory) / source.name)
            if options.collisions:
                for source in (Path(__file__).resolve().parent / "regressions").glob("Collision.*"):
                    shutil.copyfile(source, Path(directory) / source.name)
            checks = [
                (name, ["-workers", "1", "-noGenerateSpecTE", name] if options.module else arguments(name), None)
                for name in cases
            ]
        if options.seeded:
            checks = list(seeded_cases())
        for name, flags, status in checks:
            if options.difftrace:
                flags = ["-difftrace", *flags]
            try:
                if compare(name, flags, {"java": reference, "native": native}, directory, options, status):
                    matched += 1
            except subprocess.TimeoutExpired as error:
                print(name, "timeout", error.cmd[0], flush=True)
    label = "met independent expectations" if options.collisions else "matched"
    print(f"{matched}/{len(checks)} {label}")
    return int(matched != len(checks))


if __name__ == "__main__":
    raise SystemExit(main())
