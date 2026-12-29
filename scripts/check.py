#!/usr/bin/env python3
"""Unified read-only local quality check entrypoint for Orbit (Hostwren).

Runs checks fast-to-slow, never mutates tracked files, and explicitly reports
environment-dependent checks with their skip reasons and trigger commands.
"""
from __future__ import annotations

import argparse
import os
import platform
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

REPO_ROOT = Path(__file__).resolve().parent.parent


@dataclass
class CheckResult:
    name: str
    status: str  # PASS | FAIL | SKIP
    duration_s: float
    command: str
    detail: str = ""


def _has_playwright_chromium() -> bool:
    try:
        probe = subprocess.run(
            [
                "node",
                "-e",
                (
                    "import('./orbit-windows/node_modules/@playwright/test/index.mjs')"
                    ".catch(() => import('./orbit-windows/node_modules/playwright-core/index.mjs'))"
                    ".then(async pw => {"
                    "  const b = await pw.chromium.launch({ headless: true });"
                    "  await b.close();"
                    "  process.exit(0);"
                    "})"
                    ".catch(() => process.exit(1));"
                ),
            ],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            timeout=15,
        )
    except (OSError, subprocess.TimeoutExpired):
        return False
    return probe.returncode == 0


def _run_step(
    name: str,
    cmd: Sequence[str],
    cwd: Path = REPO_ROOT,
    extra_env: Optional[Dict[str, str]] = None,
    verbose: bool = False,
) -> CheckResult:
    env = os.environ.copy()
    if extra_env:
        env.update(extra_env)
    cmd_str = " ".join(cmd)
    start = time.monotonic()
    proc = subprocess.run(
        list(cmd),
        cwd=cwd,
        env=env,
        capture_output=not verbose,
        text=True,
    )
    elapsed = time.monotonic() - start
    if proc.returncode == 0:
        return CheckResult(name=name, status="PASS", duration_s=elapsed, command=cmd_str)
    combined = ""
    if not verbose:
        out = (proc.stdout or "").strip()
        err = (proc.stderr or "").strip()
        joined = "\n".join(part for part in (out, err) if part)
        tail_lines = joined.splitlines()[-40:]
        combined = "\n".join(tail_lines)
    return CheckResult(
        name=name,
        status="FAIL",
        duration_s=elapsed,
        command=cmd_str,
        detail=combined,
    )


def build_plan(args: argparse.Namespace) -> Tuple[List[Tuple[str, Sequence[str], Path, Dict[str, str]]], List[CheckResult]]:
    steps: List[Tuple[str, Sequence[str], Path, Dict[str, str]]] = []
    skipped: List[CheckResult] = []
    py = sys.executable or "python3"

    contracts_cmd = [py, "scripts/check_contracts.py"]
    if args.diff_base:
        contracts_cmd.extend(["--diff-base", args.diff_base])
    if args.allow_signed_feeds:
        contracts_cmd.append("--allow-signed-feeds")

    # Fast tier (always runs in --fast and --all)
    steps.append(("L2.contracts", contracts_cmd, REPO_ROOT, {"PYTHONDONTWRITEBYTECODE": "1"}))
    steps.append(("L3.scripts-tests", [py, "-m", "unittest", "discover", "-s", "scripts/tests", "-v"], REPO_ROOT, {"PYTHONDONTWRITEBYTECODE": "1"}))
    steps.append(("L3.k8s-plugin-tests", [py, "-m", "unittest", "discover", "-s", "plugins/com.orbit.k8s/tests", "-v"], REPO_ROOT, {"PYTHONDONTWRITEBYTECODE": "1"}))
    steps.append(
        (
            "L2+L3.orbit-rs-lib",
            ["cargo", "test", "--manifest-path", "orbit-rs/Cargo.toml", "--lib"],
            REPO_ROOT,
            {"ORBIT_CHECK_CBINDGEN": "1"},
        )
    )
    steps.append(
        (
            "L3+L4.orbit-rs-tests",
            ["cargo", "test", "--manifest-path", "orbit-rs/Cargo.toml", "--tests"],
            REPO_ROOT,
            {"ORBIT_SKIP_CBINDGEN_WRITE": "1"},
        )
    )
    steps.append(
        (
            "L2.orbit-rs-clippy",
            [
                "cargo",
                "clippy",
                "--manifest-path",
                "orbit-rs/Cargo.toml",
                "--lib",
                "--tests",
                "--",
                "-D",
                "clippy::correctness",
            ],
            REPO_ROOT,
            {"ORBIT_SKIP_CBINDGEN_WRITE": "1"},
        )
    )

    if args.mode == "fast":
        skipped.append(
            CheckResult(
                "L3.full-suite",
                "SKIP",
                0.0,
                "python3 scripts/check.py --all",
                "Skipped in --fast mode (testing plugin, Windows Tauri/UI, macOS OrbitTests)",
            )
        )
        return steps, skipped

    # Full tier (--all)
    testing_cargo = REPO_ROOT / "plugins" / "com.orbit.testing" / "engine" / "Cargo.toml"
    if testing_cargo.is_file():
        steps.append(
            (
                "L3.testing-engine",
                ["cargo", "test", "--manifest-path", "plugins/com.orbit.testing/engine/Cargo.toml"],
                REPO_ROOT,
                {},
            )
        )
        steps.append(
            (
                "L2.testing-engine-clippy",
                [
                    "cargo",
                    "clippy",
                    "--manifest-path",
                    "plugins/com.orbit.testing/engine/Cargo.toml",
                    "--bins",
                    "--tests",
                    "--",
                    "-D",
                    "clippy::correctness",
                ],
                REPO_ROOT,
                {},
            )
        )
    else:
        skipped.append(
            CheckResult(
                "L3.testing-engine",
                "SKIP",
                0.0,
                "cargo test --manifest-path plugins/com.orbit.testing/engine/Cargo.toml",
                "plugins/com.orbit.testing/engine/Cargo.toml not present in this checkout",
            )
        )

    testing_web = REPO_ROOT / "plugins" / "com.orbit.testing" / "web"
    if (testing_web / "package.json").is_file():
        if (testing_web / "node_modules").is_dir():
            steps.append(("L2.testing-web-build", ["npm", "--prefix", "plugins/com.orbit.testing/web", "run", "build"], REPO_ROOT, {}))
            steps.append(("L3.testing-web-tests", ["npm", "--prefix", "plugins/com.orbit.testing/web", "test"], REPO_ROOT, {}))
        else:
            skipped.append(
                CheckResult(
                    "L3.testing-web",
                    "SKIP",
                    0.0,
                    "npm --prefix plugins/com.orbit.testing/web ci && npm --prefix plugins/com.orbit.testing/web run build && npm --prefix plugins/com.orbit.testing/web test",
                    "node_modules not installed under plugins/com.orbit.testing/web",
                )
            )

    steps.append(
        (
            "L3.windows-tauri-bins",
            ["cargo", "test", "--manifest-path", "orbit-windows/src-tauri/Cargo.toml", "--bins"],
            REPO_ROOT,
            {"ORBIT_SKIP_CBINDGEN_WRITE": "1"},
        )
    )
    steps.append(
        (
            "L2.windows-tauri-clippy",
            [
                "cargo",
                "clippy",
                "--manifest-path",
                "orbit-windows/src-tauri/Cargo.toml",
                "--bins",
                "--tests",
                "--",
                "-D",
                "clippy::correctness",
            ],
            REPO_ROOT,
            {"ORBIT_SKIP_CBINDGEN_WRITE": "1"},
        )
    )

    win_ui = REPO_ROOT / "orbit-windows"
    if (win_ui / "node_modules").is_dir():
        steps.append(("L2.windows-ui-build", ["npm", "--prefix", "orbit-windows", "run", "build"], REPO_ROOT, {}))
        if args.require_e2e or _has_playwright_chromium():
            steps.append(("L3.windows-ui-e2e", ["npm", "--prefix", "orbit-windows", "test"], REPO_ROOT, {}))
        else:
            skipped.append(
                CheckResult(
                    "L3.windows-ui-e2e",
                    "SKIP",
                    0.0,
                    "cd orbit-windows && npx playwright install chromium && npm test",
                    "Playwright Chromium binary not cached locally (pass --require-e2e to enforce)",
                )
            )
    else:
        skipped.append(
            CheckResult(
                "L2+L3.windows-ui",
                "SKIP",
                0.0,
                "cd orbit-windows && npm ci && npm run build && npm test",
                "orbit-windows/node_modules not installed",
            )
        )

    if args.with_macos:
        if platform.system() != "Darwin":
            skipped.append(
                CheckResult(
                    "L3.macos-orbit-tests",
                    "SKIP",
                    0.0,
                    "xcodebuild test -project orbit-app/Orbit.xcodeproj -scheme Orbit -only-testing:OrbitTests",
                    "Requires macOS + Xcode",
                )
            )
        else:
            steps.append(
                (
                    "L3.macos-orbit-tests",
                    [
                        "xcodebuild",
                        "test",
                        "-project",
                        "orbit-app/Orbit.xcodeproj",
                        "-scheme",
                        "Orbit",
                        "-skipPackagePluginValidation",
                        "-only-testing:OrbitTests",
                    ],
                    REPO_ROOT,
                    {},
                )
            )
    else:
        skipped.append(
            CheckResult(
                "L3.macos-orbit-tests",
                "SKIP",
                0.0,
                "python3 scripts/check.py --all --with-macos",
                "Opt-in macOS Xcode suite (~40s+, requires arm64 static libs built via `make build-rs`)",
            )
        )

    if platform.system() != "Windows":
        skipped.append(
            CheckResult(
                "L5.windows-native-cfg",
                "SKIP",
                0.0,
                "cargo test --manifest-path orbit-windows/src-tauri/Cargo.toml --bins (on Windows)",
                "Non-Windows host cannot execute #[cfg(windows)] Named Pipe / CredMan / DACL paths",
            )
        )

    skipped.append(
        CheckResult(
            "L5.ignored-env-tests",
            "SKIP",
            0.0,
            "ORBIT_SKIP_CBINDGEN_WRITE=1 cargo test --manifest-path orbit-rs/Cargo.toml --lib -- --ignored",
            "Requires local sshd / login Keychain / ORBIT_TEST_HOST; run explicitly when authorized",
        )
    )

    return steps, skipped


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Unified read-only quality check for Orbit (Hostwren).")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--fast", dest="mode", action="store_const", const="fast", help="Run fast static + core Rust/Python checks")
    group.add_argument("--all", dest="mode", action="store_const", const="all", help="Run all applicable local checks")
    parser.set_defaults(mode="all")
    parser.add_argument("--with-macos", action="store_true", help="Include macOS Xcode OrbitTests")
    parser.add_argument("--require-e2e", action="store_true", help="Fail instead of skipping if Playwright Chromium is absent")
    parser.add_argument("--diff-base", default=None, help="Git ref passed to check_contracts.py")
    parser.add_argument("--allow-signed-feeds", action="store_true", help="Pass through to check_contracts.py")
    parser.add_argument("--fail-fast", action="store_true", help="Stop on first failed check")
    parser.add_argument("-v", "--verbose", action="store_true", help="Stream full check output")
    args = parser.parse_args(argv)

    steps, skipped = build_plan(args)
    results: List[CheckResult] = []
    wall_start = time.monotonic()

    for name, cmd, cwd, extra_env in steps:
        print(f"==> [{name}] {' '.join(cmd)}", flush=True)
        res = _run_step(name, cmd, cwd=cwd, extra_env=extra_env, verbose=args.verbose)
        results.append(res)
        print(f"    [{res.status}] {res.name} ({res.duration_s:.2f}s)", flush=True)
        if res.status == "FAIL":
            if res.detail:
                print(res.detail, file=sys.stderr, flush=True)
            if args.fail_fast:
                break

    wall = time.monotonic() - wall_start
    passed = sum(1 for r in results if r.status == "PASS")
    failed = [r for r in results if r.status == "FAIL"]

    print(f"\n=== Summary ({args.mode}, {wall:.2f}s) ===")
    print(f"Executed: {len(results)} | Passed: {passed} | Failed: {len(failed)} | Skipped(env/opt-in): {len(skipped)}")
    for item in skipped:
        print(f"  [SKIP] {item.name}: {item.detail}")
        print(f"         trigger: {item.command}")

    if failed:
        print("\nFailed checks:", file=sys.stderr)
        for item in failed:
            print(f"  - {item.name}: {item.command}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
