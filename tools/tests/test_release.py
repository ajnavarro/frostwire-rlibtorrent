# Created by Angel Leon (@gubatron)
"""Tests of tools/release.py that need no network."""

import io
import json
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release  # noqa: E402

CONFIG = """$RUST_LIBRARIES = [
  'rlibtorrent' => [
    'crate' => 'frostwire-rlibtorrent', 'version' => '0.2.1', 'icon' => 'cube',
    'docs' => 'https://docs.frostwire.com/rlibtorrent/latest/', 'release' => true,
  ],
  'frostwire-dht' => [
    'crate' => 'frostwire-dht', 'version' => '0.2.0', 'icon' => 'project-diagram',
  ],
];
"""


class ReleaseTest(unittest.TestCase):
    def test_changelog_date(self):
        text = "# Changelog\n\n## 0.3.0 (2026-12-29), safer\n\n* x\n\n## 0.2.1 (2026-12-13)\n"
        self.assertEqual("2026-12-29", release.changelog_date(text, "0.3.0", "## "))
        for bad in ("# Changelog\n\n## Unreleased\n", text.replace("2026-12-29", "2026-13-29"), ""):
            with self.assertRaises((release.Stop, ValueError)):
                release.changelog_date(bad, "0.3.0", "## ")
        with self.assertRaises(release.Stop):
            release.changelog_date(text, "0.2.1", "## ")

    def test_changelog_without_markdown(self):
        for title in ("0.1.9 2026-12-30", "0.1.9 (2026-12-30)"):
            self.assertEqual("2026-12-30", release.changelog_date(f"\n{title}\n\n  - x\n", "0.1.9", ""))
        with self.assertRaises(release.Stop):
            release.changelog_date("UNRELEASED\n\n  - x\n\n0.1.9 2026-12-30\n", "0.1.9", "")

    def test_manifests(self):
        def metadata(version="0.3.0", needs="^0.3.0"):
            return {"packages": [{"name": "a-sys", "version": "0.3.0", "dependencies": [{"name": "libc", "req": "^1"}]},
                                 {"name": "a", "version": version, "dependencies": [{"name": "a-sys", "req": needs}]}]}
        release.check_manifests(metadata(), ("a-sys", "a"), "0.3.0")
        for bad in (metadata(version="0.2.0"), metadata(needs="^0.2.0"), {"packages": []}):
            with self.assertRaises(release.Stop):
                release.check_manifests(bad, ("a-sys", "a"), "0.3.0")

    def test_release_post(self):
        text = "# frostwire-rlibtorrent 0.3.0: safer\n\nOne.\n\nTwo.\n\nThree.\n"
        self.assertEqual(("frostwire-rlibtorrent 0.3.0: safer", "One.\n\nTwo.\n\nThree.\n"),
                         release.release_post(text, "frostwire-rlibtorrent", "0.3.0"))
        for bad in (text.replace("0.3.0", "0.2.0"), text.replace("\n\nTwo.", ""), text + "TODO\n",
                    text.replace("safer", "")):
            with self.assertRaises(release.Stop):
                release.release_post(bad, "frostwire-rlibtorrent", "0.3.0")

    def test_config_changes_only_this_library(self):
        self.assertEqual(CONFIG.replace("0.2.1", "0.10.0"), release.update_config(CONFIG, "rlibtorrent", "0.10.0"))
        self.assertEqual(CONFIG, release.update_config(CONFIG, "rlibtorrent", "0.2.1"))
        with self.assertRaises(release.Stop):
            release.update_config(CONFIG, "rlibtorrent", "0.1.9")
        with self.assertRaises(release.Stop):
            release.update_config("", "rlibtorrent", "0.3.0")

    def test_config_links_follow_the_version(self):
        config = ("  'x' => [\n    'version' => '0.1.8',\n    'docs' => 'https://docs.example/x/0.1.8/x/',\n  ],\n"
                  "  'y' => [\n    'version' => '0.1.8',\n  ],\n")
        x, y = release.update_config(config, "x", "0.1.9").split("  'y'")
        self.assertEqual((2, 0), (x.count("0.1.9"), x.count("0.1.8")))
        self.assertIn("0.1.8", y)

    def test_downloads_page(self):
        page = ('<a href="https://crates.io/crates/frostwire-rlibtorrent/0.3.0">'
                '<a href="https://github.com/frostwire/frostwire-rlibtorrent/releases/tag/v0.3.0">')
        self.assertEqual([], release.downloads_page_lacks(page, release.RLIBTORRENT, "0.3.0"))
        self.assertEqual(2, len(release.downloads_page_lacks(page, release.RLIBTORRENT, "0.3.1")))
        self.assertEqual(2, len(release.downloads_page_lacks(page.replace("0.3.0", "0.3.00"), release.RLIBTORRENT, "0.3.0")))

    def test_reading_survives_a_lost_connection(self):
        with tempfile.TemporaryDirectory() as folder:
            mark = Path(folder) / "mark"
            script = f"test -e {mark} && echo ok || {{ touch {mark}; exit 1; }}"
            self.assertEqual("ok", release.patient("sh", "-c", script, wait=0))
        with self.assertRaises(release.Stop):
            release.patient("false", tries=2, wait=0)

    def test_commit_of_a_crate(self):
        for info, commit in (({"git": {"sha1": "abc"}}, "abc"), ({}, None)):
            data, body = io.BytesIO(), json.dumps(info).encode()
            with tarfile.open(fileobj=data, mode="w:gz") as archive:
                entry = tarfile.TarInfo("x-0.3.0/.cargo_vcs_info.json")
                entry.size = len(body)
                archive.addfile(entry, io.BytesIO(body))
            self.assertEqual(commit, release.vcs_commit(data.getvalue()))


if __name__ == "__main__":
    unittest.main()
