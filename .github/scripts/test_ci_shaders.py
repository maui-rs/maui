"""Exercise release packaging without an Apple or Windows compiler."""
import hashlib
from pathlib import Path
import tarfile
import tempfile
import unittest

from package_shaders import package_shaders


class ShaderBundles(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.source = Path(scratch.name)
        self.output = self.source / "bundles"
        (self.source / "shaders.sha256").write_text("a" * 64)

    def check_bundle(self, name, files):
        archive = self.output / f"maui-shaders-{name}.tar.gz"
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        self.assertEqual(archive.with_suffix(".gz.sha256").read_text(), f"{digest}  {archive.name}\n")
        with tarfile.open(archive) as bundle:
            self.assertEqual(set(bundle.getnames()), {"shaders.sha256", *files})
            for file in files:
                self.assertEqual(bundle.extractfile(file).read(), (self.source / file).read_bytes())

    def test_metal(self):
        (self.source / "shaders.metallib").write_bytes(b"metal")
        package_shaders("metal", self.source, self.output)
        self.check_bundle("macos-metal", ["shaders.metallib"])

    def test_d3d11_requires_pairs(self):
        files = [f"{i}_{stage}.cso" for i in range(8) for stage in ("vs", "ps")]
        for name in files:
            (self.source / name).write_bytes(name.encode())
        package_shaders("d3d11", self.source, self.output)
        self.check_bundle("windows-d3d11", files)
        (self.source / files[0]).rename(self.source / "extra_vs.cso")
        with self.assertRaises(ValueError):
            package_shaders("d3d11", self.source, self.output)

    def test_invalid_digest(self):
        (self.source / "shaders.sha256").write_text("not-a-digest")
        with self.assertRaises(ValueError):
            package_shaders("metal", self.source, self.output)


if __name__ == "__main__":
    unittest.main()
