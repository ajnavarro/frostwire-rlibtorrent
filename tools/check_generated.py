#!/usr/bin/env python3
"""Fail when a generated file is stale: snapshot them, run `make generate`, compare."""
import difflib
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# What the generators write outside the crate's sources.
TABLES = [
    "rlibtorrent-sys/src/ffi.rs",
    "rlibtorrent-sys/native/rlt_alert_names.inc",
    "rlibtorrent-sys/native/rlt_alert_fields.inc",
    "docs/alert-fields.tsv",
]


def generated_files():
    """The tables, and every source of the crate: tools/lt_rust_docs.py writes libtorrent's docs into any of them."""
    files = list(TABLES)
    for folder, _, names in os.walk(os.path.join(ROOT, "rlibtorrent", "src")):
        files += [os.path.relpath(os.path.join(folder, n), ROOT).replace(os.sep, "/") for n in names if n.endswith(".rs")]
    return sorted(files)


def read(path):
    with open(os.path.join(ROOT, path), encoding="utf-8") as f:
        return f.read()


def main():
    before = {p: read(p) for p in generated_files()}
    subprocess.run(["make", "--no-print-directory", "generate"], cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    stale = False
    for p in before:
        after = read(p)
        if after != before[p]:
            stale = True
            sys.stdout.writelines(difflib.unified_diff(before[p].splitlines(True), after.splitlines(True), p, p + " (regenerated)"))
    if stale:
        print("generated files are stale: commit the output of make generate", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
