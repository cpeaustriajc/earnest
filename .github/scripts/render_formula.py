import sys
from pathlib import Path

ARCHIVES = {
    "@SHA_DARWIN_ARM64@": "earnest-darwin-arm64.tar.gz",
    "@SHA_DARWIN_X64@": "earnest-darwin-x64.tar.gz",
    "@SHA_LINUX_ARM64_GNU@": "earnest-linux-arm64-gnu.tar.gz",
    "@SHA_LINUX_X64_GNU@": "earnest-linux-x64-gnu.tar.gz",
}


def checksum(directory, archive):
    line = (directory / f"{archive}.sha256").read_text().split()
    if len(line) != 2 or len(line[0]) != 64 or line[1].lstrip("*") != archive:
        sys.exit(f"{archive}.sha256 does not hold one SHA-256 for {archive}")
    return line[0]


def main():
    if len(sys.argv) != 4:
        sys.exit("usage: render_formula.py TEMPLATE VERSION DIST_DIR")
    template, version, directory = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])
    text = template.read_text().replace("@VERSION@", version)
    for placeholder, archive in ARCHIVES.items():
        text = text.replace(placeholder, checksum(directory, archive))
    if "@VERSION@" in text or "@SHA_" in text:
        sys.exit("the formula still holds a placeholder")
    sys.stdout.write(text)


main()
