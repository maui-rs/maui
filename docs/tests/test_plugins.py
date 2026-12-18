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


def package(name="phone_info", dependencies='[dependencies]\nmaui_plugin = ">=0.9.1"', plugin=True):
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
                description="Example plugin", license="MIT", rust_version=None,
                homepage=None, repository=None, documentation=None)


def page(versions, total):
    return json.dumps(dict(
        meta={"total": total},
        dependencies=[dict(crate_id=index.SDK, version_id=v["id"], downloads=v["id"] * 10)
                      for v in versions],
        versions=versions[::-1],
    )).encode()


class PluginDiscovery(unittest.TestCase):
    def test_requires_plugin_declaration_and_direct_runtime_dependency(self):
        for manifest in [
            package(plugin=False),
            package(dependencies='[dev-dependencies]\nmaui_plugin = "1"'),
            package(dependencies='[dependencies.maui_plugin]\noptional = true\nversion = "1"'),
            package(dependencies='[dependencies]\nother = "1"'),
        ]:
            self.assertIsNone(index.read_plugin(manifest, "phone_info", "1.0.0"))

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
        data = package()
        first = version("phone_info", 1, data)
        other = version("host", 2, data)
        other["has_lib"] = False
        third = dict(first, id=3, crate="retired", yanked=True)
        payloads = {
            f"{index.API}/{index.SDK}/reverse_dependencies?page=1&per_page=2": page([first, other], 4),
            f"{index.API}/{index.SDK}/reverse_dependencies?page=2&per_page=2": page([third, first], 4),
            "https://static.crates.io/crates/phone_info/phone_info-1.0.0.crate": data,
            f"{index.API}/phone_info/versions?per_page=10&sort=date":
                json.dumps({"versions": [first, third]}).encode(),
        }
        client = index.Registry()
        client.get = Mock(side_effect=payloads.__getitem__)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            index.sync(client, path)
            items = json.loads((path / "catalog.json").read_text())["plugins"]
            self.assertEqual(len(items), 1)
            self.assertEqual(items[0]["name"], "phone_info")
            self.assertEqual(items[0]["downloads"], 10)
            self.assertEqual(items[0]["versions"], [{"number":"1.0.0", "date":"2026-10-01"}])
            client.get.reset_mock()
            index.sync(client, path)
            self.assertEqual(client.get.call_count, 2)

    def test_unpublished_sdk_is_not_an_outage(self):
        client = index.Registry()
        detail = json.dumps({"errors": [{"detail": "crate `maui_plugin` does not exist"}]})
        for body in (detail, "{}"):
            client.get = Mock(side_effect=HTTPError("",404,"",{}, io.BytesIO(body.encode())))
            if body == detail:
                self.assertEqual(list(client.dependents()), [])
            else:
                with self.assertRaises(HTTPError):
                    list(client.dependents())

    def test_bad_checksum_or_incomplete_page_keeps_last_catalog(self):
        client = index.Registry()
        v = version("phone_info", 1, package())
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            target = path / "catalog.json"
            target.write_text("last successful snapshot")
            for responses in ([page([v],1), b"truncated"], [page([], 1)]):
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
        details = dict(summary, readme="# Phone", versions=[])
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
