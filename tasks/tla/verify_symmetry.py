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
        "native": [options.binary.resolve()],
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
                if distinct != sizes[label == "reduced"] or remaining or generated < distinct:
                    return False
                if checker == "java" and label == "reduced":
                    if report["exit"] == 13 and any(
                        error.startswith("Temporal property ") for error in report["errors"]
                    ):
                        print(path.name, "Java symmetry divergence", flush=True)
                        continue
                if report["exit"] != 0 or not report["success"] or not report["counts"]:
                    return False
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jar", required=True, type=Path)
    parser.add_argument("--models", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--timeout", type=float, default=45)
    options = parser.parse_args()
    paths = [Path(__file__).resolve().parent / "divergences" / "FairPair"]
    paths.extend(options.models / "symmetry" / name for name in
                 ["April22MC", "April29dMC", "May09dMC", "NQ/MC"])
    sizes = [(2, 1), (2, 1), (4, 2), (12, 6), (631, 363)]
    passed = sum(verify(options, path, counts) for path, counts in zip(paths, sizes, strict=True))
    print(f"{passed}/{len(paths)} met independent expectations")
    return int(passed != len(paths))


if __name__ == "__main__":
    raise SystemExit(main())
