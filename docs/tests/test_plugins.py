import hashlib
import io
import json
import tarfile
import tempfile
import unittest
from datetime import date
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
[package.metadata.maui]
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
                checksum=hashlib.sha256(archive).hexdigest(), created_at="2025-10-01T12:00:00Z",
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


def downloads(rows=(), extra=()):
    return json.dumps({
        "version_downloads": [{"version": v, "date": day, "downloads": n} for v, day, n in rows],
        "meta": {"extra_downloads": [{"date": day, "downloads": n} for day, n in extra]},
    }).encode()


def keyword_page(crates=(), total=None, cursor=None):
    return json.dumps({
        "crates": [dict(name=v["crate"], default_version=v["num"], downloads=50,
                        repository=v["repository"], yanked=v["yanked"]) for v in crates],
        "meta": {"total": len(crates) if total is None else total, "next_page": cursor},
    }).encode()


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
        releases = client.versions("widgets", {})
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
                client.versions("widgets", {})

    def test_daily_downloads_combine_versions_and_older_releases(self):
        client = index.Registry()
        first = version("widgets", 1, package())
        second = dict(first, id=2, num="1.0.1", downloads=0, created_at="2025-10-03T11:00:00Z")
        client.get = Mock(side_effect=[
            downloads([(2, "2025-10-03", 7), (1, "2025-10-03", 1), (1, "2025-10-01", 2)],
                      [("2025-10-01", 4), ("2025-10-03", 2)]),
            history([first, second], 2),
        ])
        data = client.statistics("widgets", 0, date(2025, 10, 4))
        self.assertEqual(client.get.call_args_list[0].args[0], f"{index.API}/widgets/downloads")
        self.assertEqual(data["downloadHistory"], {"start": "2025-10-01", "daily": [6, 0, 10, 0]})
        self.assertEqual([v["downloads"] for v in data["versions"]], [5, 7])
        self.assertEqual(data["downloads"], 16)

    def test_download_window_handles_new_and_inactive_packages(self):
        client = index.Registry()
        release = version("widgets", 1, package())
        client.get = Mock(side_effect=[downloads(), history([release]), downloads(), history([release])])
        new = client.statistics("widgets", 5, date(2025, 10, 1))
        self.assertEqual(new["downloadHistory"]["daily"], [0])
        old = client.statistics("widgets", 120, date(2026, 1, 10))
        self.assertEqual(old["downloads"], 120)
        self.assertEqual(old["downloadHistory"], {"start": "2025-10-13", "daily": [0] * 90})

    def test_invalid_downloads_are_rejected(self):
        client = index.Registry()
        day = "2025-10-02"
        for payload in [downloads([(1, day, 1)] * 2), downloads([], [(day, -1)]),
                        downloads([(1, day, 0.5)]), downloads([(1, "2025-10-04", 5)])]:
            client.get = Mock(return_value=payload)
            with self.assertRaises(ValueError):
                client.statistics("widgets", 0, date(2025, 10, 3))

    def test_requires_plugin_declaration_and_direct_runtime_dependency(self):
        for manifest in [
            package(plugin=False),
            package(dependencies='[dev-dependencies]\nmaui_plugin = "1"'),
            package(dependencies='[dependencies.maui_plugin]\noptional = true\nversion = "1"'),
            package(dependencies='[dependencies]\nother = "1"'),
        ]:
            self.assertIsNone(index.read_plugin(manifest, "phone_info", "1.0.0"))

    def test_libraries_can_use_a_dependency_or_an_exact_keyword(self):
        for declaration in [
            '[dependencies]\nmaui = "1"',
            '[package.metadata.maui]\n[dependencies]\nmaui = "1"',
            '[target.\'cfg(unix)\'.dependencies.framework]\npackage = "maui"\nversion = "1"',
        ]:
            data = package("widgets", declaration, plugin=False)
            entry = index.read_plugin(data, "widgets", "1.0.0")
            self.assertEqual(entry["kind"], "library")
            self.assertEqual(entry["sdk"], "1")
            self.assertEqual(entry["categories"], [])
            self.assertEqual(entry["platforms"], [])
        for metadata in ["", "[package.metadata.maui]"]:
            data = package("bindings", """keywords = ["maui", "ffi"]
categories = ["external-ffi-bindings", "external-ffi-bindings"]
""" + metadata, plugin=False)
            entry = index.read_plugin(data, "bindings", "1.0.0")
            self.assertEqual(entry["kind"], "library")
            self.assertIsNone(entry["sdk"])
            self.assertEqual(entry["categories"], ["external-ffi-bindings"])
            self.assertEqual(entry["keywords"], ["maui", "ffi"])

    def test_one_platform_list_for_libraries_and_services(self):
        for dependency, marker, kind in [
            ('[dependencies]\nmaui = "1"', '', "library"),
            ('keywords = ["maui"]', '', "library"),
            ('[dependencies]\nmaui_plugin = "1"', '[package.metadata.maui.plugin]', "service"),
            ('[dependencies]\nmaui_plugin = "1"\nmaui = "1"', '[package.metadata.maui.plugin.ios]', "service"),
        ]:
            base = dependency + "\n[package.metadata.maui]\n"
            with self.subTest(kind=kind, marker=marker):
                data = package("widgets", base + 'platforms = ["ios", "web"]\n' + marker, plugin=False)
                entry = index.read_plugin(data, "widgets", "1.0.0")
                self.assertEqual((entry["kind"], entry["platforms"]), (kind, ["ios", "web"]))
            for invalid in ('[]', '["weeb"]', '["ios", "ios"]', '[{}]', '"ios"'):
                with self.subTest(kind=kind, invalid=invalid):
                    data = package("widgets", base + f"platforms = {invalid}\n" + marker, plugin=False)
                    self.assertIsNone(index.read_plugin(data, "widgets", "1.0.0"))

    def test_service_can_omit_platforms_with_or_without_target_options(self):
        for marker, providers in [
            ('[package.metadata.maui.plugin]', {}),
            ('[package.metadata.maui.plugin.ohos]\nview = true', {}),
            ('[package.metadata.maui.plugin.ios]\ndefault-package = "phone_ios"', {"ios": "phone_ios"}),
        ]:
            with self.subTest(marker=marker):
                data = package(dependencies='[dependencies]\nmaui_plugin = "1"\n' + marker, plugin=False)
                entry = index.read_plugin(data, "phone_info", "1.0.0")
                self.assertEqual(entry["kind"], "service")
                self.assertEqual(entry["platforms"], [])
                self.assertEqual(entry["providers"], providers)

    def test_service_validates_platform_options(self):
        for settings in [
            '[package.metadata.maui.plugin.weeb]',
            '[package.metadata.maui.plugin]\nweb = 1',
            '[package.metadata.maui.plugin]\nplatforms = ["ios"]',
            'platforms = ["web"]\n[package.metadata.maui.plugin]\nplatforms = ["ios"]',
            'platforms = ["web"]\n[package.metadata.maui.plugin.ios]',
            'platforms = ["web"]\nplugin = true',
            'platforms = ["web"]\n[package.metadata.maui.plugin]\nweb = 1',
        ]:
            with self.subTest(settings=settings):
                header = 'keywords = ["maui"]\n[dependencies]\nmaui_plugin = "1"\n[package.metadata.maui]\n'
                data = package("widgets", header + settings, plugin=False)
                self.assertIsNone(index.read_plugin(data, "widgets", "1.0.0"))

    def test_an_app_with_a_library_target_is_not_a_directory_entry(self):
        base = 'keywords = ["maui"]\n[package.metadata.maui]\nplatforms = ["ios"]\n[dependencies]\nmaui = "1"'
        for bins, files in [
            ('\n[[bin]]\nname = "notes"\npath = "app.rs"', {"app.rs": "fn main() {}"}),
            ("", {"src/main.rs": "fn main() {}"}),
        ]:
            data = package("notes", base + bins, plugin=False, extra_files=files)
            self.assertIsNone(index.read_plugin(data, "notes", "1.0.0"))

    def test_excludes_apps_unrelated_crates_and_invalid_plugins(self):
        for declaration in [
            '[package.metadata.maui]',
            'keywords = ["maui-tools"]',
            'keywords = ["maui"]\n[package.metadata.maui]\nplatforms = ["web"]\n[package.metadata.maui.plugin]\n[dependencies]\nmaui = "1"',
            '[dependencies]\nmaui_plugin = "1"',
            '[dev-dependencies]\nmaui = "1"',
            '[build-dependencies]\nmaui = "1"',
            '[dependencies.maui]\noptional = true\nversion = "1"',
        ]:
            with self.subTest(declaration=declaration):
                data = package("widgets", declaration, plugin=False)
                self.assertIsNone(index.read_plugin(data, "widgets", "1.0.0"))

    def test_platform_implementation_and_api_crates(self):
        deps = '[dependencies]\nmaui_plugin = "1"'
        child = package("phone_ios", deps + """
[package.metadata.maui]
platforms = ["ios"]
[package.metadata.maui.plugin]
implements = "phone_info"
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
        library = package("widgets", '[dependencies]\nmaui = "2"', plugin=False)
        widgets = version("widgets", 4, library)
        first = version("phone_info", 1, data)
        other = version("host", 2, data)
        other["has_lib"] = False
        third = dict(first, id=3, crate="retired", yanked=True)
        payloads = {
            f"{index.API}/maui_plugin/reverse_dependencies?page=1&per_page=2": page([first, other], 4),
            f"{index.API}/maui_plugin/reverse_dependencies?page=2&per_page=2": page([third, first], 4),
            f"{index.API}/maui/reverse_dependencies?page=1&per_page=2": page([first, widgets], 2, "maui"),
            f"{index.API}?keyword=maui&per_page=2": keyword_page([first, widgets]),
            "https://static.crates.io/crates/widgets/widgets-1.0.0.crate": library,
            f"{index.API}/widgets/downloads": downloads(),
            f"{index.API}/phone_info/downloads": downloads(),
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
                             [("widgets", "library", "2"), ("phone_info", "service", "1")])
            self.assertEqual(items[1]["downloads"], 10)
            self.assertEqual(items[1]["versions"][0]["downloads"], 5)
            self.assertEqual(client.get.call_count, len(payloads))
            client.get.reset_mock()
            today = index.datetime.now(index.timezone.utc).date().isoformat()
            payloads[f"{index.API}/phone_info/downloads"] = downloads([(1, today, 3)])
            payloads[f"{index.API}/phone_info/versions?per_page=2&sort=date"] = history([
                dict(first, downloads=12)
            ])
            index.sync(client, path)
            refreshed = json.loads((path / "catalog.json").read_text())["plugins"]
            self.assertEqual(refreshed[1]["versions"][0]["downloads"], 12)
            self.assertEqual(refreshed[1]["downloadHistory"]["daily"][-1], 3)
            self.assertEqual(client.get.call_count, 8)
            self.assertTrue(all(not call.args[0].endswith(".crate") for call in client.get.call_args_list))

    def test_keyword_scan_uses_default_release_and_excludes_framework_packages(self):
        client = index.Registry()
        name = "maui_router"
        library = package(name, 'keywords = ["maui"]', plugin=False)
        router = version(name, 1, library)
        core = dict(router, id=2, crate="maui_http_client", repository=index.FRAMEWORK_REPO + ".git/")
        binary = dict(router, id=3, crate="app", has_lib=False)
        yanked = dict(router, id=4, crate="retired", yanked=True)
        cursor = "?keyword=maui&per_page=100&seek=abc"
        payloads = {
            f"{index.API}/maui_plugin/reverse_dependencies?page=1&per_page=100": page([], 0),
            f"{index.API}/maui/reverse_dependencies?page=1&per_page=100": page([core], 1, "maui"),
            f"{index.API}?keyword=maui&per_page=100": keyword_page([core, yanked], 4, cursor),
            f"{index.API}{cursor}": keyword_page([binary, router], 4),
            f"{index.API}/app/1.0.0": json.dumps({"version": binary}),
            f"{index.API}/{name}/1.0.0": json.dumps({"version": router}),
            f"https://static.crates.io/crates/{name}/{name}-1.0.0.crate": library,
            f"{index.API}/{name}/downloads": downloads(),
            f"{index.API}/{name}/versions?per_page=100&sort=date": history([router]),
        }
        client.get = Mock(side_effect=payloads.__getitem__)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            index.sync(client, path)
            result = json.loads((path / "catalog.json").read_text())
            self.assertEqual(result["schema"], index.CATALOG_SCHEMA)
            self.assertEqual([p["name"] for p in result["plugins"]], [name])
            self.assertIsNone(result["plugins"][0]["sdk"])
            self.assertEqual(result["plugins"][0]["downloads"], 50)
            self.assertEqual(client.get.call_count, len(payloads))

    def test_unpublished_sdk_is_not_an_outage(self):
        client = index.Registry()
        detail = json.dumps({"errors": [{"detail": "crate `maui_plugin` does not exist"}]})
        available = version("widgets", 1, package())
        client.get = Mock(side_effect=[
            HTTPError("", 404, "", {}, io.BytesIO(detail.encode())),
            page([available], 1, "maui"), keyword_page(),
        ])
        self.assertEqual(list(client.candidates()), [(available, 10)])
        client.get = Mock(side_effect=HTTPError("", 404, "", {}, io.BytesIO(b"{}")))
        with self.assertRaises(HTTPError):
            list(client.candidates())

    def test_release_changes_between_scans(self):
        client = index.Registry()
        older = version("controls", 1, package())
        newer = dict(older, id=2, num="1.0.1")
        for first, second in [(older, newer), (newer, older)]:
            client.get = Mock(side_effect=[page([first], 1), page([second], 1, "maui"), keyword_page()])
            self.assertEqual(list(client.candidates()), [(newer, 20)])

    def test_yanked_release_does_not_hide_a_valid_candidate(self):
        client = index.Registry()
        valid = version("controls", 1, package())
        yanked = dict(valid, id=2, num="1.0.1", yanked=True)
        client.get = Mock(side_effect=[
            page([valid], 1), page([yanked], 1, "maui"), keyword_page([valid]),
        ])
        self.assertEqual(list(client.candidates()), [(valid, 10)])

    def test_bad_checksum_or_incomplete_page_keeps_last_catalog(self):
        client = index.Registry()
        v = version("phone_info", 1, package())
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            target = path / "catalog.json"
            target.write_text("last successful snapshot")
            for responses in (
                [page([v], 1), page([], 0, "maui"), keyword_page(), b"truncated"],
                [page([], 0), page([], 0, "maui"), keyword_page([], 1)],
                [page([v], 1), page([], 0, "maui"), keyword_page([v, v])],
                [page([v], 1), page([], 0, "maui"), keyword_page([v], 2, "https://example.org")],
                [page([], 0), page([], 0, "maui"), keyword_page([v], 2), json.dumps({"version": v})],
                [page([], 0), page([], 0, "maui"), keyword_page([v]), json.dumps({"version": dict(v, crate="other")})],
                [page([], 1)],
                [page([v], 1), page([], 1, "maui")],
            ):
                client.get = Mock(side_effect=responses)
                with self.assertRaises(ValueError):
                    index.sync(client, path)
                self.assertEqual(target.read_text(), "last successful snapshot")

    def test_empty_scan_does_not_unpublish_previous_plugins(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            old = {"plugins": [{"name": "phone_info"}]}
            index.save(path / "catalog.json", old)
            with self.assertRaisesRegex(ValueError, "empty scan"):
                index.sync(Mock(candidates=lambda: iter(())), path)
            self.assertEqual(json.loads((path / "catalog.json").read_text()), old)

    def test_rebuild_reuses_exact_published_data_or_keeps_previous_snapshot(self):
        summary = {"name": "phone_info", "version": "1.0.0"}
        details = dict(summary, readme="# Phone", versions=[], content={"changelog": "Release"},
                       downloadHistory={"start": "2026-10-01", "daily": [8]})
        manifest = {"schema": index.CATALOG_SCHEMA, "updated": "2026-10-01T12:00:00Z", "plugins": [summary]}
        files = {"catalog.json": manifest, "packages/phone_info.json": details}
        fetch = Mock(side_effect=lambda path: json.dumps(files[path]))
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            self.assertTrue(index.restore_published(path, fetch))
            target = path / "catalog.json"
            snapshot = target.read_bytes()
            self.assertEqual(json.loads(snapshot), dict(manifest, plugins=[details]))
            fetch.reset_mock()
            self.assertTrue(index.restore_published(path, fetch))
            fetch.assert_called_once_with("catalog.json")
            with patch.dict(manifest, schema=index.CATALOG_SCHEMA - 1):
                self.assertFalse(index.restore_published(path, fetch))
                self.assertEqual(target.read_bytes(), snapshot)
            manifest["updated"] = "2026-10-02T00:00:00Z"
            details["version"] = "2.0.0"
            with self.assertRaisesRegex(ValueError, "changed during download"):
                index.restore_published(path, fetch)
            self.assertEqual(target.read_bytes(), snapshot)
