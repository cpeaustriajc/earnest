"""Record what SANY, the parser inside TLC, says of every module of tlaplus/Examples, of the
libraries they use and of broken copies of them, so that earnest's TLA+ parser, its name
resolution and its level check can be compared with it.

    python3 -I tasks/tla/sany.py <workdir>

The work folder gets TLC's jar, the pinned checkouts and the broken copies, and `sany.tsv`: one
line for each file, a tab, and its path: `OK` when SANY reads it, `FAIL` when SANY can't parse
it, `SEMANTIC` when SANY parses it and then refuses it, and `SKIP` when SANY crashes or a module
it imports is missing. Then

    EARNEST_TLA_SANY=<workdir>/sany.tsv cargo test -p earnest_tla_syntax --test sany -- --ignored

fails on every file that earnest's parser reads differently, and

    EARNEST_TLA_SANY=<workdir>/sany.tsv cargo test -p earnest_tla_syntax --test sany_names -- --ignored

on every file whose names or levels earnest checks differently, the `broken-names` and
`broken-levels` copies included.
It also writes `tlc_config.tsv`: for each `.cfg` file of the examples and broken copies of them, what TLC's own reader takes from
it (`ConfigDump.java`), and

    EARNEST_TLA_CONFIG=<workdir>/tlc_config.tsv cargo test -p earnest_tla_syntax --test tlc_config -- --ignored

compares earnest's reader with it. Needs Java, git and 4 cores.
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
CONFIG_EDITS = [
    ("=", ""),
    ("=", "<-"),
    ("<-", "="),
    ("<-", "<- ["),
    ("{", ""),
    ("}", ""),
    (",", ""),
    (",", ", ,"),
    ("\n", "\nINIT Init\n"),
    ("\n", "\nCHECK_DEADLOCK FALSE\n"),
    ("\n", "\nCHECK_DEADLOCK maybe\n"),
    ("\n", "\nCONSTANT F(1, \"a\") = {TRUE, {}}\n"),
    ("\n", "\nCONSTANT N = [Other] 3 M <- [Other] Def\n"),
    ("\n", "\nCONSTANT N = -1\n"),
    ("\n", "\nCONSTANT N = 99999999999\n"),
    ("\n", "\nCONSTANT N = \"a\\nb\"\n"),
    ("\n", "\nINVARIANT A, B\n"),
    ("\n", "\nSPECIFICATION\n"),
    ("\n", "\n(* a comment *) \\* and another\n"),
    ("INVARIANT", "INVARIANTS"),
    ("INVARIANT", "INVARIENT"),
    ("SPECIFICATION", "SPECIFICATION Spec SPECIFICATION"),
    ("CONSTANTS", "CONSTANT"),
    ("CONSTANT", ""),
]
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


def undefined_name(text, chooser):
    defined = re.findall(r"^(\w+)\s*(?:\([^)]*\))?\s*==", text, re.MULTILINE)
    used = []
    for name in defined:
        definition = re.search(rf"^{name}\b", text, re.MULTILINE)
        later = [found.start() for found in re.finditer(rf"\b{name}\b", text)]
        used += [(name, place) for place in later if place > definition.end()]
    if not used:
        return None
    name, place = chooser.choice(used)
    return text[:place] + name + "Undefined" + text[place + len(name):]


def defined_twice(text, chooser):
    defined = re.findall(r"^(\w+)\s*==", text, re.MULTILINE)
    end = re.search(r"^={4,}", text, re.MULTILINE)
    if not defined or not end:
        return None
    name = chooser.choice(defined)
    return text[:end.start()] + f"{name} == TRUE\n" + text[end.start():]


def one_more_parameter(text, chooser):
    places = list(re.finditer(r"^(\w+)\(([^)]*)\)\s*==", text, re.MULTILINE))
    if not places:
        return None
    found = chooser.choice(places)
    return text[:found.end(2)] + ", extraParameter" + text[found.end(2):]


def dropped_extends(text, chooser):
    found = re.search(r"EXTENDS\s+((?:\w+\s*,\s*)*\w+)", text)
    if not found:
        return None
    names = [name.strip() for name in found.group(1).split(",")]
    if len(names) < 2:
        return text[:found.start()] + text[found.end():]
    names.remove(chooser.choice(names))
    return text[:found.start()] + "EXTENDS " + ", ".join(names) + text[found.end():]


NAME_EDITS = [undefined_name, defined_twice, one_more_parameter, dropped_extends]


def name_copies(files, out):
    chooser = random.Random(SEED)
    copies = []
    for index, original in enumerate(files):
        text = original.read_text(encoding="utf-8", errors="replace")
        for edit in NAME_EDITS:
            edited = edit(text, chooser)
            if edited is None or edited == text:
                continue
            folder = out / f"{index}-{edit.__name__}"
            folder.mkdir(parents=True, exist_ok=True)
            for sibling in original.parent.glob("*.tla"):
                if sibling.name != original.name:
                    (folder / sibling.name).write_bytes(sibling.read_bytes())
            (folder / original.name).write_text(edited, encoding="utf-8")
            copies.append(folder / original.name)
    return copies


LEVEL_DEFINITIONS = [
    "LevelEdit == [](VARIABLE' = VARIABLE)",
    "LevelEdit == ENABLED [](VARIABLE = VARIABLE)",
    "ASSUME VARIABLE = VARIABLE",
    "LevelEdit == [](VARIABLE = VARIABLE) /\\ VARIABLE' = VARIABLE",
    "LevelEdit == (VARIABLE' = VARIABLE) ~> (VARIABLE = VARIABLE)",
    "LevelEdit == {[](VARIABLE = VARIABLE)}",
    "LevelEdit == (VARIABLE')'",
    "LevelEdit == UNCHANGED (VARIABLE')",
    "LevelEdit == WF_(VARIABLE')(VARIABLE' = VARIABLE)",
    "LevelEdit == \\E level \\in {VARIABLE'} : [](level = VARIABLE)",
    "LevelEdit(level) == level'\nLevelUse == LevelEdit(VARIABLE')",
    "LevelEdit == [][VARIABLE' = VARIABLE]_VARIABLE /\\ WF_VARIABLE(VARIABLE' = VARIABLE)",
    "LevelEdit == ENABLED (VARIABLE' = VARIABLE) /\\ <><<VARIABLE' = VARIABLE>>_VARIABLE",
    "LevelEdit(level) == level'\nLevelUse == LevelEdit(VARIABLE)",
]
LEVEL_COPIES_PER_FILE = 3


def level_copies(files, out):
    chooser = random.Random(SEED)
    copies = []
    for index, original in enumerate(files):
        text = original.read_text(encoding="utf-8", errors="replace")
        variable = re.search(r"^\s*VARIABLES?\s+(\w+)", text, re.MULTILINE)
        end = re.search(r"^={4,}", text, re.MULTILINE)
        if not variable or not end:
            continue
        for copy in range(LEVEL_COPIES_PER_FILE):
            definition = chooser.choice(LEVEL_DEFINITIONS).replace("VARIABLE", variable.group(1))
            folder = out / f"{index}-{copy}"
            folder.mkdir(parents=True, exist_ok=True)
            for sibling in original.parent.glob("*.tla"):
                if sibling.name != original.name:
                    (folder / sibling.name).write_bytes(sibling.read_bytes())
            edited = text[:end.start()] + definition + "\n" + text[end.start():]
            (folder / original.name).write_text(edited, encoding="utf-8")
            copies.append(folder / original.name)
    return copies


def broken_configurations(files, out):
    chooser = random.Random(SEED)
    copies = []
    for index, original in enumerate(files):
        text = original.read_text(encoding="utf-8", errors="replace")
        for copy in range(COPIES_PER_FILE):
            old, new = chooser.choice(CONFIG_EDITS)
            places = [found.start() for found in re.finditer(re.escape(old), text)]
            if not places:
                continue
            place = chooser.choice(places)
            path = out / f"{index}-{copy}.cfg"
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text[:place] + new + text[place + len(old):], encoding="utf-8")
            copies.append(path)
    return copies


def configurations(jar, work, files):
    classes = work / "classes"
    classes.mkdir(exist_ok=True)
    source = pathlib.Path(__file__).with_name("ConfigDump.java")
    subprocess.run(["javac", "-d", str(classes), "-cp", str(jar), str(source)], check=True)
    result = subprocess.run(
        ["java", "-cp", f"{jar}:{classes}", "ConfigDump", *map(str, files)],
        capture_output=True,
        text=True,
        check=True,
    )
    (work / "tlc_config.tsv").write_text(result.stdout, encoding="utf-8")
    lines = result.stdout.splitlines()
    print("configurations", len(lines), "TLC refuses", sum(line.endswith("\tERROR") for line in lines))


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
    named = name_copies(originals, work / "broken-names")
    leveled = level_copies(originals, work / "broken-levels")
    checked = libraries + originals + copies + named + leveled
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        verdicts = list(pool.map(lambda path: sany(jar, library, path), checked))
    lines = [f"{verdict}\t{path}" for verdict, path in zip(verdicts, checked)]
    (work / "sany.tsv").write_text("\n".join(lines) + "\n", encoding="utf-8")
    for verdict in ["OK", "FAIL", "SEMANTIC", "SKIP"]:
        print(verdict, sum(line.startswith(verdict + "\t") for line in lines))
    written = sorted(examples.rglob("*.cfg"))
    configurations(jar, work, written + broken_configurations(written, work / "broken-cfg"))


main()
