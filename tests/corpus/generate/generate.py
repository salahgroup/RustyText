#!/usr/bin/env python3
"""Writes the test corpus: python3 generate.py [--out DIR] [--degrade shift|font|word|page] [--only NAME].

Same bytes on every run. `--degrade` writes a deliberately wrong variant, to check that the measure notices.
"""
import argparse
import pathlib
import sys

sys.dont_write_bytecode = True

import docx  # noqa: E402
import odt  # noqa: E402
import real_docs  # noqa: E402
import subjects_layout  # noqa: E402
import subjects_text  # noqa: E402
from degrade import DEGRADATIONS  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=pathlib.Path, default=pathlib.Path(__file__).resolve().parent.parent)
    parser.add_argument("--degrade", choices=sorted(DEGRADATIONS))
    parser.add_argument("--only", action="append", help="document name, repeatable")
    args = parser.parse_args()
    subjects = {}
    for source in (subjects_text.SUBJECTS, subjects_layout.SUBJECTS, real_docs.SUBJECTS):
        subjects.update(source)
    count = 0
    for topic, builders in subjects.items():
        for build in builders:
            name = build.__name__.replace("_", "-")
            if args.only and name not in args.only:
                continue
            doc = build()
            if args.degrade:
                try:
                    DEGRADATIONS[args.degrade](doc)
                except ValueError as e:
                    raise SystemExit(f"{name}: {e}") from e
            folder = args.out / topic
            folder.mkdir(parents=True, exist_ok=True)
            odt.write(doc, folder / f"{name}.odt")
            docx.write(doc, folder / f"{name}.docx")
            count += 2
    print(f"{count} files in {args.out}")


if __name__ == "__main__":
    main()
