"""`make generate-check` must compare every file that `make generate` can write."""
import os
import sys
import unittest

TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(TOOLS)
sys.path.insert(0, TOOLS)
import check_generated  # noqa: E402


class CheckGeneratedTest(unittest.TestCase):
    def test_every_file_with_generated_docs_is_compared(self):
        missing = []
        for folder, _, names in os.walk(os.path.join(ROOT, "rlibtorrent", "src")):
            for name in names:
                path = os.path.join(folder, name)
                if not name.endswith(".rs"):
                    continue
                with open(path, encoding="utf-8") as f:
                    if "<!-- libtorrent:" not in f.read():
                        continue
                relative = os.path.relpath(path, ROOT).replace(os.sep, "/")
                if relative not in check_generated.generated_files():
                    missing.append(relative)
        self.assertEqual([], sorted(missing))

    def test_the_tables_outside_the_crate_are_compared(self):
        files = check_generated.generated_files()
        for path in ("rlibtorrent-sys/src/ffi.rs", "docs/alert-fields.tsv", "rlibtorrent/src/settings/names.rs"):
            self.assertIn(path, files)


if __name__ == "__main__":
    unittest.main()
