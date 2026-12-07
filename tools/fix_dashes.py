"""Replace en and em dashes with the punctuation the project allows.

The documentation rules ban U+2013 and U+2014. Ranges use a hyphen, empty table
cells use "n/a", and an appositive dash becomes a colon.

Usage:
    python tools/fix_dashes.py          # rewrite files that contain a dash
    python tools/fix_dashes.py --check  # exit 1 and list files, write nothing
"""

import pathlib
import re
import sys

EN_DASH = "\u2013"
EM_DASH = "\u2014"
ROOT = pathlib.Path(__file__).resolve().parent.parent


def _prose(text: str) -> str:
    text = text.replace(EN_DASH, "-")
    # The lookahead leaves the closing `|` in place, so two adjacent empty cells do not share a
    # delimiter and the cell count stays intact.
    text = re.sub(r"\|\s*\*\*" + EM_DASH + r"\*\*\s*(?=\|)", "| n/a ", text)
    text = re.sub(r"\|\s*" + EM_DASH + r"\s*(?=\|)", "| n/a ", text)
    text = text.replace(f" {EM_DASH} ", ": ")
    return text.replace(EM_DASH, "-")


# Fenced blocks and inline spans are code, not prose: a dash inside a command or an expected
# output must not be rewritten, the same way `tools/i18n_audit.py` masks code before scoring.
CODE = re.compile(r"```.*?```|`[^`\n]*`", re.S)


def normalize(text: str) -> str:
    out = []
    last = 0
    for match in CODE.finditer(text):
        out.append(_prose(text[last : match.start()]))
        out.append(match.group(0))
        last = match.end()
    out.append(_prose(text[last:]))
    return "".join(out)


IGNORED_DIRS = {".git", "node_modules", "target", "build", "dist", "out", ".venv", "run"}


def markdown_files() -> list[pathlib.Path]:
    return [
        p
        for p in sorted(ROOT.rglob("*.md"))
        if not any(part in IGNORED_DIRS for part in p.relative_to(ROOT).parts)
    ]


def main() -> int:
    check = "--check" in sys.argv
    changed = []
    for path in markdown_files():
        original = path.read_text(encoding="utf-8")
        fixed = normalize(original)
        if fixed != original:
            changed.append(path)
            if not check:
                path.write_text(fixed, encoding="utf-8", newline="\n")

    if check:
        for path in changed:
            print(path.relative_to(ROOT))
        print(f"{len(changed)} file(s) contain a banned dash")
        return 1 if changed else 0

    for path in changed:
        print(f"normalized {path.relative_to(ROOT)}")
    print(f"{len(changed)} file(s) changed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
