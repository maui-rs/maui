import unittest
from unittest.mock import patch

from ci import ALL, BACKENDS, changed_paths, plan


class Routes(unittest.TestCase):
    def test_mobile_backends(self):
        for platform in ("ios", "android", "ohos"):
            name = f"maui_platform_{platform}"
            selection = plan([f"crates/platforms/{name}/src/{name}.rs"])
            self.assertEqual(set(selection["checks"]), {"rust", platform})
            self.assertEqual(selection["hosts"], [])

    def test_apple_renderers(self):
        cg = plan(["crates/renderers/maui_renderer_coregraphics/src/canvas.c"])["checks"]
        self.assertIn("watchos", cg)
        self.assertNotIn("tvos", cg)
        metal = plan(["crates/renderers/maui_renderer_metal/src/metal_renderer.rs"])["checks"]
        self.assertIn("tvos", metal)
        self.assertNotIn("watchos", metal)

    def test_intel_checks_have_a_macos_runner(self):
        for crate, checks in BACKENDS.items():
            if "intel" in checks:
                with self.subTest(crate=crate):
                    group = "renderers" if crate.startswith("maui_renderer_") else "platforms"
                    selection = plan([f"crates/{group}/{crate}/src/lib.rs"])
                    self.assertIn("intel", selection["checks"])
                    self.assertIn("macos", selection["hosts"])

    def test_web_and_mini_program(self):
        for name in ("maui_platform_web", "maui_platform_mp_wechat"):
            self.assertIn("web", plan([f"crates/platforms/{name}/src/lib.rs"])["checks"])

    def test_docs_and_automation(self):
        self.assertEqual(plan(["docs/zh/README.md"])["checks"], [])
        self.assertEqual(plan([".github/workflows/sync_plugins.yml"])["checks"], ["scripts"])
        self.assertIn("ios", plan([".github/scripts/ios-simulator-smoke.sh"])["checks"])

    def test_whole_push_and_unknown_files(self):
        files = ["docs/src/guide.md", "crates/interop/maui_ffi/tests/abi.c",
                 "crates/platforms/maui_platform_ios/src/ios.rs"]
        self.assertLessEqual({"ffi", "ios", "linux"}, set(plan(files)["checks"]))
        self.assertEqual(set(plan(files + ["new-root/file"])["checks"]), ALL)
        self.assertEqual(plan(files + ["Cargo.lock"])["packages"], "")

    def test_new_branch_and_dispatch(self):
        for sha in ("0" * 40, "0" * 64):
            env = dict(GITHUB_EVENT_NAME="push", GITHUB_REF="refs/heads/main", BEFORE=sha)
            with patch.dict("os.environ", env):
                self.assertEqual(set(plan(changed_paths())["checks"]), ALL)
        with patch.dict("os.environ", GITHUB_EVENT_NAME="workflow_dispatch"):
            self.assertEqual(set(plan(changed_paths())["checks"]), ALL)

    def test_before_is_not_just_head_parent(self):
        before = "b" * 64
        with patch.dict("os.environ", GITHUB_EVENT_NAME="push", GITHUB_REF="refs/heads/main", BEFORE=before), \
                patch("ci.subprocess.run") as run, patch("ci.subprocess.check_output") as diff:
            run.return_value.returncode = 0
            diff.return_value = b"docs/guide.md\0crates/interop/maui_ffi/tests/abi.c\0"
            self.assertIn("ffi", plan(changed_paths())["checks"])
            self.assertEqual(diff.call_args.args[0][-2:], [before, "HEAD"])


if __name__ == "__main__":
    unittest.main()
