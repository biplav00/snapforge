#!/usr/bin/env python3
"""Fail if Rust code contains a comment. Only `// SAFETY:` notes are allowed.

Usage: no-comments.py [file.rs ...]   (default: every .rs file in the repo)
"""
import re
import subprocess
import sys
from pathlib import Path

# Strings and chars are matched first, so "https://" is not taken for a comment.
TOKEN = re.compile(
    r'''(?P<raw>\b(?:br|cr|r)(?P<h>\#*)".*?"(?P=h))
      | (?P<str>"(?:\\.|[^"\\])*")
      | (?P<char>'(?:\\u\{[^}]*\}|\\x..|\\.|[^\\'\n])')
      | (?P<line>//[^\n]*)
      | (?P<block>/\*)''',
    re.S | re.X,
)


def comments(src):
    """Yield (start, end) of every comment that is not allowed."""
    pos, safety_line = 0, None
    while m := TOKEN.search(src, pos):
        start, pos = m.span()
        if m.lastgroup == "block":
            depth = 1
            while depth and (n := re.compile(r"/\*|\*/").search(src, pos)):
                depth += 1 if n[0] == "/*" else -1
                pos = n.end()
            yield start, pos if not depth else len(src)
            if depth:
                return
        elif m.lastgroup == "line":
            line = src.count("\n", 0, start)
            alone = not src[src.rfind("\n", 0, start) + 1 : start].strip()
            continues = alone and safety_line == line - 1 and re.match(r"//(?![/!])", m[0])
            if m[0].startswith("// SAFETY:") or continues:
                safety_line = line
            else:
                yield start, pos


def main():
    files = sys.argv[1:]
    if not files:
        root = Path(__file__).resolve().parents[2]
        cmd = ["git", "-C", root, "ls-files", "-z", "-co", "--exclude-standard", "*.rs"]
        names = subprocess.run(cmd, check=True, capture_output=True, text=True).stdout
        files = [p for n in names.split("\0") if n and (p := root / n).exists()]
    bad = 0
    for path in files:
        src = Path(path).read_text(encoding="utf-8")
        for start, end in comments(src):
            bad += 1
            text = src[start:end].split("\n")[0]
            print(f"{path}:{src.count(chr(10), 0, start) + 1}: comment not allowed: {text}")
    if bad:
        sys.exit(f"{bad} comment(s) found. Only '// SAFETY:' notes are allowed in Rust code.")


if __name__ == "__main__":
    main()
