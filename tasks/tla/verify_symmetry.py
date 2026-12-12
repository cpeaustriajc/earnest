"""Compare recurrence with and without symmetry against the models' fairness obligations."""

import argparse
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import tempfile

outcome = runpy.run_path(str(Path(__file__).with_name("compare.py")))["outcome"]


def verify(options, path, sizes):
    commands = {
        "java": ["java", "-Xmx512m", "-cp", options.jar.resolve(), "tlc2.TLC", "-fp", "71"],
        "native": [options.binary.resolve(), "-fp", "71"],
    }
    with tempfile.TemporaryDirectory() as directory:
        for module in path.parent.glob("*.tla"):
            shutil.copyfile(module, Path(directory) / module.name)
        config = path.with_suffix(".cfg").read_text()
        concrete, count = re.subn(r"(?m)^SYMMETRY[ \t]+\w+[ \t]*$", "", config)
        if count != 1:
            raise ValueError(f"Expected a single symmetry directive in {path}")
        for label, text in [("concrete", concrete), ("reduced", config)]:
            (Path(directory) / path.with_suffix(".cfg").name).write_text(text)
            for checker, command in commands.items():
                try:
                    result = subprocess.run(
                        [*command, "-workers", "1", "-noGenerateSpecTE", path.name],
                        cwd=directory, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                        text=True, timeout=options.timeout,
                    )
                except subprocess.TimeoutExpired:
                    print(path, label, checker, "timeout")
                    return False
                report = outcome(result)
                print(path.name, label, checker, report["exit"], report["counts"], flush=True)
                if len(report["counts"]) != 1:
                    return False
                generated, distinct, remaining = map(int, report["counts"][0])
                reduced = label == "reduced"
                reference_reduction = checker == "java" and reduced
                expected = sizes[reduced]
                if reference_reduction and options.invalid_reduction:
                    expected = 2
                if distinct != expected or remaining or generated < distinct:
                    return False
                if report["exit"] == 13 and any(
                    error.startswith("Temporal property ") for error in report["errors"]
                ):
                    if options.invalid_reduction:
                        if (re.findall(r"^x = (.+)$", result.stdout, re.MULTILINE) != ["b", "1"]
                                or not re.search(r"^Back to state 1\b", result.stdout, re.MULTILINE)):
                            return False
                    elif not reference_reduction:
                        return False
                elif report["exit"] != 0 or not report["success"]:
                    return False
                elif options.invalid_reduction and not reference_reduction:
                    return False
                if reference_reduction and (report["exit"] == 13) != options.invalid_reduction:
                    print(path.name, "Java symmetry divergence", flush=True)
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jar", required=True, type=Path)
    parser.add_argument("--models", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--timeout", type=float, default=45)
    parser.add_argument("--invalid-reduction", action="store_true",
                        help="Check the two asymmetric specifications with an invalid symmetry declaration")
    options = parser.parse_args()
    paths = [Path(__file__).resolve().parent / "divergences" / "FairPair"]
    paths.extend(options.models / "symmetry" / name for name in
                 ["April22MC", "April29dMC", "May09dMC", "NQ/MC"])
    sizes = [(2, 1), (2, 1), (4, 2), (12, 6), (631, 363)]
    if options.invalid_reduction:
        paths = [paths[0].with_name("Chosen"), options.models / "symmetry" / "UnsymmetricMCB"]
        sizes = [(4, 3), (4, 3)]
    passed = sum(verify(options, path, counts) for path, counts in zip(paths, sizes, strict=True))
    print(f"{passed}/{len(paths)} met independent expectations")
    return int(passed != len(paths))


if __name__ == "__main__":
    raise SystemExit(main())
