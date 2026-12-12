"""Record what TLC 1.8.0 computes for each probe module in crates/earnest_tla_evaluator/tests/states.

    python3 -I tasks/tla/states.py <workdir>

Writes <Module>.out beside each <Module>.tla that has a matching <Module>.cfg. Needs Java.
"""

import pathlib
import re
import shutil
import subprocess
import sys
import urllib.request

TLA_TOOLS = "https://github.com/tlaplus/tlaplus/releases/download/v1.8.0/tla2tools.jar"
CACHED_JAR = pathlib.Path("/tmp/tla-probe/tla2tools.jar")
PROBES = pathlib.Path(__file__).resolve().parents[2] / "crates/earnest_tla_evaluator/tests/states"
CONFIG_KEYWORDS = {
    "CONSTANT",
    "CONSTANTS",
    "CONSTRAINT",
    "CONSTRAINTS",
    "ACTION_CONSTRAINT",
    "ACTION_CONSTRAINTS",
    "INVARIANT",
    "INVARIANTS",
    "INIT",
    "NEXT",
    "VIEW",
    "SYMMETRY",
    "SPECIFICATION",
    "PROPERTY",
    "PROPERTIES",
    "ALIAS",
    "POSTCONDITION",
    "POSTCONDITIONS",
    "_PERIODIC",
    "_RL_REWARD",
    "_POSSIBLE",
    "CHECK_DEADLOCK",
}
ERROR_STOP_PREFIXES = (
    "While working on the initial state:",
    "Error: The behavior up to this point is:",
    "Error: The error occurred when TLC was evaluating the nested",
    "Error: TLC was unable to fingerprint.",
    "Fingerprint Stack Trace:",
    "Finished in ",
    "The depth of the complete state graph search",
    "The exception was ",
    "Model checking completed.",
)
GENERATED_LINE = re.compile(r"^\d+\s+states?\s+generated,")
SUMMARY_COUNTS = re.compile(r"(\d+)\s+states?\s+generated,\s+(\d+)\s+distinct\s+states?\s+found")
SUMMARY_DEPTH = re.compile(r"The depth of the complete state graph search is (\d+)\.")
HEADER_LINE = re.compile(r"^generated=(\d+)\s+distinct=(\d+)\s+depth=(\d+)$")
CONFIG_TOKEN = re.compile(r'"[^"]*"|<-|[{}(),\[\]!=]|-?\d+|(?:(?!<-)[^\s"{}(),\[\]!=])+')


def fetch_jar(url, path):
    if path.exists():
        return path
    if CACHED_JAR.exists():
        shutil.copy(CACHED_JAR, path)
        return path
    urllib.request.urlretrieve(url, path)
    return path


def compile_state_dump(jar, work):
    classes = work / "classes"
    classes.mkdir(parents=True, exist_ok=True)
    source = pathlib.Path(__file__).with_name("StateDump.java")
    subprocess.run(["javac", "-d", str(classes), "-cp", str(jar), str(source)], check=True)
    return classes


def strip_config_comments(text):
    without_blocks = re.sub(r"\(\*.*?\*\)", " ", text, flags=re.DOTALL)
    return re.sub(r"\\\*[^\n]*", " ", without_blocks)


def value_has_model(tokens, index):
    if index >= len(tokens):
        return False, index
    token = tokens[index]
    if token == "{":
        index += 1
        found = False
        while index < len(tokens) and tokens[index] != "}":
            if tokens[index] == ",":
                index += 1
                continue
            item_has_model, index = value_has_model(tokens, index)
            found = found or item_has_model
        if index < len(tokens) and tokens[index] == "}":
            index += 1
        return found, index
    is_scalar = (
        re.fullmatch(r"-?\d+", token) is not None
        or (len(token) >= 2 and token.startswith('"') and token.endswith('"'))
        or token in ("TRUE", "FALSE")
    )
    return (not is_scalar), index + 1


def has_model_values(configuration_path):
    text = strip_config_comments(configuration_path.read_text(encoding="utf-8"))
    tokens = CONFIG_TOKEN.findall(text)
    index = 0
    in_constants = False
    while index < len(tokens):
        token = tokens[index]
        if token in CONFIG_KEYWORDS:
            in_constants = token in ("CONSTANT", "CONSTANTS")
            index += 1
            continue
        if not in_constants:
            index += 1
            continue
        if token == "<-":
            index += 2
            if index - 1 < len(tokens) and tokens[index - 1] == "[":
                while index < len(tokens) and tokens[index] != "]":
                    index += 1
                index += 2
            continue
        if token == "=":
            index += 1
            if index < len(tokens) and tokens[index] == "[":
                while index < len(tokens) and tokens[index] != "]":
                    index += 1
                index += 1
            found, index = value_has_model(tokens, index)
            if found:
                return True
            continue
        index += 1
    return False


def is_stop_line(line):
    return line.startswith(ERROR_STOP_PREFIXES) or GENERATED_LINE.match(line) is not None


def extract_error(stdout, stderr):
    text = stdout if "Error:" in stdout else (stderr if "Error:" in stderr else stdout + stderr)
    lines = text.splitlines()
    start = next((i for i, line in enumerate(lines) if line.startswith("Error:")), None)
    if start is None:
        raise RuntimeError(f"TLC failed without an Error: line:\n{text}")
    kept = []
    if lines[start] == "Error: TLC threw an unexpected exception.":
        exception_line = next(
            (
                i
                for i in range(start + 1, len(lines))
                if lines[i].startswith("The exception was ")
            ),
            None,
        )
        if (
            exception_line is None
            or exception_line + 1 >= len(lines)
            or not lines[exception_line + 1].startswith(":")
        ):
            raise RuntimeError(f"Unexpected TLC exception format:\n{text}")
        first = "Error: " + lines[exception_line + 1][1:].lstrip(" ")
        kept.append(first)
        tail_start = exception_line + 2
    else:
        kept.append(lines[start])
        tail_start = start + 1
    for line in lines[tail_start:]:
        if is_stop_line(line):
            break
        kept.append(line)
    while kept and kept[-1] == "":
        kept.pop()
    return "error\n" + "\n".join(kept) + "\n"


def parse_tlc_counts(stdout):
    counts_match = SUMMARY_COUNTS.search(stdout)
    depth_match = SUMMARY_DEPTH.search(stdout)
    if counts_match is None or depth_match is None:
        raise RuntimeError(f"Missing TLC summary counts in output:\n{stdout}")
    return (
        int(counts_match.group(1)),
        int(counts_match.group(2)),
        int(depth_match.group(1)),
    )


def run_probe(jar, classes, work, helpers, probe, configuration):
    module = probe.stem
    probe_directory = work / "probes" / module
    shutil.rmtree(probe_directory, ignore_errors=True)
    probe_directory.mkdir(parents=True, exist_ok=True)
    for helper in helpers:
        shutil.copy(helper, probe_directory / helper.name)
    shutil.copy(probe, probe_directory / probe.name)
    shutil.copy(configuration, probe_directory / configuration.name)

    tlc_result = subprocess.run(
        [
            "java",
            "-cp",
            str(jar),
            "tlc2.TLC",
            "-nowarning",
            "-noGenerateSpecTE",
            "-cleanup",
            "-workers",
            "1",
            "-fp",
            "0",
            "-config",
            configuration.name,
            module,
        ],
        cwd=probe_directory,
        capture_output=True,
        text=True,
        check=False,
    )
    has_error = tlc_result.returncode != 0 or any(
        line.startswith("Error:")
        for line in (tlc_result.stdout + "\n" + tlc_result.stderr).splitlines()
    )
    if has_error:
        return extract_error(tlc_result.stdout, tlc_result.stderr)

    tlc_counts = parse_tlc_counts(tlc_result.stdout)
    flags = ["--model-values"] if has_model_values(configuration) else []
    dump_result = subprocess.run(
        ["java", "-cp", f"{jar}:{classes}", "StateDump", *flags, module],
        cwd=probe_directory,
        capture_output=True,
        text=True,
        check=True,
    )
    first_line = dump_result.stdout.splitlines()[0] if dump_result.stdout else ""
    header_match = HEADER_LINE.match(first_line)
    if header_match is None:
        raise RuntimeError(f"Unexpected StateDump header for {module}: {first_line!r}")
    dump_counts = tuple(int(group) for group in header_match.groups())
    if dump_counts != tlc_counts:
        raise RuntimeError(
            f"Count mismatch for {module}: TLC={tlc_counts} StateDump={dump_counts}"
        )
    return dump_result.stdout


def main():
    work = pathlib.Path(sys.argv[1]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    jar = fetch_jar(TLA_TOOLS, work / "tla2tools.jar")
    classes = compile_state_dump(jar, work)

    all_modules = sorted(PROBES.glob("*.tla"))
    helpers = [path for path in all_modules if not path.with_suffix(".cfg").exists()]
    probes = [path for path in all_modules if path.with_suffix(".cfg").exists()]

    happy_count = 0
    error_count = 0
    for probe in probes:
        configuration = probe.with_suffix(".cfg")
        output = run_probe(jar, classes, work, helpers, probe, configuration)
        probe.with_suffix(".out").write_text(output, encoding="utf-8")
        if output.startswith("error\n"):
            error_count += 1
        else:
            happy_count += 1
        print(probe.stem)
    print(f"total={len(probes)} happy={happy_count} error={error_count}")


if __name__ == "__main__":
    main()
