from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release_preflight  # noqa: E402


def _write_fixture(
    root: Path,
    marketing: str = "0.1.17",
    build: str = "33",
    win_version: str = "0.1.17",
    win_pkg_version: str | None = None,
    win_cargo_version: str | None = None,
    pubkey: str = "PUBLIC_KEY",
    require_signed: bool = True,
    insecure_transport: bool = False,
) -> None:
    (root / "orbit-app").mkdir(parents=True, exist_ok=True)
    (root / "orbit-windows" / "src-tauri").mkdir(parents=True, exist_ok=True)

    (root / "orbit-app" / "project.yml").write_text(
        f'targets:\n  Orbit:\n    settings:\n      base:\n        MARKETING_VERSION: "{marketing}"\n        CURRENT_PROJECT_VERSION: "{build}"\n',
        encoding="utf-8",
    )
    (root / "orbit-windows" / "package.json").write_text(
        json.dumps({"name": "orbit-windows", "version": win_pkg_version if win_pkg_version is not None else win_version}),
        encoding="utf-8",
    )
    (root / "orbit-windows" / "src-tauri" / "Cargo.toml").write_text(
        f'[package]\nname = "orbit-windows"\nversion = "{win_cargo_version if win_cargo_version is not None else win_version}"\n',
        encoding="utf-8",
    )
    updater = {"pubkey": pubkey, "requireSignedVersion": require_signed}
    if insecure_transport:
        updater["dangerousInsecureTransportProtocol"] = True
    (root / "orbit-windows" / "src-tauri" / "tauri.conf.json").write_text(
        json.dumps({"version": win_version, "plugins": {"updater": updater}}),
        encoding="utf-8",
    )


def _env_override(values: dict[str, str | None]):
    class _Ctx:
        def __enter__(self):
            self._saved = {k: os.environ.get(k) for k in values}
            for k, v in values.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v

        def __exit__(self, *_):
            for k, v in self._saved.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v

    return _Ctx()


class ReleasePreflightTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def _run_cli(self, *args: str, env: dict[str, str | None]) -> subprocess.CompletedProcess:
        merged = os.environ.copy()
        for k, v in env.items():
            if v is None:
                merged.pop(k, None)
            else:
                merged[k] = v
        return subprocess.run(
            [sys.executable, str(Path(__file__).resolve().parents[1] / "release_preflight.py"), "--repo-root", str(self.root), *args],
            capture_output=True,
            text=True,
            env=merged,
        )

    def test_stable_joint_release_writes_outputs(self):
        _write_fixture(self.root, marketing="0.1.17", build="33", win_version="0.1.17")
        out_file = self.root / "github_output.txt"
        result = self._run_cli(
            "--event-name", "release",
            "--tag", "v0.1.17",
            "--target", "all",
            "--github-output", str(out_file),
            env={"SPARKLE_PRIVATE_KEY": "sparkle-key", "WINDOWS_UPDATER_PRIVATE_KEY": "win-key"},
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        pairs = dict(line.split("=", 1) for line in out_file.read_text(encoding="utf-8").splitlines())
        self.assertEqual(pairs["tag"], "v0.1.17")
        self.assertEqual(pairs["version"], "0.1.17")
        self.assertEqual(pairs["base_version"], "0.1.17")
        self.assertEqual(pairs["stable"], "true")
        self.assertEqual(pairs["macos_tag"], "v0.1.17")
        self.assertEqual(pairs["macos_version"], "0.1.17")
        self.assertEqual(pairs["macos_asset"], "Orbit-v0.1.17-AppleSilicon.dmg")
        self.assertEqual(pairs["windows_tag"], "v0.1.17")
        self.assertEqual(pairs["windows_version"], "0.1.17")
        self.assertEqual(pairs["windows_asset"], "Orbit-v0.1.17-Windows-x64-setup.exe")
        self.assertEqual(pairs["run_macos"], "true")
        self.assertEqual(pairs["run_windows"], "true")

    def test_preview_release_marks_unstable(self):
        _write_fixture(self.root, marketing="0.1.18", build="34", win_version="0.1.18-rc.1")
        with _env_override({"SPARKLE_PRIVATE_KEY": None, "WINDOWS_UPDATER_PRIVATE_KEY": "win-key"}):
            outputs = release_preflight.run_preflight("workflow_dispatch", "v0.1.18-rc.1", "all", "1", self.root)
        self.assertEqual(outputs["stable"], "false")
        self.assertEqual(outputs["base_version"], "0.1.18")
        self.assertEqual(outputs["version"], "0.1.18-rc.1")

    def test_single_platform_targets_skip_other_platform(self):
        _write_fixture(self.root, marketing="0.1.17", build="33", win_version="0.0.1")
        with _env_override({"SPARKLE_PRIVATE_KEY": "sparkle-key", "WINDOWS_UPDATER_PRIVATE_KEY": None, "TAURI_SIGNING_PRIVATE_KEY": None}):
            macos_out = release_preflight.run_preflight("workflow_dispatch", "v0.1.17", "macos", "1", self.root)
        self.assertEqual(macos_out["run_macos"], "true")
        self.assertEqual(macos_out["run_windows"], "false")

        _write_fixture(self.root, marketing="0.0.1", build="0", win_version="0.1.17")
        with _env_override({"SPARKLE_PRIVATE_KEY": None, "WINDOWS_UPDATER_PRIVATE_KEY": "win-key"}):
            win_out = release_preflight.run_preflight("workflow_dispatch", "v0.1.17", "windows", "1", self.root)
        self.assertEqual(win_out["run_macos"], "false")
        self.assertEqual(win_out["run_windows"], "true")

    def test_push_synthesizes_ci_macos_tag(self):
        _write_fixture(self.root, marketing="0.1.17", build="33", win_version="0.1.17")
        with _env_override({"SPARKLE_PRIVATE_KEY": None, "WINDOWS_UPDATER_PRIVATE_KEY": "win-key"}):
            outputs = release_preflight.run_preflight("push", "", "all", "42", self.root)
        self.assertEqual(outputs["macos_tag"], "v0.1.17-ci.42")
        self.assertEqual(outputs["windows_tag"], "v0.1.17")
        self.assertEqual(outputs["stable"], "false")

    def test_rejects_invalid_tag_and_mismatched_marketing_version(self):
        _write_fixture(self.root, marketing="0.1.17", build="33", win_version="0.1.17")
        with _env_override({"SPARKLE_PRIVATE_KEY": "k", "WINDOWS_UPDATER_PRIVATE_KEY": "k"}):
            with self.assertRaisesRegex(ValueError, "Invalid release tag"):
                release_preflight.run_preflight("release", "0.1.17", "all", "1", self.root)
            with self.assertRaisesRegex(ValueError, "MARKETING_VERSION"):
                release_preflight.run_preflight("release", "v0.1.18", "all", "1", self.root)

    def test_rejects_non_monotonic_macos_build(self):
        def git(*args: str) -> None:
            subprocess.run(["git", *args], cwd=self.root, check=True, capture_output=True)

        git("init")
        git("config", "user.email", "test@example.com")
        git("config", "user.name", "Test")
        _write_fixture(self.root, marketing="0.1.16", build="33", win_version="0.1.16")
        git("add", ".")
        git("commit", "-m", "v0.1.16")
        git("tag", "v0.1.16")
        _write_fixture(self.root, marketing="0.1.17", build="33", win_version="0.1.17")
        git("add", ".")
        git("commit", "-m", "v0.1.17")
        git("tag", "v0.1.17")

        with _env_override({"SPARKLE_PRIVATE_KEY": "k", "WINDOWS_UPDATER_PRIVATE_KEY": "k"}):
            with self.assertRaisesRegex(ValueError, "Build 33 must exceed v0.1.16 build 33"):
                release_preflight.run_preflight("release", "v0.1.17", "macos", "1", self.root)

    def test_rejects_missing_secrets_and_invalid_windows_config(self):
        _write_fixture(self.root, marketing="0.1.17", build="33", win_version="0.1.17")
        with _env_override({"SPARKLE_PRIVATE_KEY": "", "WINDOWS_UPDATER_PRIVATE_KEY": "k"}):
            with self.assertRaisesRegex(ValueError, "SPARKLE_PRIVATE_KEY"):
                release_preflight.run_preflight("release", "v0.1.17", "macos", "1", self.root)
        with _env_override({"SPARKLE_PRIVATE_KEY": "k", "WINDOWS_UPDATER_PRIVATE_KEY": "", "TAURI_SIGNING_PRIVATE_KEY": ""}):
            with self.assertRaisesRegex(ValueError, "WINDOWS_UPDATER_PRIVATE_KEY"):
                release_preflight.run_preflight("release", "v0.1.17", "windows", "1", self.root)

        _write_fixture(self.root, marketing="0.1.17", build="33", win_version="0.1.17", win_pkg_version="0.1.16")
        with _env_override({"WINDOWS_UPDATER_PRIVATE_KEY": "k"}):
            with self.assertRaisesRegex(ValueError, "Windows versions must match"):
                release_preflight.run_preflight("release", "v0.1.17", "windows", "1", self.root)

        _write_fixture(self.root, marketing="0.1.17", build="33", win_version="0.1.17", insecure_transport=True)
        with _env_override({"WINDOWS_UPDATER_PRIVATE_KEY": "k"}):
            with self.assertRaisesRegex(ValueError, "Invalid updater trust configuration"):
                release_preflight.run_preflight("release", "v0.1.17", "windows", "1", self.root)

        _write_fixture(self.root, marketing="0.1.17", build="33", win_version="0.1.17", require_signed=False)
        with _env_override({"WINDOWS_UPDATER_PRIVATE_KEY": "k"}):
            with self.assertRaisesRegex(ValueError, "Invalid updater trust configuration"):
                release_preflight.run_preflight("release", "v0.1.17", "windows", "1", self.root)


if __name__ == "__main__":
    unittest.main()
