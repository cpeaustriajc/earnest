"""Inventory upstream configurations and compare bounded, isolated CLI runs."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
from pathlib import Path
import re
import runpy
import shutil
import signal
import subprocess
import sys
import tempfile


comparison = runpy.run_path(str(Path(__file__).with_name("compare.py")))


def constructors(models):
    entries = {}
    for source in sorted((models.parent / "test").rglob("*.java")):
        text = source.read_text(errors="replace")
        for match in re.finditer(r'\bsuper\(\s*"(\w+)"([^;]*?)\);', text):
            module, arguments = match.groups()
            strings = re.findall(r'"([^"]*)"', arguments)
            folder = strings[0].strip("/") if strings and not strings[0].startswith("-") else ""
            configuration = module
            if "-config" in strings:
                index = strings.index("-config")
                if index + 1 >= len(strings):
                    continue
                configuration = strings[index + 1].removesuffix(".cfg")
            status = re.search(r'ExitStatus\.(\w+)', arguments)
            flags = strings[next((index for index, token in enumerate(strings) if token.startswith("-")), len(strings)):]
            entries.setdefault((folder, configuration), []).append(
                (module, " ".join(flags), status[1] if status else "unspecified", source.stem)
            )
    return entries


def inventory(models):
    entries = constructors(models)
    for path in sorted(models.rglob("*.cfg")):
        name = path.stem
        flags = ["-workers", "1", "-noGenerateSpecTE", "-config", path.name]
        if path.parent == models and name in comparison["CASES"]:
            *flags, name = comparison["arguments"](name)
        candidates = [entry for entry in entries.get((str(path.parent.relative_to(models)) if path.parent != models else "", path.stem), [])
                      if (path.parent / (entry[0] + ".tla")).exists()]
        if not (path.parent / (name + ".tla")).exists():
            modules = {entry[0] for entry in candidates}
            if len(modules) == 1:
                name = modules.pop()
            elif modules:
                name = next((entry[0] for entry in candidates if entry[3] == path.stem + "Test"),
                            sorted(modules)[0])
            elif path.parent.name in ("BasicMultiTrace", "BenchmarkSpec", "TESpecTest"):
                name = path.parent.name
            elif path.parent.name == "TLCServerExitStatus":
                name = "ExitStatus"
            elif re.fullmatch(r"Github1521[A-L]", name):
                name = "Github1521Semantics"
            else:
                name = max((item.stem for item in path.parent.glob("*.tla")
                            if name.startswith(item.stem)), key=len, default="")
            if name and not (path.parent / (name + ".tla")).exists():
                name = ""
        dependencies = set()
        if name:
            source = path.parent / (name + ".tla")
            text = source.read_text(errors="replace")
            text = re.sub(r'\\\*[^\n]*|"(?:\\.|[^"\\])*"', " ", text)
            while "(*" in text:
                stripped = re.sub(r'\(\*(?:(?!\(\*|\*\)).)*\*\)', " ", text, flags=re.DOTALL)
                if stripped == text:
                    break
                text = stripped
            for match in re.finditer(r'(?m)^\s*EXTENDS\s+(\w+(?:\s*,\s*\w+)*)|\bINSTANCE\s+(\w+)', text):
                dependencies.update(re.findall(r'\w+', match[1] or match[2]))
        hints = sorted({f"{test} {module} {arguments} {status}" for module, arguments, status, test in candidates})
        if path.parent.name == "BasicMultiTrace":
            hints.append("SimulatorTest -simulate num=100 -depth 100 -deadlock (varies by test)")
        if name == "Github1521Semantics":
            hints.append("Github1521SemanticsTestCase -config " + path.name)
        yield path, name, flags, ",".join(sorted(dependencies)), " | ".join(hints)


def run(command, directory, timeout):
    with tempfile.TemporaryFile() as output:
        try:
            process = subprocess.run(["prlimit", "--core=0", "--fsize=16777216", "--", *command],
                                     cwd=directory, timeout=timeout, stdout=output, stderr=subprocess.STDOUT)
        except subprocess.TimeoutExpired:
            return "timeout", None
        output.seek(0)
        process.stdout = output.read().decode(errors="replace")
    diagnostic = re.search(r'(?m)^(?:Error: |Exception |.*panicked at |memory allocation ).*', process.stdout)
    summary = str(process.returncode)
    if diagnostic:
        summary += " " + diagnostic[0][:160]
    if process.returncode < 0:
        return signal.Signals(-process.returncode).name + " " + summary, None
    if process.returncode in (101, 255) or re.search(
        r'Incomplete:|StackOverflowError|OutOfMemoryError|java\.lang\.NullPointerException|stack overflow|Unsupported|not supported', process.stdout
    ):
        return summary, None
    return summary, comparison["outcome"](process)


def statistics(report):
    if report is None:
        return ""
    counts = ["/".join(triple) for triple in report["counts"]]
    depths = report["depth"]
    if not counts and not depths:
        return ""
    return ",".join(counts) + " depth " + (",".join(depths) or "unknown")


def check(options, entry):
    path, module, flags, dependencies, hints = entry
    row = [path.relative_to(options.models), module, " ".join(flags), dependencies, hints]
    if not module:
        return [*row, "", "", "", "", "unresolved"]
    results = []
    for command in (["java", "-XX:TieredStopAtLevel=1", "-Xmx512m", "-cp", options.jar.resolve(),
                     "tlc2.TLC", "-fp", "71"],
                    ["prlimit", "--as=1073741824", "--", options.binary.resolve(), "-fp", "71"]):
        with tempfile.TemporaryDirectory() as directory:
            for source in path.parent.iterdir():
                if source.suffix in (".tla", ".cfg") and source.is_file():
                    shutil.copyfile(source, Path(directory) / source.name)
            results.append(run([*command, *flags, module], directory, options.timeout))
    (reference, expected), (native, actual) = results
    if expected is None or actual is None:
        verdict = "incomplete"
    elif expected != actual:
        verdict = "different " + ",".join(sorted(key for key in expected.keys() | actual.keys()
                                                 if expected.get(key) != actual.get(key)))
    elif expected["success"] or expected["errors"] or expected.get("evaluation"):
        verdict = "CLI match"
    else:
        verdict = "unclassified"
    return [*row, reference, native, statistics(expected), statistics(actual), verdict]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--models", type=Path, required=True)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--jar", type=Path)
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--timeout", type=float, default=15)
    parser.add_argument("--inventory", action="store_true")
    parser.add_argument("--configuration", action="append", help="Relative path of a configuration to run")
    options = parser.parse_args()
    if not options.models.is_dir():
        parser.error("missing models directory")
    if not options.inventory and not (options.jar and options.jar.is_file() and
                                      options.binary and options.binary.is_file()):
        parser.error("provide --jar and --binary to run comparisons")
    if options.jobs < 1 or options.timeout <= 0:
        parser.error("jobs and timeout must be positive")
    entries = list(inventory(options.models))
    if options.configuration:
        selected = set(options.configuration)
        entries = [entry for entry in entries if str(entry[0].relative_to(options.models)) in selected]
        if len(entries) != len(selected):
            parser.error("unknown configuration")
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow(["configuration", "module", "flags", "imports", "constructor hints",
                     "java", "native", "java counts", "native counts", "comparison"])
    if options.inventory:
        for path, module, flags, dependencies, hints in entries:
            writer.writerow([path.relative_to(options.models), module, " ".join(flags), dependencies, hints,
                             "", "", "", "", "not run" if module else "unresolved"])
        return
    failed = False
    with ThreadPoolExecutor(options.jobs) as pool:
        for row in pool.map(lambda entry: check(options, entry), entries):
            writer.writerow(row)
            failed |= row[-1] != "CLI match"
            sys.stdout.flush()
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
