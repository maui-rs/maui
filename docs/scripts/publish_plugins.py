#!/usr/bin/python3 -I
"""Forced SSH command on the Caddy host. Install as a root-owned executable."""

import ctypes
import fcntl
import json
import os
import re
import shutil
import subprocess
import tempfile
from datetime import datetime
from pathlib import Path

ROOT = Path("/home/server/caddy/maui-plugins")
CATALOG = "plugin-data/catalog.json"


def validate(stage, live=None):
    """Require a complete bilingual site from the same, non-regressing scan."""
    allowed = {"plugins", "plugin-assets", "plugin-data", "plugin-search", "zh"}
    if {p.name for p in stage.iterdir()} != allowed or {p.name for p in (stage / "zh").iterdir()} != {"plugins"}:
        raise ValueError("Unexpected plugin site paths")
    for item in stage.rglob("*"):
        if item.is_symlink() or not (item.is_dir() or item.is_file()):
            raise ValueError("Only regular files and directories are allowed")

    catalog = json.loads((stage / CATALOG).read_bytes())
    updated = datetime.fromisoformat(catalog["updated"])
    plugins = catalog["plugins"]
    if live and (live / CATALOG).exists():
        previous = json.loads((live / CATALOG).read_bytes())
        if updated < datetime.fromisoformat(previous["updated"]):
            raise ValueError("Stale plugin catalog")
        if previous["plugins"] and not plugins:
            raise ValueError("Refusing to publish an unexpectedly empty plugin catalog")

    search = json.loads((stage / "plugin-search/pagefind-entry.json").read_bytes())
    required = ["plugin-search/pagefind.js", "plugins/index.html", "zh/plugins/index.html"]
    for lang in ("en", "zh"):
        if search["languages"][lang]["page_count"] != len(plugins) + 1:
            raise ValueError("Plugin search count does not match the catalog")
    for entry in plugins:
        name = entry["name"]
        if not re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_-]*", name):
            raise ValueError("Invalid plugin package name")
        required.extend([f"plugins/{name}/index.html", f"zh/plugins/{name}/index.html",
                         f"plugin-data/packages/{name}.json"])
    if not any((stage / "plugin-assets").glob("*.css")):
        raise ValueError("Missing plugin styles")
    for path in required:
        if not (stage / path).is_file() or not (stage / path).stat().st_size:
            raise ValueError(f"Missing plugin file: {path}")


def activate(stage, live):
    validate(stage, live)
    if not live.exists():
        stage.rename(live)
        return
    # Linux renameat2(RENAME_EXCHANGE) swaps two non-empty directories atomically.
    renameat2 = ctypes.CDLL(None, use_errno=True).renameat2
    if renameat2(-100, os.fsencode(stage), -100, os.fsencode(live), 2) != 0:
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error))


def publish():
    live = ROOT / "public"
    lock = os.open(ROOT, os.O_DIRECTORY)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX)
        with tempfile.TemporaryDirectory(dir=ROOT, prefix=".incoming-") as temp:
            stage = Path(temp)
            if live.exists():
                # Let rsync transfer only the changed files. Never mutate the live tree.
                shutil.copytree(live, stage, dirs_exist_ok=True)
            subprocess.run(["/usr/bin/rrsync", "-wo", "-munge", "-no-lock", temp], check=True)
            stage.chmod(0o2750)
            activate(stage, live)
            # TemporaryDirectory now removes the previous tree, or the failed upload.
    finally:
        os.close(lock)


if __name__ == "__main__":
    publish()
