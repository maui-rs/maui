import hashlib
import io
import json
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch
from urllib.error import HTTPError

from scripts import sync_plugins as index


def package(name="phone_info", dependencies='[dependencies]\nmaui_plugin = ">=0.9.1"', plugin=True,
            extra_files=None):
    manifest = f"""
[package]
name = "{name}"
version = "1.0.0"
readme = "docs/README.md"
{dependencies}
"""
    if plugin:
        manifest += """
[package.metadata.maui.plugin]
platforms = ["ios","ohos","mp-wechat"]
[package.metadata.maui.plugin.ios]
default-package = "phone_ios"
"""
    files = {"Cargo.toml": manifest, "docs/README.md": "# Phone information"}
    files.update(extra_files or {})
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w:gz") as archive:
        for path, text in files.items():
            body = text.encode()
            info = tarfile.TarInfo(f"{name}-1.0.0/{path}")
            info.size = len(body)
            archive.addfile(info, io.BytesIO(body))
    return data.getvalue()


def version(name, id, archive):
    return dict(id=id, crate=name, num="1.0.0", yanked=False, has_lib=True,
                checksum=hashlib.sha256(archive).hexdigest(), created_at="2026-10-01T12:00:00Z",
                description="Example plugin", license="MIT", rust_version=None, downloads=5,
                homepage=None, repository=None, documentation=None)


def page(versions, total, sdk="maui_plugin"):
    return json.dumps(dict(
        meta={"total": total},
        dependencies=[dict(crate_id=sdk, version_id=v["id"], downloads=v["id"] * 10)
                      for v in versions],
        versions=versions[::-1],
    )).encode()


def history(versions, total=1, cursor=None):
    return json.dumps({"versions": versions, "meta": {"total": total, "next_page": cursor}}).encode()


class PluginDiscovery(unittest.TestCase):
    def test_reads_packaged_docs_examples_and_dependencies(self):
        data = package(dependencies="""[dependencies]
maui_plugin = "1"
alias = { package = "serde", version = "1" }
[dev-dependencies]
test_helper = "2"
[target.'cfg(unix)'.dependencies]
serde = "1"
[[example]]
name = "demo"
path = "./examples/demo.rs"
""", extra_files={
            "docs/README-ZH.md": "# 手机信息",
            "CHANGELOG.md": "# Release notes",
            "CHANGELOG-ZH.md": "# 变更记录",
            "examples/demo.rs": "fn main() {}",
        })
        entry = index.read_plugin(data, "phone_info", "1.0.0")
        self.assertEqual(entry["content"], {
            "readmeZh": "# 手机信息", "changelog": "# Release notes",
            "changelogZh": "# 变更记录", "dependencies": ["maui_plugin", "serde"],
            "example": {"path": "examples/demo.rs", "source": "fn main() {}"},
        })

    def test_release_history_follows_seek_cursors_and_marks_yanks(self):
        client = index.Registry()
        first = version("widgets", 2, package())
        previous = dict(first, num="0.9.0", id=1, yanked=True, rust_version="1.85")
        cursor = "?per_page=100&sort=date&seek=abc"
        client.get = Mock(side_effect=[history([first], 2, cursor), history([previous], 2)])
        releases = client.versions("widgets")
        client.get.assert_called_with(f"{index.API}/widgets/versions{cursor}")
        self.assertEqual([r["number"] for r in releases], ["1.0.0", "0.9.0"])
        self.assertTrue(releases[1]["yanked"])
        self.assertEqual(releases[1]["rust"], "1.85")
        for pages in [
            [history([first], 2)], [history([])], [history([first], 2, "https://example.org")],
            [history([first], 2, cursor), history([first], 2)],
        ]:
            client.get = Mock(side_effect=pages)
            with self.assertRaises(ValueError):
                client.versions("widgets")

    def test_requires_plugin_declaration_and_direct_runtime_dependency(self):
        for manifest in [
            package(plugin=False),
            package(dependencies='[dev-dependencies]\nmaui_plugin = "1"'),
            package(dependencies='[dependencies.maui_plugin]\noptional = true\nversion = "1"'),
            package(dependencies='[dependencies]\nother = "1"'),
        ]:
            self.assertIsNone(index.read_plugin(manifest, "phone_info", "1.0.0"))

    def test_ui_libraries_opt_in_with_a_direct_maui_dependency(self):
        ui = '\n[package.metadata.maui]\nkind = "ui"'
        for declaration in [
            '[dependencies]\nmaui = "1"',  # Plain libraries and apps
            '[dependencies]\nmaui = "1"\n[package.metadata.maui]\nplatforms = ["ios"]',
            '[dependencies]\nmaui_plugin = "1"' + ui,
            '[dev-dependencies]\nmaui = "1"' + ui,
            '[build-dependencies]\nmaui = "1"' + ui,
            '[dependencies.maui]\noptional = true\nversion = "1"' + ui,
            '[dependencies]\nmaui = "1"\n[package.metadata.maui]\nkind = "unknown"',
        ]:
            with self.subTest(declaration=declaration):
                data = package("widgets", declaration, plugin=False)
                self.assertIsNone(index.read_plugin(data, "widgets", "1.0.0"))
        renamed = """[target.'cfg(unix)'.dependencies.framework]
package = "maui"
version = ">=0.9.6"
default-features = false
"""
        data = package("widgets", renamed + ui, plugin=False)
        entry = index.read_plugin(data, "widgets", "1.0.0")
        self.assertEqual(entry["kind"], "ui")
        self.assertEqual(entry["sdk"], ">=0.9.6")
        self.assertEqual(entry["platforms"], [])
        self.assertEqual(entry["providers"], {})
        self.assertIsNone(entry["implements"])

    def test_platform_implementation_and_api_crates(self):
        deps = '[dependencies]\nmaui_plugin = "1"'
        child = package("phone_ios", deps + """
[package.metadata.maui.plugin]
implements = "phone_info"
platforms = ["ios"]
""", plugin=False)
        entry = index.read_plugin(child, "phone_ios", "1.0.0")
        self.assertEqual(entry["kind"], "service")
        self.assertEqual(entry["implements"], "phone_info")
        api = package("phone_api", deps, plugin=False)
        self.assertIsNone(index.read_plugin(api, "phone_api", "1.0.0"))

    def test_renamed_target_dependency_and_federated_implementation(self):
        data = package(dependencies="""[target.'cfg(target_os = "ios")'.dependencies.services]
package = "maui_plugin"
version = "^0.9.1"
""")
        plugin = index.read_plugin(data, "phone_info", "1.0.0")
        self.assertEqual(plugin["platforms"], ["ios", "ohos", "mp-wechat"])
        self.assertEqual(plugin["sdk"], "^0.9.1")
        self.assertEqual(plugin["readme"], "# Phone information")
        self.assertEqual(plugin["providers"], {"ios": "phone_ios"})

    @patch.object(index, "PAGE", 2)
    def test_pages_match_versions_by_id_and_cache_by_checksum(self):
        data = package(dependencies='[dependencies]\nmaui_plugin = "1"\nmaui = "2"')
        ui = package("widgets", '[dependencies]\nmaui = "2"\n[package.metadata.maui]\nkind = "ui"', plugin=False)
        widgets = version("widgets", 4, ui)
        first = version("phone_info", 1, data)
        other = version("host", 2, data)
        other["has_lib"] = False
        third = dict(first, id=3, crate="retired", yanked=True)
        payloads = {
            f"{index.API}/maui_plugin/reverse_dependencies?page=1&per_page=2": page([first, other], 4),
            f"{index.API}/maui_plugin/reverse_dependencies?page=2&per_page=2": page([third, first], 4),
            f"{index.API}/maui/reverse_dependencies?page=1&per_page=2": page([first, widgets], 2, "maui"),
            "https://static.crates.io/crates/widgets/widgets-1.0.0.crate": ui,
            f"{index.API}/widgets/versions?per_page=2&sort=date":
                history([widgets]),
            "https://static.crates.io/crates/phone_info/phone_info-1.0.0.crate": data,
            f"{index.API}/phone_info/versions?per_page=2&sort=date":
                history([first]),
        }
        client = index.Registry()
        client.get = Mock(side_effect=payloads.__getitem__)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            index.sync(client, path)
            items = json.loads((path / "catalog.json").read_text())["plugins"]
            self.assertEqual([(p["name"], p["kind"], p["sdk"]) for p in items],
                             [("widgets", "ui", "2"), ("phone_info", "service", "1")])
            self.assertEqual(items[1]["downloads"], 10)
            self.assertEqual(items[1]["versions"][0]["downloads"], 5)
            self.assertEqual(client.get.call_count, len(payloads))
            client.get.reset_mock()
            payloads[f"{index.API}/phone_info/versions?per_page=2&sort=date"] = history([
                dict(first, downloads=12)
            ])
            index.sync(client, path)
            refreshed = json.loads((path / "catalog.json").read_text())["plugins"]
            self.assertEqual(refreshed[1]["versions"][0]["downloads"], 12)
            self.assertEqual(client.get.call_count, 5)
            self.assertTrue(all(not call.args[0].endswith(".crate") for call in client.get.call_args_list))

    def test_unpublished_sdk_is_not_an_outage(self):
        client = index.Registry()
        detail = json.dumps({"errors": [{"detail": "crate `maui_plugin` does not exist"}]})
        available = version("widgets", 1, package())
        client.get = Mock(side_effect=[
            HTTPError("", 404, "", {}, io.BytesIO(detail.encode())),
            page([available], 1, "maui"),
        ])
        self.assertEqual(list(client.dependents()), [(available, 10)])
        client.get = Mock(side_effect=HTTPError("", 404, "", {}, io.BytesIO(b"{}")))
        with self.assertRaises(HTTPError):
            list(client.dependents())

    def test_release_changes_between_scans(self):
        client = index.Registry()
        older = version("controls", 1, package())
        newer = dict(older, id=2, num="1.0.1")
        for first, second in [(older, newer), (newer, older)]:
            client.get = Mock(side_effect=[page([first], 1), page([second], 1, "maui")])
            self.assertEqual(list(client.dependents()), [(newer, 20)])

    def test_bad_checksum_or_incomplete_page_keeps_last_catalog(self):
        client = index.Registry()
        v = version("phone_info", 1, package())
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            target = path / "catalog.json"
            target.write_text("last successful snapshot")
            for responses in (
                [page([v], 1), page([], 0, "maui"), b"truncated"],
                [page([], 1)],
                [page([v], 1), page([], 1, "maui")],
            ):
                client.get = Mock(side_effect=responses)
                with self.assertRaises(ValueError):
                    index.sync(client,path)
                self.assertEqual(target.read_text(), "last successful snapshot")

    def test_empty_scan_does_not_unpublish_previous_plugins(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            old = {"plugins": [{"name": "phone_info"}]}
            index.save(path / "catalog.json", old)
            with self.assertRaisesRegex(ValueError, "empty scan"):
                index.sync(Mock(dependents=lambda: iter(())), path)
            self.assertEqual(json.loads((path / "catalog.json").read_text()), old)

    def test_rebuild_reuses_exact_published_data_or_keeps_previous_snapshot(self):
        summary = {"name": "phone_info", "version": "1.0.0"}
        details = dict(summary, readme="# Phone", versions=[], content={"changelog": "Release"})
        manifest = {"updated": "2026-10-01T12:00:00Z", "plugins": [summary]}
        files = {"catalog.json": manifest, "packages/phone_info.json": details}
        fetch = Mock(side_effect=lambda path: json.dumps(files[path]))
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            index.restore_published(path, fetch)
            target = path / "catalog.json"
            snapshot = target.read_bytes()
            self.assertEqual(json.loads(snapshot), dict(manifest, plugins=[details]))
            fetch.reset_mock()
            index.restore_published(path, fetch)
            fetch.assert_called_once_with("catalog.json")
            manifest["updated"] = "2026-10-02T00:00:00Z"
            details["version"] = "2.0.0"
            with self.assertRaisesRegex(ValueError, "changed during download"):
                index.restore_published(path, fetch)
            self.assertEqual(target.read_bytes(), snapshot)
