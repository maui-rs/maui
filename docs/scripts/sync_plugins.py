"""Build MAUI's static plugin catalog from published Cargo package manifests."""

import argparse
import hashlib
import io
import json
import re
import tarfile
import time
import tomllib
from collections import Counter
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

SERVICE_SDK = "maui_plugin"
MAUI_SDK = "maui"
FRAMEWORK_REPO = "https://github.com/maui-rs/maui"
CATALOG_SCHEMA = 6
PLATFORMS = frozenset(json.loads(Path(__file__).with_name("plugin-platforms.json").read_bytes()))
DOWNLOAD_DAYS = 90
API = "https://crates.io/api/v1/crates"
DATA = Path(__file__).resolve().parents[1] / ".plugins"
AGENT = "maui-docs (https://github.com/maui-rs/maui)"
MAX_ARCHIVE = 64 * 1024 * 1024
MAX_TEXT = 512 * 1024
PAGE = 100
NAME = re.compile(r"[a-zA-Z0-9_][a-zA-Z0-9_-]*")
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?")


def framework_package(record):
    repository = (record.get("repository") or "").lower().rstrip("/").removesuffix(".git")
    return repository == FRAMEWORK_REPO


class Registry:
    def __init__(self, *, timeout=40, attempts=4):
        self.next_request = 0
        self.timeout = timeout
        self.attempts = attempts

    def get(self, url):
        for attempt in range(self.attempts):
            time.sleep(max(0, self.next_request - time.monotonic()))
            self.next_request = time.monotonic() + 1.1
            try:
                with urlopen(Request(url, headers={"User-Agent": AGENT}), timeout=self.timeout) as response:
                    data = response.read(MAX_ARCHIVE + 1)
                if len(data) > MAX_ARCHIVE:
                    raise ValueError("Registry response exceeds size limit")
                return data
            except (HTTPError, URLError, TimeoutError, ConnectionError) as error:
                delay = 2 ** (attempt + 1)
                if isinstance(error, HTTPError):
                    if error.code not in (408, 429, 500, 502, 503, 504):
                        raise
                    retry = error.headers.get("Retry-After", "")
                    if retry.isdecimal():
                        delay = max(delay, int(retry))
                self.next_request = time.monotonic() + delay
                if attempt + 1 == self.attempts:
                    raise

    def candidates(self):
        # Resolve each crate once, even if it appears in all three indexes.
        candidates = {}

        def include(version, downloads):
            if version["yanked"] or not version["has_lib"] or framework_package(version):
                return
            name = version["crate"]
            current = candidates.get(name)
            if current is None or version["id"] > current[0]["id"]:
                candidates[name] = (version, downloads)

        for sdk in (SERVICE_SDK, MAUI_SDK):
            for version, downloads in self._dependents(sdk):
                include(version, downloads)

        query = f"?keyword=maui&per_page={PAGE}"
        tagged = set()
        for crate in self._records(API, query, "crates"):
            name, num = crate["name"], crate["default_version"]
            if not NAME.fullmatch(name) or not VERSION.fullmatch(num) or name in tagged:
                raise ValueError("Invalid or duplicate crates.io keyword record")
            tagged.add(name)
            current = candidates.get(name)
            if crate["yanked"] or framework_package(crate) or (current and current[0]["num"] == num):
                continue
            version = json.loads(self.get(f"{API}/{name}/{num}"))["version"]
            if version["crate"] != name or version["num"] != num:
                raise ValueError(f"Unexpected release for {name} {num}")
            include(version, crate["downloads"])
        yield from candidates.values()

    def _records(self, base, query, key):
        # Both keyword search and version history paginate with seek cursors.
        seen = set()
        count = 0
        while query is not None:
            if not query.startswith("?") or query in seen:
                raise ValueError(f"Invalid {key} cursor")
            seen.add(query)
            payload = json.loads(self.get(base + query))
            rows = payload[key]
            meta = payload["meta"]
            count += len(rows)
            if not rows and (count or meta["total"] or meta["next_page"]):
                raise ValueError(f"Empty {key} page")
            yield from rows
            query = meta["next_page"]
        if count != meta["total"]:
            raise ValueError(f"Incomplete {key} response")

    def _dependents(self, sdk):
        page = 1
        while True:
            url = f"{API}/{sdk}/reverse_dependencies?page={page}&per_page={PAGE}"
            try:
                response = json.loads(self.get(url))
            except HTTPError as error:
                if page == 1 and error.code == 404:
                    errors = json.load(error).get("errors", [])
                    if any(e.get("detail") == f"crate `{sdk}` does not exist" for e in errors):
                        print(f"{sdk} has not been published on crates.io.")
                        return
                raise
            versions = {v["id"]: v for v in response["versions"]}
            rows = response["dependencies"]
            total = response["meta"]["total"]
            if not rows and total:
                raise ValueError("Incomplete reverse dependencies page")
            for dep in rows:
                version = versions[dep["version_id"]]
                name, num = version["crate"], version["num"]
                if dep["crate_id"] != sdk or not NAME.fullmatch(name) or not VERSION.fullmatch(num):
                    raise ValueError("Unexpected crates.io dependency record")
                yield version, dep["downloads"]
            if (page - 1) * PAGE + len(rows) >= total:
                break
            if len(rows) != PAGE:
                raise ValueError("Truncated reverse dependencies page")
            page += 1

    def release(self, version):
        name, num = version["crate"], version["num"]
        checksum = version["checksum"]
        if not re.fullmatch("[a-f0-9]{64}", checksum):
            raise ValueError("Invalid checksum from crates.io")
        archive = self.get(f"https://static.crates.io/crates/{name}/{name}-{num}.crate")
        if hashlib.sha256(archive).hexdigest() != checksum:
            raise ValueError(f"Checksum mismatch for {name} {num}")
        return read_plugin(archive, name, num)

    def refresh(self, previous):
        """Refresh a listed package. A published version's files are immutable."""
        name = previous["name"]
        response = json.loads(self.get(f"{API}/{name}"))
        crate = response["crate"]
        num = crate["default_version"]
        if crate["name"] != name or not VERSION.fullmatch(num) or crate["yanked"] or framework_package(crate):
            raise ValueError(f"Unexpected registry entry for {name}")
        stats = self.statistics(name, crate["downloads"], datetime.now(timezone.utc).date())
        if not any(v["number"] == num and not v["yanked"] for v in stats["versions"]):
            raise ValueError(f"Inconsistent release history for {name}")
        if num == previous["version"]:
            return {**previous, **stats}

        version = next((v for v in (response.get("versions") or []) if v["num"] == num), None)
        if version is None:
            version = json.loads(self.get(f"{API}/{name}/{num}"))["version"]
        if (version["crate"] != name or version["num"] != num or version["yanked"]
                or not version["has_lib"] or framework_package(version)):
            raise ValueError(f"Unexpected release for {name} {num}")
        manifest = self.release(version)
        if not manifest:
            raise ValueError(f"Release no longer meets directory rules: {name} {num}")
        return package_data(version, manifest, stats)

    def statistics(self, name, total, today):
        # crates.io splits the latest five versions from the sum of all older ones.
        payload = json.loads(self.get(f"{API}/{name}/downloads"))
        daily = Counter()
        recent = Counter()
        seen = set()
        for rows, individual in [(payload["version_downloads"], True),
                                 (payload["meta"]["extra_downloads"], False)]:
            for row in rows:
                day = date.fromisoformat(row["date"])
                count = row["downloads"]
                release = row["version"] if individual else None
                if (type(count) is not int or count < 0 or day > today
                        or (individual and type(release) is not int) or (day, release) in seen):
                    raise ValueError(f"Invalid or duplicate download record for {name}")
                seen.add((day, release))
                daily[day] += count
                if individual:
                    recent[release] += count

        versions = self.versions(name, recent)
        first = min(date.fromisoformat(v["date"]) for v in versions)
        start = max(first, today - timedelta(days=DOWNLOAD_DAYS - 1))
        if first > today or (daily and min(daily) < first):
            raise ValueError(f"Inconsistent release and download dates for {name}")
        counts = [daily[start + timedelta(days=i)] for i in range((today - start).days + 1)]
        # The cumulative counters can lag the daily feed. Never add overlapping counts.
        return {
            "downloads": max(total, sum(counts), sum(v["downloads"] for v in versions)),
            "versions": versions,
            "downloadHistory": {"start": start.isoformat(), "daily": counts},
        }

    def versions(self, name, recent):
        base = f"{API}/{name}/versions"
        query = f"?per_page={PAGE}&sort=date"
        releases = {}
        for version in self._records(base, query, "versions"):
            num = version["num"]
            if version["crate"] != name or not VERSION.fullmatch(num) or num in releases:
                raise ValueError(f"Invalid or duplicate release for {name}")
            releases[num] = {
                "number": num, "date": version["created_at"][:10],
                "rust": version["rust_version"],
                "downloads": max(version["downloads"], recent.get(version["id"], 0)),
                "yanked": version["yanked"],
            }
        if not releases:
            raise ValueError(f"No releases for {name}")
        return list(releases.values())


def runtime_dependencies(manifest):
    # A dependency may be renamed or scoped to a target.
    for table in [manifest, *manifest.get("target", {}).values()]:
        for key, spec in table.get("dependencies", {}).items():
            if isinstance(spec, str):
                spec = {"version": spec}
            yield spec.get("package", key), spec


def read_plugin(data, name, num):
    # Never unpack, build or run published crates. Read bounded regular files only.
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        files = {}
        for i, member in enumerate(tar):
            if i > 50000 or member.offset_data + member.size > 256 * 1024 * 1024:
                raise ValueError(f"Package too large: {name}")
            if member.isfile() and member.size <= MAX_TEXT:
                files[member.name] = member

        def read(path):
            entry = files.get(f"{name}-{num}/{path}")
            return tar.extractfile(entry).read().decode("utf-8", errors="replace") if entry else ""

        manifest = tomllib.loads(read("Cargo.toml"))
        package = manifest.get("package", {})
        if package.get("name") != name or package.get("version") != num:
            raise ValueError(f"Unexpected package manifest for {name}")
        metadata = package.get("metadata", {})
        maui = metadata.get("maui", {}) if isinstance(metadata, dict) else None
        if not isinstance(maui, dict):
            return None
        keywords = list(dict.fromkeys(package.get("keywords", [])))
        dependencies = list(runtime_dependencies(manifest))
        platforms = maui.get("platforms", [])
        if "platforms" in maui and (
            not isinstance(platforms, list) or not platforms
            or not all(isinstance(p, str) and p in PLATFORMS for p in platforms)
            or len(set(platforms)) != len(platforms)
        ):
            return None
        if "plugin" in maui:
            # An empty table registers a Rust service with no per-platform options.
            plugin = maui["plugin"]
            if not platforms or not isinstance(plugin, dict):
                return None
            if set(plugin) - {"implements", "api-package", *platforms}:
                return None
            if any(not isinstance(plugin[p], dict) for p in platforms if p in plugin):
                return None
            kind = "service"
            sdk_name = SERVICE_SDK
        else:
            # Published manifests have explicit binary targets. Unnormalized ones
            # can also use Cargo's default executable alongside the mobile library.
            main = package.get("autobins", True) and f"{name}-{num}/src/main.rs" in files
            if "maui" in metadata and (manifest.get("bin") or main):
                return None
            kind = "library"
            plugin = {}
            sdk_name = MAUI_SDK
        sdk = next((spec.get("version") for dep, spec in dependencies
                    if dep == sdk_name and not spec.get("optional")), None)
        tagged_library = kind == "library" and any(k.lower() == "maui" for k in keywords)
        if not sdk and not tagged_library:
            return None
        readme = package.get("readme", "README.md")
        readme = readme.removeprefix("./") if isinstance(readme, str) else ""
        content = {
            "readmeZh": read(str(Path(readme).parent / "README-ZH.md")) if readme else "",
            "changelog": read("CHANGELOG.md"),
            "changelogZh": read("CHANGELOG-ZH.md"),
            "dependencies": sorted({dep for dep, _ in dependencies if NAME.fullmatch(dep)}),
        }
        # Cargo's published manifest includes the paths of packaged example targets.
        for example in manifest.get("example", []):
            path = example.get("path", "").removeprefix("./")
            if path.endswith(".rs") and (source := read(path).strip()):
                content["example"] = {"path": path, "source": source}
                break
        providers = {}
        for platform in platforms:
            config = plugin.get(platform)
            if isinstance(config, dict) and isinstance(config.get("default-package"), str):
                providers[platform] = config["default-package"]
        return {
            "kind": kind,
            "platforms": platforms,
            "sdk": sdk,
            "implements": plugin.get("implements") if isinstance(plugin.get("implements"), str) else None,
            "providers": providers,
            "keywords": keywords,
            "categories": list(dict.fromkeys(package.get("categories", []))),
            "readme": read(readme) if readme else "",
            "content": content,
        }


def save(path, data):
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    temp.replace(path)


def package_data(version, manifest, statistics):
    return {
        **manifest, **statistics,
        "publisher": (version.get("published_by") or {}).get("login"),
        "name": version["crate"], "version": version["num"],
        "published": version["created_at"][:10],
        "description": version["description"] or "",
        "license": version["license"], "rust": version["rust_version"],
        "repository": version["repository"], "homepage": version["homepage"],
        "documentation": version["documentation"],
    }


def sync(registry, directory):
    cache = directory / "releases"
    cache.mkdir(parents=True, exist_ok=True)
    output = directory / "catalog.json"
    plugins = []
    live = set()
    for version, downloads in registry.candidates():
        name, num = version["crate"], version["num"]
        key = hashlib.sha256(f"{CATALOG_SCHEMA}:{name}:{num}:{version['checksum']}".encode()).hexdigest()
        path = cache / f"{key}.json"
        live.add(path)
        if path.exists():
            manifest = json.loads(path.read_text(encoding="utf-8"))
        else:
            manifest = registry.release(version)
            save(path, manifest)
        if manifest:
            stats = registry.statistics(name, downloads, datetime.now(timezone.utc).date())
            plugins.append(package_data(version, manifest, stats))
    plugins.sort(key=lambda p: (-p["downloads"], p["name"]))
    if not plugins and output.exists() and json.loads(output.read_bytes())["plugins"]:
        raise ValueError("Refusing to replace a populated catalog with an empty scan")
    save(output, {"schema": CATALOG_SCHEMA, "updated": datetime.now(timezone.utc).isoformat(),
                  "plugins": plugins})
    for stale in cache.glob("*.json"):
        if stale not in live:
            stale.unlink()
    print(f"Catalog entries: {len(plugins)}. Candidate libraries: {len(live)}.")


def restore_published(directory, fetch):
    """Rebuild the plugin UI from the last live snapshot, even after a CI cache miss."""
    directory.mkdir(parents=True, exist_ok=True)
    output = directory / "catalog.json"
    manifest = json.loads(fetch("catalog.json"))
    if manifest.get("schema") != CATALOG_SCHEMA:
        return False
    updated = manifest["updated"]
    datetime.fromisoformat(updated)
    if output.exists():
        previous = json.loads(output.read_bytes())
        if previous.get("schema") == CATALOG_SCHEMA and previous["updated"] == updated:
            return True
    plugins = []
    for summary in manifest["plugins"]:
        name = summary["name"]
        if not NAME.fullmatch(name):
            raise ValueError("Invalid published plugin name")
        package = json.loads(fetch(f"packages/{name}.json"))
        details = ("readme", "versions", "content", "downloadHistory")
        if {k: v for k, v in package.items() if k not in details} != summary:
            raise ValueError(f"Published plugin metadata changed during download: {name}")
        plugins.append(package)
    save(output, {**manifest, "plugins": plugins})
    return True


def published_file(path):
    url = "https://maui.rs/plugin-data/" + path
    with urlopen(Request(url, headers={"User-Agent": AGENT}), timeout=30) as response:
        return response.read()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--published", action="store_true", help="Reuse the current maui.rs catalog")
    if not parser.parse_args().published or not restore_published(DATA, published_file):
        sync(Registry(), DATA)
