"""Record what TLC prints for each probe module in crates/earnest_tla_evaluator/tests/assumptions.

    python3 -I tasks/tla/assumptions.py <workdir>

Writes <Module>.out beside each <Module>.tla: the lines TLC prints while it checks the
assumptions. Needs Java.
"""

import pathlib
import shutil
import subprocess
import sys
import urllib.request

TLA_TOOLS = "https://github.com/tlaplus/tlaplus/releases/download/v1.8.0/tla2tools.jar"
CACHED_JAR = pathlib.Path("/tmp/tla-probe/tla2tools.jar")
PROBES = pathlib.Path(__file__).resolve().parents[2] / "crates/earnest_tla_evaluator/tests/assumptions"
ENDINGS = ("Computing initial states", "Finished in", "Starting...", "Semantic processing")


def fetch(url, path):
    if path.exists():
        return path
    if CACHED_JAR.exists():
        shutil.copy(CACHED_JAR, path)
        return path
    urllib.request.urlretrieve(url, path)
    return path


def answer(jar, work, module):
    result = subprocess.run(
        ["java", "-cp", str(jar), "tlc2.TLC", "-nowarning", "-config", f"{module}.cfg", module],
        cwd=work,
        capture_output=True,
        text=True,
        check=False,
    )
    lines = result.stdout.split("\n")
    start = next(i for i, line in enumerate(lines) if line.startswith("Starting..."))
    kept = []
    for line in lines[start + 1 :]:
        if line.startswith(ENDINGS):
            break
        kept.append(line)
    while kept and kept[-1] == "":
        kept.pop()
    return "".join(line + "\n" for line in kept)


def main():
    work = pathlib.Path(sys.argv[1])
    work.mkdir(parents=True, exist_ok=True)
    jar = fetch(TLA_TOOLS, work / "tla2tools.jar")
    probes = sorted(PROBES.glob("*.tla"))
    for probe in probes:
        shutil.copy(probe, work / probe.name)
    for probe in probes:
        module = probe.stem
        configuration = probe.with_suffix(".cfg")
        if configuration.exists():
            shutil.copy(configuration, work / configuration.name)
        else:
            (work / f"{module}.cfg").write_text("")
        probe.with_suffix(".out").write_text(answer(jar, work, module))
        print(module)


if __name__ == "__main__":
    main()
