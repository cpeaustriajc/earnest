"""Usage:
  python3 -I tasks/benchmark/everystate.py measure <earnest> <earnest-before> <everystate> <workers>[,...] <out.json> [<tla2tools.jar>]
  python3 -I tasks/benchmark/everystate.py chart <in.json> <out.svg>

Exports each model with <earnest> tla, checks that every tool finds the same distinct states, then times
each tool with one unmeasured run and alternating rounds. TLC, when its jar is given, runs on bakery only.
"""
import json
import math
import os
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.abspath(__file__))
MODELS = [("grid_1k", "Grid1k"), ("grid_100k", "Grid100k"), ("grid_1m", "Grid1m"), ("grid_10m", "Grid10m"),
          ("ledger", "Ledger"), ("wide", "Wide"), ("narrow_levels", "NarrowLevels"), ("bakery", "Bakery")]
GRIDS = ("grid_1k", "grid_100k", "grid_1m", "grid_10m")
OTHERS = ("ledger", "wide", "narrow_levels", "bakery")
ROUNDS = {"grid_10m": 3}
DEFAULT_ROUNDS = 5
STATE_LIMIT = "20000000"
GNU_TIME = "/usr/bin/time"
JAVA_ENVIRONMENT_DROPPED = ("JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS")
TOOLS = ("everystate", "earnest_before", "earnest")


def timed(argv, cwd=None):
    environment = {key: value for key, value in os.environ.items() if key not in JAVA_ENVIRONMENT_DROPPED}
    with tempfile.NamedTemporaryFile("r") as peak:
        start = time.perf_counter()
        done = subprocess.run([GNU_TIME, "--format", "%M", "--output", peak.name, *argv], cwd=cwd,
                              env=environment, capture_output=True, text=True)
        wall = time.perf_counter() - start
        memory = int(peak.read().split()[-1]) / 1024
    return wall, memory, done


def earnest_run(binary, model, workers):
    argv = [binary, "verify", "--no-cache", "--json", "--jobs", str(workers), "--max-states", STATE_LIMIT,
            os.path.join(ROOT, "models", f"{model}.rs")]
    wall, memory, done = timed(argv)
    if done.returncode != 0:
        raise SystemExit(f"{binary} on {model} exited with {done.returncode}:\n{done.stdout[-2000:]}{done.stderr[-2000:]}")
    found = json.loads(done.stdout)["models"][0]
    if found["status"] != "pass":
        raise SystemExit(f"{binary}: {model} is {found['status']}")
    return wall, memory, found["states"]


def everystate_run(binary, folder, module, workers):
    argv = [binary, "-json", "-workers", str(workers), "-config", f"{module}.cfg", f"{module}.tla"]
    wall, memory, done = timed(argv, cwd=folder)
    found = json.loads(done.stdout.strip().splitlines()[-1])
    if done.returncode != 0 or found.get("status") != "ok":
        raise SystemExit(f"everystate on {module} exited with {done.returncode}:\n{done.stdout[-2000:]}")
    return wall, memory, found["distinct"]


def tlc_run(jar, folder, module, workers):
    with tempfile.TemporaryDirectory() as meta:
        argv = ["java", "-cp", jar, "tlc2.TLC", "-workers", str(workers), "-metadir", meta,
                "-config", f"{module}.cfg", f"{module}.tla"]
        wall, memory, done = timed(argv, cwd=folder)
    if "No error has been found" not in done.stdout:
        raise SystemExit(f"TLC found an error in {module}:\n{done.stdout[-2000:]}")
    return wall, memory, int(re.findall(r"([\d,]+) distinct states found", done.stdout)[-1].replace(",", ""))


def first_line(argv, cwd=None):
    done = subprocess.run(argv, cwd=cwd, capture_output=True, text=True)
    return (done.stdout or done.stderr).strip().splitlines()[0]


def machine():
    lscpu = subprocess.run(["lscpu"], capture_output=True, text=True).stdout
    fields = dict(line.split(":", 1) for line in lscpu.splitlines() if ":" in line)
    memory = subprocess.run(["free", "-g"], capture_output=True, text=True).stdout.splitlines()[1].split()[1]
    return {"processor": fields.get("Model name", platform.processor()).strip(),
            "cores": int(subprocess.run(["nproc"], capture_output=True, text=True).stdout),
            "hypervisor": fields.get("Hypervisor vendor", "none").strip(),
            "memory_gib": int(memory), "kernel": platform.release(), "system": platform.system(),
            "architecture": platform.machine()}


def measure(earnest, before, everystate, workers_list, out, jar=None):
    earnest, before, everystate = (os.path.abspath(p) for p in (earnest, before, everystate))
    folder = tempfile.mkdtemp(prefix="everystate-")
    for model, _ in MODELS:
        subprocess.run([earnest, "tla", "--out", folder, os.path.join(ROOT, "models", f"{model}.rs")], check=True,
                       capture_output=True)
    everystate_root = os.path.dirname(os.path.dirname(os.path.dirname(everystate)))
    result = {"machine": machine(),
              "earnest": first_line([earnest, "--version"]),
              "earnest_before": first_line([before, "--version"]) + " (commit 1b6a2f2c, before PR 15)",
              "everystate": first_line([everystate, "-h"]).split(" - ")[0] + " (commit "
              + first_line(["git", "rev-parse", "--short=8", "HEAD"], cwd=everystate_root) + ")",
              "runs": [], "cases": []}
    if jar:
        result["tlc"] = first_line(["java", "-cp", os.path.abspath(jar), "tlc2.TLC", "-help"]).strip()
    for model, module in MODELS:
        for workers in workers_list:
            runners = {"everystate": lambda w=workers, m=module: everystate_run(everystate, folder, m, w),
                       "earnest_before": lambda w=workers, m=model: earnest_run(before, m, w),
                       "earnest": lambda w=workers, m=model: earnest_run(earnest, m, w)}
            if jar and model == "bakery":
                runners["tlc"] = lambda w=workers, m=module: tlc_run(os.path.abspath(jar), folder, m, w)
            names = list(runners)
            counts = {name: runners[name]()[2] for name in names}
            print(model, workers, counts, flush=True)
            if len(set(counts.values())) != 1:
                raise SystemExit(f"distinct states differ on {model} with {workers} workers: {counts}")
            walls = {name: [] for name in names}
            peaks = {name: [] for name in names}
            for round_index in range(ROUNDS.get(model, DEFAULT_ROUNDS)):
                order = names if round_index % 2 == 0 else names[::-1]
                for name in order:
                    wall, memory, states = runners[name]()
                    if states != counts[name]:
                        raise SystemExit(f"{name} found {states} states on {model}, then {counts[name]}")
                    result["runs"].append({"model": model, "workers": workers, "tool": name, "round": round_index,
                                           "seconds": round(wall, 4), "peak_mib": round(memory, 1),
                                           "states": states})
                    walls[name].append(wall)
                    peaks[name].append(memory)
            case = {"model": model, "workers": workers, "states": counts["earnest"],
                    "rounds": ROUNDS.get(model, DEFAULT_ROUNDS)}
            for name in names:
                case[name] = {"median_seconds": round(statistics.median(walls[name]), 4),
                              "peak_mib": round(max(peaks[name]), 1)}
            print(json.dumps(case), flush=True)
            result["cases"].append(case)
            with open(out, "w") as file:
                json.dump(result, file, indent=2)
                file.write("\n")


STYLE = """
    :root {
      color-scheme: light dark;
      --ink: #0a0a0a;
      --muted: #737373;
      --hairline: rgba(115, 115, 115, 0.22);
      --axis: rgba(115, 115, 115, 0.45);
      --earnest: #0a0a0a;
      --before: #a3a3a3;
      --everystate: #dc2626;
    }
    @media (prefers-color-scheme: dark) {
      :root {
        --ink: #f0f6fc;
        --muted: #8b949e;
        --hairline: rgba(240, 246, 252, 0.14);
        --axis: rgba(240, 246, 252, 0.38);
        --earnest: #f0f6fc;
        --before: #6e7681;
        --everystate: #f87171;
      }
    }
    text { font-family: ui-sans-serif, system-ui, -apple-system, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif; }
    .title { fill: var(--ink); font-size: 14px; font-weight: 600; }
    .heading { fill: var(--ink); font-size: 18px; font-weight: 600; }
    .note { fill: var(--muted); font-size: 11px; }
    .tick { fill: var(--muted); font-size: 11px; }
    .grid { stroke: var(--hairline); stroke-width: 1; }
    .axis { stroke: var(--axis); stroke-width: 1; }
    .line-earnest { stroke: var(--earnest); stroke-width: 2; fill: none; }
    .line-before { stroke: var(--before); stroke-width: 2; fill: none; stroke-dasharray: 5 3; }
    .line-everystate { stroke: var(--everystate); stroke-width: 2; fill: none; }
    .dot-earnest, .bar-earnest { fill: var(--earnest); }
    .dot-before, .bar-before { fill: var(--before); }
    .dot-everystate, .bar-everystate { fill: var(--everystate); }
    .label-earnest { fill: var(--earnest); font-size: 11px; font-weight: 600; }
    .label-before { fill: var(--before); font-size: 11px; font-weight: 600; }
    .label-everystate { fill: var(--everystate); font-size: 11px; font-weight: 600; }
"""
STYLES = (("everystate", "everystate"), ("earnest_before", "before"), ("earnest", "earnest"))
NAMES = {"everystate": "everystate", "earnest_before": "earnest before PR 15", "earnest": "earnest now"}
END_LABEL_GAP = 13
PANEL_TOP = 96
PANEL_HEIGHT = 224


def states_label(states):
    if states >= 1_000_000:
        return f"{states / 1_000_000:.3g}M"
    if states >= 1_000:
        return f"{states / 1_000:.3g}k"
    return str(states)


def seconds_label(seconds):
    if seconds < 1:
        return f"{seconds * 1000:.0f} ms"
    if seconds < 10:
        return f"{seconds:.2f} s"
    return f"{seconds:.1f} s"


def mib_label(mib):
    return f"{mib / 1024:.2f} GiB" if mib >= 1024 else f"{mib:.0f} MiB"


TIME_TICKS = [(0.001, "1 ms"), (0.01, "10 ms"), (0.1, "100 ms"), (1, "1 s"), (10, "10 s"), (100, "100 s"),
              (1000, "1,000 s")]
MEMORY_TICKS = [(1, "1 MiB"), (4, "4 MiB"), (16, "16 MiB"), (64, "64 MiB"), (256, "256 MiB"), (1024, "1 GiB"),
                (4096, "4 GiB"), (16384, "16 GiB")]


def axis_ticks(ticks, values):
    high = next(v for v, _ in ticks if v >= max(values))
    low = max(v for v, _ in ticks if v <= min(values))
    return [t for t in ticks if low <= t[0] <= high]


def log_scale(ticks, top, height):
    low, high = math.log10(ticks[0][0]), math.log10(ticks[-1][0])
    return lambda value: top + height - height * (math.log10(value) - low) / (high - low)


def y_axis(parts, ticks, py, left, right):
    for value, text in ticks:
        y = py(value)
        parts.append(f'  <line x1="{left}" y1="{y:.1f}" x2="{right}" y2="{y:.1f}" class="grid"/>')
        parts.append(f'  <text x="{left - 8}" y="{y + 4:.1f}" class="tick" text-anchor="end">{text}</text>')


def trajectory(x0, title, note, states, values, ticks, label):
    top, height = PANEL_TOP, PANEL_HEIGHT
    left, right, bottom = x0 + 56, x0 + 300, top + height
    fewest, most = math.log10(states[0]), math.log10(states[-1])
    py = log_scale(ticks, top, height)

    def px(count):
        return left + (right - left) * (math.log10(count) - fewest) / (most - fewest)

    parts = [f'  <text x="{x0}" y="{top - 30}" class="title">{title}</text>',
             f'  <text x="{x0}" y="{top - 14}" class="note">{note}</text>']
    y_axis(parts, ticks, py, left, right)
    parts.append(f'  <line x1="{left}" y1="{bottom}" x2="{right}" y2="{bottom}" class="axis"/>')
    for count in states:
        parts.append(f'  <text x="{px(count):.1f}" y="{bottom + 18}" class="tick" text-anchor="middle">'
                     f'{states_label(count)}</text>')
    parts.append(f'  <text x="{(left + right) / 2:.1f}" y="{bottom + 36}" class="note" text-anchor="middle">'
                 'grid models: distinct states, log scale</text>')
    ends = []
    for tool, style in STYLES:
        points = [(px(c), py(v)) for c, v in zip(states, values[tool])]
        path = " ".join(f"{'M' if i == 0 else 'L'} {x:.1f} {y:.1f}" for i, (x, y) in enumerate(points))
        parts.append(f'  <path d="{path}" class="line-{style}"/>')
        for x, y in points:
            parts.append(f'  <circle cx="{x:.1f}" cy="{y:.1f}" r="3.5" class="dot-{style}"/>')
        ends.append([points[-1][1] + 4, points[-1][0] + 8, style, label(values[tool][-1])])
    ends.sort()
    for index in range(1, len(ends)):
        ends[index][0] = max(ends[index][0], ends[index - 1][0] + END_LABEL_GAP)
    for y, x, style, text in ends:
        parts.append(f'  <text x="{x:.1f}" y="{y:.1f}" class="label-{style}">{text}</text>')
    return parts


def bars(x0, title, note, cases, key, ticks, label):
    top, height = PANEL_TOP, PANEL_HEIGHT
    left, right, bottom = x0 + 56, x0 + 340, top + height
    py = log_scale(ticks, top, height)
    parts = [f'  <text x="{x0}" y="{top - 30}" class="title">{title}</text>',
             f'  <text x="{x0}" y="{top - 14}" class="note">{note}</text>']
    y_axis(parts, ticks, py, left, right)
    parts.append(f'  <line x1="{left}" y1="{bottom}" x2="{right}" y2="{bottom}" class="axis"/>')
    slot = (right - left) / len(cases)
    width = 16
    for index, case in enumerate(cases):
        middle = left + slot * (index + 0.5)
        for offset, (tool, style) in zip((-1, 0, 1), STYLES):
            value = case[tool][key]
            x = middle + offset * (width + 2) - width / 2
            y = py(value)
            parts.append(f'  <rect x="{x:.1f}" y="{y:.1f}" width="{width}" height="{bottom - y:.1f}" '
                         f'class="bar-{style}"/>')
        slowest = max(case[t][key] for t, _ in STYLES)
        parts.append(f'  <text x="{middle:.1f}" y="{py(slowest) - 6:.1f}" class="tick" text-anchor="middle">'
                     f'{label(case["everystate"][key])} / {label(case["earnest"][key])}</text>')
        name = case["model"].replace("_", " ")
        parts.append(f'  <text x="{middle:.1f}" y="{bottom + 18}" class="tick" text-anchor="middle">{name}</text>')
        parts.append(f'  <text x="{middle:.1f}" y="{bottom + 32}" class="note" text-anchor="middle">'
                     f'{states_label(case["states"])}</text>')
    return parts


def chart(source, out):
    with open(source) as file:
        result = json.load(file)
    workers = max(case["workers"] for case in result["cases"])
    cases = {c["model"]: c for c in result["cases"] if c["workers"] == workers}
    grids = [cases[m] for m in GRIDS]
    others = [cases[m] for m in OTHERS]
    states = [c["states"] for c in grids]
    times = {t: [c[t]["median_seconds"] for c in grids] for t, _ in STYLES}
    memory = {t: [c[t]["peak_mib"] for c in grids] for t, _ in STYLES}
    all_times = [c[t]["median_seconds"] for c in grids + others for t, _ in STYLES]
    all_memory = [c[t]["peak_mib"] for c in grids + others for t, _ in STYLES]
    time_ticks = axis_ticks(TIME_TICKS, all_times)
    memory_ticks = axis_ticks(MEMORY_TICKS, all_memory)
    machine = result["machine"]
    summary = (f"earnest and everystate, wall time and peak memory, {workers} workers. Lower is better. "
               + "; ".join(f"{c['model']} ({c['states']} states): everystate {seconds_label(c['everystate']['median_seconds'])}, "
                           f"earnest before PR 15 {seconds_label(c['earnest_before']['median_seconds'])}, "
                           f"earnest now {seconds_label(c['earnest']['median_seconds'])}; memory everystate "
                           f"{mib_label(c['everystate']['peak_mib'])}, earnest now {mib_label(c['earnest']['peak_mib'])}"
                           for c in grids + others) + ".")
    width, height = 1400, 760
    parts = [f'<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" fill="none" '
             f'xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{summary}">', f"  <style>{STYLE}  </style>",
             '  <rect width="100%" height="100%" fill="Canvas"/>',
             '  <text x="24" y="36" class="heading">earnest and everystate: time and memory to check every state</text>']
    parts += trajectory(24, "Wall time, grid models", f"median, {workers} workers, log scale", states, times,
                        time_ticks, seconds_label)
    parts += trajectory(384, "Peak memory, grid models", "largest resident set of any run, log scale", states,
                        memory, memory_ticks, mib_label)
    shift = PANEL_HEIGHT + 150
    lower = []
    lower += bars(24, "Wall time, other models", f"median, {workers} workers; labels: everystate / earnest now",
                  others, "median_seconds", time_ticks, seconds_label)
    lower += bars(444, "Peak memory, other models", "labels: everystate / earnest now", others, "peak_mib",
                  memory_ticks, mib_label)
    parts += [f'  <g transform="translate(0 {shift})">', *lower, "  </g>"]
    x = 830
    y = 120
    for tool, style in STYLES[::-1]:
        parts += [f'  <line x1="{x}" y1="{y}" x2="{x + 18}" y2="{y}" class="line-{style}"/>',
                  f'  <text x="{x + 26}" y="{y + 4}" class="label-{style}">{NAMES[tool]}</text>']
        y += 20
    parts += [f'  <text x="{x}" y="{y + 10}" class="note">Same distinct states for every tool on every model.</text>',
              f'  <text x="{x}" y="{y + 26}" class="note">Lower is better.</text>']
    foot = height - 34
    parts += [f'  <text x="24" y="{foot}" class="note">{machine["processor"]}, {machine["cores"]} vCPUs, '
              f'{machine["memory_gib"]} GiB, {machine["system"]} {machine["architecture"]} ({machine["hypervisor"]} VM). '
              f'Median of {DEFAULT_ROUNDS} alternating rounds (3 for grid 10m) after one unmeasured run.</text>',
              f'  <text x="24" y="{foot + 16}" class="note">{result["everystate"]}; {result["earnest_before"]}; '
              f'{result["earnest"]}. Models exported with earnest tla.</text>', "</svg>"]
    with open(out, "w") as file:
        file.write("\n".join(parts) + "\n")


if __name__ == "__main__":
    if sys.argv[1] == "measure":
        measure(sys.argv[2], sys.argv[3], sys.argv[4], [int(w) for w in sys.argv[5].split(",")], sys.argv[6],
                *sys.argv[7:8])
    elif sys.argv[1] == "chart":
        chart(sys.argv[2], sys.argv[3])
    else:
        raise SystemExit(__doc__)
