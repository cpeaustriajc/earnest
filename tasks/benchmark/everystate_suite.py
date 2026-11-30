"""Usage:
  python3 -I tasks/benchmark/everystate_suite.py measure <earnest> <everystate> <refs> <workers>[,...] <out.json>
  python3 -I tasks/benchmark/everystate_suite.py table <in.json>

Times earnest on hand ports of the models in everystate's BENCHMARK.md, and everystate on the TLA+ originals.
<refs> holds the tla-ts and Examples checkouts that everystate's scripts/fetch-refs.sh pins. Each pair must find
the same distinct states before it is timed; then each tool runs once unmeasured and ROUNDS times in turn.
Rows already in <out.json> from the same machine and versions are kept and not run again.
"""
import json
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.abspath(__file__))
PORTS = os.path.join(ROOT, "models", "everystate")
TLA_TS = os.path.join("tla-ts", "packages", "tla-ts", "benchmarks")
EXAMPLES = os.path.join("Examples", "specifications")
TEMPORAL = ("PROPERTY", "PROPERTIES")
CASES = [
    ("Commit", "commit", os.path.join(TLA_TS, "commit"), "Commit", "Commit", ()),
    ("Philosophers", "philosophers", os.path.join(TLA_TS, "philosophers"), "Philosophers", "Philosophers", ()),
    ("Queue", "queue", os.path.join(TLA_TS, "queue"), "Queue", "Queue", ()),
    ("TCommit", "transaction_commit", os.path.join(EXAMPLES, "transaction_commit"), "TCommit", "TCommit", ()),
    ("ACP_SB_TLC", "acp_sb", os.path.join(EXAMPLES, "acp"), "ACP_SB_TLC", "ACP_SB_TLC", ()),
    ("StaleShrinkV6Wait2x", "stale_shrink", os.path.join(EXAMPLES, "StaleViewShrink"), "StaleShrinkV6Wait2x",
     "StaleShrink", ()),
    ("Barriers", "barriers", os.path.join(EXAMPLES, "barriers"), "Barriers", "Barriers", TEMPORAL),
    ("SimpleRegular", "simple_regular", os.path.join(EXAMPLES, "TeachingConcurrency"), "SimpleRegular",
     "SimpleRegular", ()),
    ("Paxos", "paxos", os.path.join(EXAMPLES, "SimplifiedFastPaxos"), "Paxos", "Paxos", ("SYMMETRY", *TEMPORAL)),
    ("VoteProof", "vote_proof", os.path.join(EXAMPLES, "byzpaxos"), "VoteProof", "VoteProof", TEMPORAL),
    ("MCNanoMedium", "mc_nano", os.path.join(EXAMPLES, "NanoBlockchain"), "MCNanoMedium", "MCNano", ("VIEW",)),
    ("MCLamportMutex", "lamport_mutex", os.path.join(EXAMPLES, "lamport_mutex"), "MCLamportMutex",
     "MCLamportMutex", ()),
    ("MCbtree", "btree", os.path.join(EXAMPLES, "btree"), "MCbtree", "MCbtree", ()),
    ("GameOfLife", "game_of_life", os.path.join(EXAMPLES, "GameOfLife"), "GameOfLife", "GameOfLife", ()),
]
ROUNDS = 3
STATE_LIMIT = "20000000"
BYTES_PER_MAXRSS_UNIT = 1 if platform.system() == "Darwin" else 1024
TOOLS = ("everystate", "earnest")


def timed(argv, cwd=None):
    start = time.perf_counter()
    with tempfile.TemporaryFile("w+") as out:
        child = subprocess.Popen(argv, cwd=cwd, stdout=out, stderr=subprocess.STDOUT, text=True)
        _, status, usage = os.wait4(child.pid, 0)
        wall = time.perf_counter() - start
        out.seek(0)
        text = out.read()
    return wall, usage.ru_maxrss * BYTES_PER_MAXRSS_UNIT / 1048576, os.waitstatus_to_exitcode(status), text


def without_lines(folder, config, keywords, scratch):
    if not keywords:
        return folder, f"{config}.cfg"
    kept = []
    dropping = False
    with open(os.path.join(folder, f"{config}.cfg")) as file:
        for line in file:
            if line[:1].isalpha():
                dropping = any(line.startswith(k) for k in keywords)
            if not dropping:
                kept.append(line)
    name = f"{config}_without_{'_'.join(k.lower() for k in keywords)}.cfg"
    copy = os.path.join(scratch, name)
    with open(copy, "w") as file:
        file.writelines(kept)
    return folder, copy


def everystate_run(binary, folder, config, module, workers):
    wall, memory, code, text = timed([binary, "-json", "-workers", str(workers), "-config", config, f"{module}.tla"],
                                     cwd=folder)
    found = json.loads(text.strip().splitlines()[-1])
    if code != 0 or found.get("status") != "ok":
        raise SystemExit(f"everystate on {module} exited with {code}:\n{text[-2000:]}")
    return wall, memory, found["distinct"]


def earnest_run(binary, port, workers):
    wall, memory, code, text = timed([binary, "verify", "--no-cache", "--json", "--jobs", str(workers),
                                      "--max-states", STATE_LIMIT, os.path.join(PORTS, f"{port}.rs")])
    if code != 0:
        raise SystemExit(f"earnest on {port} exited with {code}:\n{text[-2000:]}")
    found = json.loads(text)["models"][0]
    if found["status"] != "pass":
        raise SystemExit(f"earnest: {port} is {found['status']}")
    return wall, memory, found["states"]


def first_line(argv):
    done = subprocess.run(argv, capture_output=True, text=True)
    return (done.stdout or done.stderr).strip().splitlines()[0]


def machine():
    system = platform.system()
    if system == "Darwin":
        processor = first_line(["sysctl", "-n", "machdep.cpu.brand_string"])
        memory = int(first_line(["sysctl", "-n", "hw.memsize"])) // 2**30
    else:
        with open("/proc/meminfo") as file:
            memory = int(file.readline().split()[1]) // 2**20
        with open("/proc/cpuinfo") as file:
            names = [line.split(":", 1)[1].strip() for line in file if line.startswith("model name")]
        processor = names[0] if names else platform.processor()
    return {"processor": processor, "cores": os.cpu_count(), "memory_gib": memory, "system": system,
            "kernel": platform.release(), "architecture": platform.machine()}


def measure(earnest, everystate, refs, workers_list, out):
    earnest, everystate, refs = (os.path.abspath(p) for p in (earnest, everystate, refs))
    scratch = tempfile.mkdtemp(prefix="everystate-suite-")
    result = {"machine": machine(), "earnest": first_line([earnest, "--version"]),
              "everystate": first_line([everystate, "-version"]), "rounds": ROUNDS, "cases": []}
    if os.path.exists(out):
        with open(out) as file:
            earlier = json.load(file)
        if all(earlier[key] == result[key] for key in ("machine", "earnest", "everystate", "rounds")):
            result["cases"] = earlier["cases"]
    done = {(case["model"], case["workers"]) for case in result["cases"]}
    for name, port, folder, config, module, dropped in CASES:
        folder, config_path = without_lines(os.path.join(refs, folder), config, dropped, scratch)
        for workers in (w for w in workers_list if (name, w) not in done):
            runners = {"everystate": lambda w=workers: everystate_run(everystate, folder, config_path, module, w),
                       "earnest": lambda w=workers: earnest_run(earnest, port, w)}
            counts = {tool: runners[tool]()[2] for tool in TOOLS}
            if len(set(counts.values())) != 1:
                raise SystemExit(f"distinct states differ on {name} with {workers} workers: {counts}")
            walls = {tool: [] for tool in TOOLS}
            peaks = {tool: [] for tool in TOOLS}
            for round_index in range(ROUNDS):
                for tool in TOOLS if round_index % 2 == 0 else TOOLS[::-1]:
                    wall, memory, states = runners[tool]()
                    if states != counts[tool]:
                        raise SystemExit(f"{tool} found {states} states on {name}, then {counts[tool]}")
                    walls[tool].append(wall)
                    peaks[tool].append(memory)
            case = {"model": name, "workers": workers, "states": counts["earnest"], "dropped": list(dropped)}
            for tool in TOOLS:
                case[tool] = {"seconds": [round(w, 4) for w in walls[tool]],
                              "median_seconds": round(statistics.median(walls[tool]), 4),
                              "peak_mib": round(max(peaks[tool]), 1)}
            print(json.dumps(case), flush=True)
            result["cases"].append(case)
            with open(out, "w") as file:
                json.dump(result, file, indent=2)
                file.write("\n")


def table(source):
    with open(source) as file:
        result = json.load(file)
    print(f"{result['earnest']} and {result['everystate']}, median of {result['rounds']}, "
          f"{result['machine']['processor']}, {result['machine']['cores']} cores")
    print()
    print("| model | workers | distinct | everystate s | earnest s | ratio | MiB everystate / earnest |")
    print("|---|---:|---:|---:|---:|---:|---:|")
    for case in result["cases"]:
        slow, fast = case["everystate"], case["earnest"]
        note = f" (no {', '.join(case['dropped'])})" if case["dropped"] else ""
        print(f"| {case['model']}{note} | {case['workers']} | {case['states']:,} | {slow['median_seconds']:.3f} | "
              f"{fast['median_seconds']:.3f} | {slow['median_seconds'] / fast['median_seconds']:.1f}x | "
              f"{slow['peak_mib']:.0f} / {fast['peak_mib']:.0f} |")


if __name__ == "__main__":
    if len(sys.argv) == 7 and sys.argv[1] == "measure":
        measure(sys.argv[2], sys.argv[3], sys.argv[4], [int(w) for w in sys.argv[5].split(",")], sys.argv[6])
    elif len(sys.argv) == 3 and sys.argv[1] == "table":
        table(sys.argv[2])
    else:
        raise SystemExit(__doc__)
