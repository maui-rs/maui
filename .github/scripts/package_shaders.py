"""Build and validate the native shader bundle for a MAUI release."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tarfile


def compile_shaders(backend):
    package = "maui_renderer_" + backend
    result = subprocess.run(
        ["cargo", "check", "--locked", "--release", "-p", package,
         "--message-format=json-render-diagnostics"],
        stdout=subprocess.PIPE, text=True, check=True,
    )
    directories = [
        Path(event["out_dir"])
        for event in map(json.loads, result.stdout.splitlines())
        if event["reason"] == "build-script-executed" and package in event["package_id"]
    ]
    if len(directories) != 1:
        raise ValueError(f"Expected one {package} build directory, got {directories}")
    return directories[0]


def package_shaders(backend, source, destination):
    digest = source / "shaders.sha256"
    if not re.fullmatch(r"[0-9a-f]{64}", digest.read_text().strip()):
        raise ValueError("Invalid shader source digest")
    if backend == "metal":
        name = "macos-metal"
        shaders = [source / "shaders.metallib"]
    else:
        name = "windows-d3d11"
        shaders = sorted(source.glob("*.cso"))
        vs = {f.name.removesuffix("_vs.cso") for f in shaders if f.name.endswith("_vs.cso")}
        ps = {f.name.removesuffix("_ps.cso") for f in shaders if f.name.endswith("_ps.cso")}
        if len(shaders) != 16 or len(vs) != 8 or vs != ps:
            raise ValueError("Expected eight D3D11 vertex/pixel shader pairs")
    if any(not f.is_file() or not f.stat().st_size for f in shaders):
        raise ValueError(f"Missing or empty {name} shader")
    destination.mkdir(parents=True, exist_ok=True)
    archive = destination / f"maui-shaders-{name}.tar.gz"
    with tarfile.open(archive, "w:gz") as bundle:
        for file in [digest, *shaders]:
            bundle.add(file, arcname=file.name)
    checksum = hashlib.sha256(archive.read_bytes()).hexdigest()
    archive.with_suffix(".gz.sha256").write_bytes(f"{checksum}  {archive.name}\n".encode())
    print(archive)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("backend", choices=("metal", "d3d11"))
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    package_shaders(args.backend, compile_shaders(args.backend), args.destination)
