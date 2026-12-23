"""Build MAUI's static plugin catalog from published Cargo package manifests."""

import argparse
import hashlib
import io
import json
import re
import tarfile
import time
import tomllib
from datetime import datetime, timezone
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

SERVICE_SDK = "maui_plugin"
UI_SDK = "maui"
API = "https://crates.io/api/v1/crates"
DATA = Path(__file__).resolve().parents[1] / ".plugins"
AGENT = "maui-docs (https://github.com/maui-rs/maui)"
MAX_ARCHIVE = 64 * 1024 * 1024
MAX_TEXT = 512 * 1024
PAGE = 100
NAME = re.compile(r"[a-zA-Z0-9_][a-zA-Z0-9_-]*")
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?")


class Registry:
    def __init__(self):
        self.next_request = 0

    def get(self, url):
        for attempt in range(4):
            time.sleep(max(0, self.next_request - time.monotonic()))
            self.next_request = time.monotonic() + 1.1
            try:
                with urlopen(Request(url, headers={"User-Agent": AGENT}), timeout=40) as response:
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
                if attempt == 3:
                    raise
                self.next_request = time.monotonic() + delay

    def dependents(self):
        # One crate can depend on both SDKs. Fetch its archive only once, even
        # when a release lands between the two paginated registry queries.
        candidates = {}
        for sdk in (SERVICE_SDK, UI_SDK):
            for version, downloads in self._dependents(sdk):
                name = version["crate"]
                current = candidates.get(name)
                if current is None or version["id"] > current[0]["id"]:
                    candidates[name] = (version, downloads)
        yield from candidates.values()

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
                if version["yanked"] or not version["has_lib"]:
                    continue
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

    def versions(self, name):
        base = f"{API}/{name}/versions"
        query = f"?per_page={PAGE}&sort=date"
        releases = {}
        while query:
            payload = json.loads(self.get(base + query))
            meta = payload["meta"]
            if not payload["versions"]:
                raise ValueError(f"Empty release page for {name}")
            for version in payload["versions"]:
                num = version["num"]
                if version["crate"] != name or not VERSION.fullmatch(num) or num in releases:
                    raise ValueError(f"Invalid or duplicate release for {name}")
                releases[num] = {
                    "number": num, "date": version["created_at"][:10],
                    "rust": version["rust_version"], "downloads": version["downloads"],
                    "yanked": version["yanked"],
                }
            # crates.io uses a seek cursor for releases, not page numbers.
            query = meta["next_page"]
            if query is not None and not query.startswith("?"):
                raise ValueError(f"Invalid release cursor for {name}")
        if len(releases) != meta["total"]:
            raise ValueError(f"Incomplete release history for {name}")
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
        maui = metadata.get("maui") if isinstance(metadata, dict) else None
        if not isinstance(maui, dict):
            return None
        if "plugin" in maui:
            # A service can also use MAUI views. Its platform contract takes precedence.
            kind = "service"
            plugin = maui["plugin"]
            platforms = plugin.get("platforms") if isinstance(plugin, dict) else None
            if not isinstance(platforms, list) or not platforms:
                return None
            if not all(isinstance(p, str) and re.fullmatch("[a-z][a-z0-9-]{0,39}", p) for p in platforms):
                return None
            sdk_name = SERVICE_SDK
        elif maui.get("kind") == "ui":
            kind = "ui"
            plugin = {}
            platforms = []
            sdk_name = UI_SDK
        else:
            return None
        dependencies = list(runtime_dependencies(manifest))
        sdk = next((spec.get("version") for dep, spec in dependencies
                    if dep == sdk_name and not spec.get("optional")), None)
        if not sdk:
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
            "platforms": list(dict.fromkeys(platforms)),
            "sdk": sdk,
            "implements": plugin.get("implements") if isinstance(plugin.get("implements"), str) else None,
            "providers": providers,
            "keywords": package.get("keywords", []),
            "readme": read(readme) if readme else "",
            "content": content,
        }


def save(path, data):
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    temp.replace(path)


def sync(registry, directory):
    cache = directory / "releases"
    cache.mkdir(parents=True, exist_ok=True)
    output = directory / "catalog.json"
    plugins = []
    live = set()
    for version, downloads in registry.dependents():
        name, num = version["crate"], version["num"]
        key = hashlib.sha256(f"3:{name}:{num}:{version['checksum']}".encode()).hexdigest()
        path = cache / f"{key}.json"
        live.add(path)
        if path.exists():
            manifest = json.loads(path.read_text(encoding="utf-8"))
        else:
            manifest = registry.release(version)
            save(path, manifest)
        if manifest:
            plugins.append({
                **manifest,
                # Downloads and yank status can change without a new package.
                "versions": registry.versions(name),
                "publisher": (version.get("published_by") or {}).get("login"),
                "name": name, "version": num, "downloads": downloads,
                "published": version["created_at"][:10],
                "description": version["description"] or "",
                "license": version["license"], "rust": version["rust_version"],
                "repository": version["repository"], "homepage": version["homepage"],
                "documentation": version["documentation"],
            })
    plugins.sort(key=lambda p: (-p["downloads"], p["name"]))
    if not plugins and output.exists() and json.loads(output.read_bytes())["plugins"]:
        raise ValueError("Refusing to replace a populated catalog with an empty scan")
    save(output, {"updated": datetime.now(timezone.utc).isoformat(), "plugins": plugins})
    for stale in cache.glob("*.json"):
        if stale not in live:
            stale.unlink()
    print(f"Indexed {len(plugins)} plugins from {len(live)} dependent libraries.")


def restore_published(directory, fetch):
    """Rebuild the plugin UI from the last live snapshot, even after a CI cache miss."""
    directory.mkdir(parents=True, exist_ok=True)
    output = directory / "catalog.json"
    manifest = json.loads(fetch("catalog.json"))
    updated = manifest["updated"]
    datetime.fromisoformat(updated)
    if output.exists():
        previous = json.loads(output.read_bytes())
        if previous["updated"] == updated:
            return
    plugins = []
    for summary in manifest["plugins"]:
        name = summary["name"]
        if not NAME.fullmatch(name):
            raise ValueError("Invalid published plugin name")
        package = json.loads(fetch(f"packages/{name}.json"))
        if {k: v for k, v in package.items() if k not in ("readme", "versions", "content")} != summary:
            raise ValueError(f"Published plugin metadata changed during download: {name}")
        plugins.append(package)
    save(output, {"updated": updated, "plugins": plugins})


def published_file(path):
    url = "https://maui.rs/plugin-data/" + path
    with urlopen(Request(url, headers={"User-Agent": AGENT}), timeout=30) as response:
        return response.read()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--published", action="store_true", help="Reuse the current maui.rs catalog")
    if parser.parse_args().published:
        restore_published(DATA, published_file)
    else:
        sync(Registry(), DATA)
