"""Plan MAUI checks from the complete set of paths in a push or pull request."""
import json
import os
from pathlib import Path
import subprocess

DESKTOP = {"linux", "macos", "windows"}
MOBILE = {"android", "ohos", "ios", "tvos", "watchos"}
PLATFORMS = DESKTOP | MOBILE | {"web", "freebsd", "intel"}
ALL = PLATFORMS | {"rust", "scripts", "dependencies", "miri", "ffi", "examples"}
BACKENDS = {
    "maui_platform_android": {"android"},
    "maui_platform_ohos": {"ohos"},
    "maui_platform_apple": {"macos", "ios", "tvos", "watchos", "intel"},
    "maui_platform_ios": {"ios"},
    "maui_platform_linux": {"linux", "freebsd"},
    "maui_platform_macos": {"macos", "intel"},
    "maui_platform_windows": {"windows"},
    "maui_platform_web": {"linux", "web"},
    "maui_platform_mp_wechat": {"linux", "web"},
    "maui_renderer_d3d11": {"windows"},
    "maui_renderer_coregraphics": {"macos", "watchos"},
    "maui_renderer_metal": {"macos", "ios", "tvos", "intel"},
    "maui_renderer_webgl": {"web", "linux"},
    "maui_renderer_wgpu": {"linux", "freebsd", "android", "ohos", "web"},
}


def plan(paths):
    checks, packages = set(), set()
    workspace = False
    for path in paths:
        file = Path(path)
        if file.name == "LICENSE" or path.startswith(("script/licenses/", "script/check-licenses")):
            checks.add("dependencies")
        if file.name in ("Cargo.toml", "Cargo.lock"):
            checks.add("dependencies")
        if path.startswith(("script/", ".github/")) or path.endswith(".sh"):
            checks.add("scripts")
        if path.startswith("docs/") or path.endswith(".md") or file.name == "LICENSE":
            continue
        if path.startswith((".github/workflows/", ".github/scripts/", ".github/actions/")):
            if file.name in ("ci.yml", "platforms.yml", "ci.py") or "/actions/ci-setup/" in path:
                checks.update(ALL)
            elif file.name in {"ios-simulator-smoke.sh", "web-browser-smoke.sh", "linux-window-tests.sh"}:
                checks.add(file.name.split("-")[0])
            elif file.name == "check-ffi.sh":
                checks.update({"linux", "ffi"})
            elif file.name in {"test-packages.sh", "desktop-tests.sh"}:
                checks.update(DESKTOP)
            elif "/actions/linux-deps/" in path:
                checks.add("linux")
            else:
                continue
            workspace = True
            continue
        if path == "script/maui-packages":
            checks.add("dependencies")
            continue
        if path == "script/sync-lockfile":
            checks.add("web")
            continue
        if path.startswith(("script/", ".github/")):
            continue
        if path.startswith(("crates/", "tools/")):
            checks.add("rust")
            depth = 2 if path.startswith("crates/") else 1
            crate = file.parts[depth] if len(file.parts) > depth else ""
            if crate in BACKENDS:
                checks.update(BACKENDS[crate])
            elif crate in {"maui_ffi", "maui_bridge", "maui_protocol"}:
                checks.update(DESKTOP | {"ios", "tvos", "watchos"})
            elif crate in {"maui_visual_tests", "maui_bench_metrics"}:
                checks.update(DESKTOP)
            elif crate in {"maui_cli", "maui_build"}:
                checks.update(DESKTOP | MOBILE | {"web"})
            else:
                checks.update(PLATFORMS)
            if crate in {"maui", "maui_ffi", "maui_bridge", "maui_protocol", "maui_plugin"}:
                checks.update({"ffi", "linux"})
            if crate in {"maui", "maui_platform"}:
                checks.add("examples")
            if crate == "maui_scheduler":
                checks.add("miri")
            if file.name in {"build.rs", "Cargo.toml", "Cargo.lock"}:
                checks.update(DESKTOP)
                workspace = True
            # Restrict the tokens passed to Cargo, including names of deleted crates.
            if crate.isascii() and crate.replace("_", "").isalnum() and crate.startswith("maui"):
                packages.add(crate)
            else:
                workspace = True
            continue
        if path in (".gitignore", ".config/typos.toml", "rustfmt.toml"):
            checks.add("rust")
            continue
        # Root manifests, toolchains and unclassified paths can affect the whole workspace.
        checks.update(ALL)
        workspace = True
    if checks & PLATFORMS:
        checks.add("rust")
    return {
        "checks": sorted(checks),
        "hosts": sorted(checks & DESKTOP),
        "mobile": sorted(checks & {"android", "ohos"}),
        "packages": "" if workspace else " ".join(sorted(packages)),
    }


def changed_paths():
    event = os.environ["GITHUB_EVENT_NAME"]
    if event == "pull_request":
        base = "HEAD^1"  # First parent of the PR merge commit.
    elif event == "merge_group":
        base = os.environ.get("GROUP_BASE")
    elif event == "push" and os.environ.get("GITHUB_REF") == "refs/heads/main":
        base = os.environ.get("BEFORE")
    else:
        base = None
    if not base or not base.strip("0") or subprocess.run(
        ["git", "cat-file", "-e", base + "^{commit}"], stderr=subprocess.DEVNULL
    ).returncode:
        return ["Cargo.toml"]  # Initial push, manual run, release or unavailable base.
    data = subprocess.check_output(["git", "diff", "--name-only", "--no-renames", "-z", base, "HEAD"])
    return [os.fsdecode(p) for p in data.split(b"\0") if p]


if __name__ == "__main__":
    selection = plan(changed_paths())
    print(json.dumps(selection, indent=2))
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
        print("plan=" + json.dumps(selection, separators=(",", ":")), file=out)
        print(f"platforms={str(bool(set(selection['checks']) & PLATFORMS)).lower()}", file=out)
