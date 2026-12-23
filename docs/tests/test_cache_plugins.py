import json
import tempfile
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest.mock import Mock
from wsgiref.util import setup_testing_defaults

from scripts import cache_plugins as api
from scripts import sync_plugins as index
from test_plugins import downloads, history, package, version


class PluginCacheTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.source = root / "public"
        self.directory = root / "cache"
        (self.source / "packages").mkdir(parents=True)
        self.now = 1782864000  # 2026-07-01 UTC
        self.registry = Mock()
        self.data = dict(name="phone_info", version="1.0.0", downloads=1, publisher="user",
                         kind="service",
                         categories=["os"], keywords=["device"], platforms=["ios"],
                         description="First", license="MIT", published="2025-10-01",
                         readme="# First", content={}, versions=[], downloadHistory={})
        self.catalog = dict(schema=index.CATALOG_SCHEMA, updated="2026-07-01T00:00:00Z",
                            plugins=[{"name": "phone_info"}])
        index.save(self.source / "catalog.json", self.catalog)
        index.save(self.source / "packages/phone_info.json", self.data)
        self.start()

    def start(self):
        self.cache = api.PackageCache(self.source, self.directory, registry=self.registry, clock=lambda: self.now)
        self.addCleanup(self.cache.close)
        self.app = api.application(self.cache)

    def get(self, path="/plugin-api/packages/phone_info.json", query="", method="GET"):
        env = {"PATH_INFO": path, "QUERY_STRING": query, "REQUEST_METHOD": method}
        setup_testing_defaults(env)
        callback = Mock()
        result = self.app(env, callback)
        return callback.call_args.args[0], json.loads(b"".join(result))

    def test_hourly_per_package_refresh_survives_restart_and_network_failure(self):
        self.now += api.FRESH - 1
        self.assertEqual(self.get(), ("200 OK", self.data))
        self.registry.refresh.assert_not_called()
        self.now += 1
        current = dict(self.data, downloads=20, version="1.1.0", platforms=["web"], readme="# New release")
        self.registry.refresh.return_value = current
        self.assertEqual(self.get(query="version=1.0.0")[1], current)
        compact = self.get(query="version=1.1.0")[1]
        self.assertNotIn("content", compact)
        self.assertEqual(set(compact), {"name", "version", "downloadHistory", "versions"})
        self.start()
        self.assertEqual(self.get()[1], current)
        cards = self.get("/plugin-api/catalog.json")[1]
        self.assertEqual(cards[0]["downloads"], 20)
        self.assertNotIn("readme", cards[0])
        for key in ("kind", "categories", "keywords", "platforms"):
            self.assertEqual(cards[0][key], current[key])
        self.registry.refresh.assert_called_once()
        self.now += api.FRESH
        self.registry.refresh.side_effect = TimeoutError()
        with self.assertLogs(level="ERROR"):
            self.assertEqual(self.get()[1], current)
        self.assertEqual(self.get()[1], current)
        self.assertEqual(self.registry.refresh.call_count, 2)
        self.now += api.RETRY
        self.registry.refresh.side_effect = None
        self.get()
        self.assertEqual(self.registry.refresh.call_count, 3)

    def test_new_release_links_to_other_packages_in_the_directory(self):
        self.catalog["plugins"].extend([{"name": "widgets"}, {"name": "info_platform"}])
        index.save(self.source / "catalog.json", self.catalog)
        self.now += api.FRESH
        self.registry.refresh.return_value = dict(
            self.data, version="1.1.0", content={"dependencies": ["serde", "widgets"]},
            providers={"ios": "info_platform"}, implements="other_api",
        )
        update = self.get(query="version=1.0.0")[1]
        self.assertEqual(update["related"], ["info_platform", "widgets"])
        self.assertNotIn("related", self.get(query="version=1.1.0")[1])

    def test_cache_is_not_an_open_registry_proxy(self):
        self.now += api.FRESH
        for name in ["unlisted", "other/name", "../phone_info", "", "a%2Fb", "phone_info.json"]:
            self.assertEqual(self.get(f"/plugin-api/packages/{name}.json")[0], "404 Not Found")
        self.assertEqual(self.get(method="POST")[0], "405 Method Not Allowed")
        self.assertEqual(self.get("/plugin-api/catalog.json")[1], [])
        self.registry.refresh.assert_not_called()

    def test_concurrent_readers_and_atomic_deployment(self):
        entered, finish = threading.Event(), threading.Event()

        def blocked(previous):
            entered.set()
            finish.wait(3)
            return dict(previous, downloads=44)

        self.now += api.FRESH
        self.registry.refresh.side_effect = blocked
        with ThreadPoolExecutor() as pool:
            first = pool.submit(self.cache.package, "phone_info")
            self.assertTrue(entered.wait(2))
            try:
                self.assertEqual(self.cache.package("phone_info", wait=0), self.data)
                self.assertEqual(self.cache.cards(), [])
                index.save(self.source / "catalog.json", dict(self.catalog, plugins=[]))
            finally:
                finish.set()
            self.assertEqual(first.result(2), self.data)
        self.assertEqual(self.get()[0], "404 Not Found")
        self.assertEqual(self.cache.cards(), [])
        self.registry.refresh.assert_called_once()

    def test_registry_extracts_an_archive_only_for_a_new_version(self):
        archive = package(extra_files={"CHANGELOG-ZH.md": "# 更新", "docs/README-ZH.md": "# 中文"})
        release = version("phone_info", 1, archive)
        metadata = dict(crate=dict(name="phone_info", default_version="1.0.0", yanked=False, downloads=7),
                        versions=[release])
        registry = index.Registry()
        requests = [json.dumps(metadata), downloads(), history([release])]
        registry.get = Mock(side_effect=requests + [archive] + requests)
        entry = registry.refresh(dict(self.data, version="0.9.0"))
        self.assertEqual(entry["content"]["changelogZh"], "# 更新")
        self.assertEqual(entry["content"]["readmeZh"], "# 中文")
        self.assertEqual(entry["version"], "1.0.0")
        self.assertEqual(registry.refresh(entry), entry)
        self.assertEqual(sum(call.args[0].endswith(".crate") for call in registry.get.call_args_list), 1)

    def test_refresh_refuses_yanked_or_inconsistent_metadata(self):
        registry = index.Registry()
        registry.get = Mock(return_value=json.dumps({"crate": {
            "name": "phone_info", "default_version": "1.1.0", "yanked": True,
        }}))
        with self.assertRaises(ValueError):
            registry.refresh(self.data)
