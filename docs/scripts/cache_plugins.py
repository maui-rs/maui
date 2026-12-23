"""On-demand updates for packages in the published MAUI catalog."""

import argparse
import json
import logging
import os
import re
import sqlite3
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from pathlib import Path
from urllib.parse import parse_qs

from scripts.sync_plugins import CATALOG_SCHEMA, NAME, Registry

FRESH = 3600
RETRY = 300
MAX_PENDING = 16
ROUTE = re.compile(r"/plugin-api/packages/([a-zA-Z0-9_][a-zA-Z0-9_-]*)\.json")
CARD_FIELDS = ("name", "version", "published", "downloads", "publisher", "description", "license",
               "kind", "categories", "keywords", "platforms")


class PackageCache:
    """One worker shares the registry rate limit across readers and both languages."""

    def __init__(self, source, directory, *, registry=None, clock=time.time):
        self.source = source
        self.clock = clock
        self.registry = registry or Registry(timeout=8, attempts=1)
        self.lock = threading.Lock()
        self.worker = ThreadPoolExecutor(max_workers=1, thread_name_prefix="crates")
        self.pending = {}
        self.retry_at = {}
        self.signature = None
        directory.mkdir(parents=True, exist_ok=True)
        self.db = sqlite3.connect(directory / f"plugins-{CATALOG_SCHEMA}.sqlite3", check_same_thread=False)
        self.db.execute("""CREATE TABLE IF NOT EXISTS packages (
            name TEXT PRIMARY KEY, checked REAL NOT NULL, card TEXT NOT NULL, data TEXT NOT NULL
        )""")

    def close(self):
        self.worker.shutdown()
        self.db.close()

    def _catalog(self):
        # The publisher replaces the entire static tree atomically.
        path = self.source / "catalog.json"
        stat = path.stat()
        signature = stat.st_ino, stat.st_mtime_ns
        if self.signature == signature:
            return
        snapshot = json.loads(path.read_bytes())
        if snapshot["schema"] != CATALOG_SCHEMA:
            raise ValueError("Unexpected catalog schema")
        self.scanned = datetime.fromisoformat(snapshot["updated"]).timestamp()
        self.names = {p["name"] for p in snapshot["plugins"] if NAME.fullmatch(p["name"])}
        with self.db:
            self.db.execute("DELETE FROM packages WHERE checked <= ?", (self.scanned,))
            removed = [row for row in self.db.execute("SELECT name FROM packages") if row[0] not in self.names]
            self.db.executemany("DELETE FROM packages WHERE name = ?", removed)
        self.retry_at.clear()
        self.signature = signature

    def cards(self):
        # Listing the directory never queues an upstream request per card.
        with self.lock:
            self._catalog()
            return [json.loads(card) for card, in self.db.execute("SELECT card FROM packages")]

    def related(self, package):
        refs = set(package.get("content", {}).get("dependencies", []))
        refs.update(package.get("providers", {}).values())
        refs.add(package.get("implements"))
        with self.lock:
            return sorted(self.names & refs)

    def package(self, name, *, wait=6):
        with self.lock:
            self._catalog()
            if name not in self.names:
                return None
            saved = self.db.execute("SELECT checked, data FROM packages WHERE name = ?", (name,)).fetchone()
            if saved:
                checked, data = saved
            else:
                checked = self.scanned
                data = (self.source / "packages" / f"{name}.json").read_bytes()
            previous = json.loads(data)
            if previous["name"] != name:
                raise ValueError("Unexpected package name")
            now = self.clock()
            if now < checked + FRESH or now < self.retry_at.get(name, 0):
                return previous
            task = self.pending.get(name)
            if task is None:
                if len(self.pending) >= MAX_PENDING:
                    return previous
                task = self.worker.submit(self._refresh, previous, self.signature)
                self.pending[name] = task
        # No database lock while waiting for crates.io. A slow refresh continues
        # even when the caller has already received the last successful data.
        try:
            return task.result(timeout=wait) or previous
        except TimeoutError:
            return previous

    def _refresh(self, previous, signature):
        name = previous["name"]
        try:
            package = self.registry.refresh(previous)
            card = {key: package[key] for key in CARD_FIELDS}
            data = json.dumps(package, ensure_ascii=False, separators=(",", ":"))
            with self.lock:
                self._catalog()
                if signature != self.signature:
                    return None
                with self.db:
                    self.db.execute("INSERT OR REPLACE INTO packages VALUES (?, ?, ?, ?)",
                                    (name, self.clock(), json.dumps(card), data))
                self.retry_at.pop(name, None)
            return package
        except Exception:
            logging.exception("Could not refresh %s, keeping the last snapshot", name)
            with self.lock:
                self.retry_at[name] = self.clock() + RETRY
            return None
        finally:
            with self.lock:
                self.pending.pop(name, None)


def application(cache):
    def serve(environ, start_response):
        def respond(status, body=None):
            data = json.dumps(body, ensure_ascii=False, separators=(",", ":")).encode()
            start_response(status, [("Content-Type", "application/json; charset=utf-8"),
                                    ("Content-Length", str(len(data))),
                                    ("Cache-Control", "no-store")])
            return [data]

        path = environ["PATH_INFO"]
        if environ["REQUEST_METHOD"] != "GET":
            return respond("405 Method Not Allowed")
        try:
            if path == "/plugin-api/catalog.json":
                return respond("200 OK", cache.cards())
            match = ROUTE.fullmatch(path)
            package = cache.package(match[1]) if match else None
            if package is None:
                return respond("404 Not Found")
            # Avoid resending README, changelog and source for the rendered release.
            version = parse_qs(environ.get("QUERY_STRING", "")).get("version", [None])[0]
            if version == package["version"]:
                fields = ("name", "version", "downloadHistory", "versions")
                package = {k: package[k] for k in fields}
            elif version and (related := cache.related(package)):
                package = {**package, "related": related}
            return respond("200 OK", package)
        except (OSError, sqlite3.Error, KeyError, ValueError):
            logging.exception("Could not read the plugin snapshot")
            return respond("503 Service Unavailable")
    return serve


def create_app():
    root = Path(os.getenv("MAUI_PLUGIN_ROOT", "dist-plugins"))
    state = Path(os.getenv("MAUI_PLUGIN_CACHE", ".plugins/runtime"))
    return application(PackageCache(root / "plugin-data", state))


if __name__ == "__main__":
    from socketserver import ThreadingMixIn
    from wsgiref.simple_server import WSGIServer, make_server

    class LocalServer(ThreadingMixIn, WSGIServer):
        daemon_threads = True

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=4381)
    with make_server("127.0.0.1", parser.parse_args().port, create_app(), LocalServer) as server:
        server.serve_forever()
