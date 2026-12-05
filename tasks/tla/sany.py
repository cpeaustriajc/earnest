"""Record what SANY, the parser inside TLC, says of every module of tlaplus/Examples and of
broken copies of them, so that earnest's TLA+ parser can be compared with it.

    python3 -I tasks/tla/sany.py <workdir>

The work folder gets TLC's jar, the pinned checkouts and the broken copies, and `sany.tsv`: one
line for each file, a tab, and its path: `OK` when SANY reads it, `FAIL` when SANY can't parse
it, `SEMANTIC` when SANY parses it and then refuses it, and `SKIP` when SANY crashes or a module
it imports is missing. Then

    EARNEST_TLA_SANY=<workdir>/sany.tsv cargo test -p earnest_tla_syntax --test sany -- --ignored

fails on every file that earnest's parser reads differently. Needs Java, git and 4 cores.
"""

import concurrent.futures
import hashlib
import pathlib
import random
import re
import subprocess
import sys
import urllib.request
import zipfile

TLA_TOOLS = "https://github.com/tlaplus/tlaplus/releases/download/v1.8.0/tla2tools.jar"
EXAMPLES = ("https://github.com/tlaplus/Examples.git", "efba04f0a2b0bafea3959d7564c0a3d4019b1cea")
TLAPM = ("https://github.com/tlaplus/tlapm.git", "945cbf9e7f22e4f0cd5b074f82cc21fc819b9ff7")
COMMUNITY = (
    "https://github.com/tlaplus/CommunityModules/releases/download/202612012002/"
    "CommunityModules-deps.jar"
)
SEED = 11
COPIES_PER_FILE = 3
EDITS = [
    ("/\\", "\\/"),
    ("\\/", "/\\"),
    (")", ""),
    ("(", ""),
    ("]", ""),
    ("[", ""),
    ("}", ""),
    ("{", ""),
    (">>", ""),
    ("<<", ""),
    ("==", "="),
    ("==", "==="),
    (",", ""),
    (":", ""),
    (" = ", " = 1 = "),
    (" \\in ", " \\in 1 = "),
    (" => ", " <=> "),
    (" => ", " => 1 <=> "),
    (" /\\ ", " \\/ "),
    ("/\\ ", "/\\ /\\ "),
    (" + ", " + * "),
    (" # ", " # # "),
    ("THEN", "ELSE"),
    ("ELSE", ""),
    ("IN", ""),
    ("LET", ""),
    ("EXCEPT", ""),
    ("UNCHANGED", ""),
    ("CASE", "CASE CASE"),
    ("-> ", "-> ->"),
    ("|->", ""),
    ("<-", ""),
    ("..", ""),
    ("~", ""),
    ("'", "''"),
    ("!", "!!"),
    ("\\E ", "\\E x "),
    ("_vars", "_"),
]


def fetch(url, path):
    if not path.exists():
        urllib.request.urlretrieve(url, path)
    return path


def checkout(remote, commit, path):
    if not path.exists():
        path.mkdir(parents=True)
        subprocess.run(["git", "init", "-q"], cwd=path, check=True)
        subprocess.run(["git", "fetch", "-q", "--depth", "1", remote, commit], cwd=path, check=True)
        subprocess.run(["git", "checkout", "-q", "FETCH_HEAD"], cwd=path, check=True)
    return path


def sany(jar, library, path):
    result = subprocess.run(
        ["java", f"-DTLA-Library={library}", "-cp", str(jar), "tla2sany.SANY", path.name],
        cwd=path.parent,
        capture_output=True,
        text=True,
        timeout=300,
    )
    output = result.stdout + result.stderr
    if "Exception" in output or "Cannot find source file" in output:
        return "SKIP"
    if re.search(r"Parse Error|Lexical error|Fatal errors while parsing", output):
        return "FAIL"
    if "Semantic errors" in output or "*** Errors" in output:
        return "SEMANTIC"
    return "OK"


def broken_copies(files, out):
    chooser = random.Random(SEED)
    copies = []
    for index, original in enumerate(files):
        text = original.read_text(encoding="utf-8", errors="replace")
        start = re.search(r"-{4,}\s*MODULE", text)
        if not start:
            continue
        for copy in range(COPIES_PER_FILE):
            old, new = chooser.choice(EDITS)
            places = [found.start() for found in re.finditer(re.escape(old), text)]
            places = [place for place in places if place > start.end()]
            if not places:
                continue
            place = chooser.choice(places)
            folder = out / f"{index}-{copy}"
            folder.mkdir(parents=True, exist_ok=True)
            for sibling in original.parent.glob("*.tla"):
                if sibling.name != original.name:
                    (folder / sibling.name).write_bytes(sibling.read_bytes())
            edited = text[:place] + new + text[place + len(old):]
            (folder / original.name).write_text(edited, encoding="utf-8")
            copies.append(folder / original.name)
    return copies


def main():
    work = pathlib.Path(sys.argv[1]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    jar = fetch(TLA_TOOLS, work / "tla2tools.jar")
    print("tla2tools.jar", hashlib.sha256(jar.read_bytes()).hexdigest())
    examples = checkout(*EXAMPLES, work / "Examples")
    tlapm = checkout(*TLAPM, work / "tlapm")
    community = work / "community"
    with zipfile.ZipFile(fetch(COMMUNITY, work / "CommunityModules-deps.jar")) as archive:
        archive.extractall(community, [name for name in archive.namelist() if name.endswith(".tla")])
    standard = work / "standard"
    with zipfile.ZipFile(jar) as archive:
        names = [name for name in archive.namelist() if name.startswith("tla2sany/StandardModules/")]
        archive.extractall(standard, [name for name in names if name.endswith(".tla")])
    library = f"{tlapm / 'library'}:{community}"
    libraries = sorted(
        list((standard / "tla2sany" / "StandardModules").glob("*.tla"))
        + list((tlapm / "library").glob("*.tla"))
        + list(community.rglob("*.tla"))
    )
    originals = sorted(examples.rglob("*.tla"))
    copies = broken_copies(originals, work / "broken")
    checked = originals + copies
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        verdicts = list(pool.map(lambda path: sany(jar, library, path), checked))
    lines = [f"OK\t{path}" for path in libraries]
    lines += [f"{verdict}\t{path}" for verdict, path in zip(verdicts, checked)]
    (work / "sany.tsv").write_text("\n".join(lines) + "\n", encoding="utf-8")
    for verdict in ["OK", "FAIL", "SEMANTIC", "SKIP"]:
        print(verdict, sum(line.startswith(verdict + "\t") for line in lines))


main()
