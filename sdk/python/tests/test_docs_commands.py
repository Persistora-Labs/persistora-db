"""Offline checks of copy-paste commands in the documentation (no server needed).

Regression: the rebrand left `git clone https://github.com/Persistora-Labs/persistora-db
&& cd PERSISTORA` as the first command of docs/QUICKSTART.md and examples/use-cases/
README.md; `cd` fails because the clone is named `persistora-db` (found by the
2026-12-04 pre-release E2E audit).
"""

import glob
import os
import re
import unittest

ROOT = os.path.normpath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
CLONE = re.compile(r"git clone https://github\.com/Persistora-Labs/persistora-db(?:\.git)?\s*&&\s*cd\s+(\S+)")


def documents():
    patterns = ("README.md", "docs/*.md", "examples/**/README.md", "integrations/**/README.md",
                "website/src/content/docs/*.mdx", "website/README.md")
    for pattern in patterns:
        yield from glob.glob(os.path.join(ROOT, pattern), recursive=True)


class DocCommandTests(unittest.TestCase):
    def test_clone_then_cd_enters_the_clone(self):
        checked = 0
        for path in documents():
            with open(path, encoding="utf-8") as f:
                for n, line in enumerate(f, 1):
                    for target in CLONE.findall(line):
                        checked += 1
                        with self.subTest(file=os.path.relpath(path, ROOT), line=n):
                            self.assertTrue(target == "persistora-db" or target.startswith("persistora-db/"),
                                            f"`cd {target}` after cloning persistora-db")
        self.assertGreater(checked, 5, "no clone commands found: did the docs move?")


if __name__ == "__main__":
    unittest.main()
