import json
import sys
import tempfile
import unittest
from pathlib import Path

from scripts.publish_plugins import CATALOG, activate, validate


class PublicationTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.stage = Path(temp.name) / "incoming"
        self.live = Path(temp.name) / "public"
        self.snapshot(self.stage, "2026-10-02")
        self.snapshot(self.live, "2026-10-01")

    def snapshot(self, root, date, names=("phone_info",)):
        def write(path, data):
            target = root / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(data)

        write(CATALOG, json.dumps({"updated": date, "plugins": [{"name": n} for n in names]}))
        write("plugin-assets/main.css", "body{}")
        write("plugin-search/pagefind.js", "export {}")
        counts = {lang: {"page_count": len(names) + 1} for lang in ("en", "zh")}
        write("plugin-search/pagefind-entry.json", json.dumps({"languages": counts}))
        for name in names:
            write(f"plugin-data/packages/{name}.json", "{}")
        for prefix in ("plugins", "zh/plugins"):
            write(f"{prefix}/index.html", date)
            for name in names:
                write(f"{prefix}/{name}/index.html", name)

    def test_rejects_incomplete_stale_and_empty_deploys(self):
        for date, names, message in [
            ("2026-09-30", ["phone_info"], "Stale"),
            ("2026-10-02", [], "empty"),
            ("2026-10-02", ["phone_info"], "Missing plugin file"),
        ]:
            with self.subTest(message=message):
                self.snapshot(self.stage, date, names)
                (self.stage / "zh/plugins/phone_info/index.html").unlink(missing_ok=True)
                with self.assertRaisesRegex(ValueError, message):
                    activate(self.stage, self.live)
                self.assertEqual((self.live / "plugins/index.html").read_text(), "2026-10-01")

    def test_rejects_unrelated_files(self):
        (self.stage / "index.html").write_text("home")
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            validate(self.stage, self.live)

    @unittest.skipUnless(sys.platform == "linux", "the deployment host runs Linux")
    def test_exchanges_complete_directories(self):
        activate(self.stage, self.live)
        self.assertEqual((self.live / "plugins/index.html").read_text(), "2026-10-02")
        self.assertEqual((self.stage / "plugins/index.html").read_text(), "2026-10-01")
