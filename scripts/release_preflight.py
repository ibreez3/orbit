from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

TAG_RE = re.compile(r"^v([0-9]+\.[0-9]+\.[0-9]+)(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?$")
STABLE_RE = re.compile(r"^v[0-9]+\.[0-9]+\.[0-9]+$")


def _read_yaml_value(text: str, key: str) -> str:
    match = re.search(r"^\s*" + key + r':\s*"?([^"\s]+)"?\s*$', text, re.MULTILINE)
    if not match:
        raise ValueError(f"Missing {key} in project.yml")
    return match.group(1)


def _read_cargo_version(text: str) -> str:
    match = re.search(r'^version\s*=\s*"([^"]+)"\s*$', text, re.MULTILINE)
    if not match:
        raise ValueError("Missing version in Cargo.toml")
    return match.group(1)


def _validate_macos(repo_root: Path, macos_tag: str, base_version: str, stable: bool) -> dict:
    project_yml = repo_root / "orbit-app" / "project.yml"
    source = project_yml.read_text(encoding="utf-8")
    marketing = _read_yaml_value(source, "MARKETING_VERSION")
    build = _read_yaml_value(source, "CURRENT_PROJECT_VERSION")
    if marketing != base_version:
        raise ValueError("MARKETING_VERSION does not match the tag's base version")
    if not re.fullmatch(r"[0-9]+", build) or int(build) <= 0:
        raise ValueError("CURRENT_PROJECT_VERSION must be a positive integer")

    previous_tag = ""
    previous_build = ""
    parent = subprocess.run(
        ["git", "rev-parse", "--verify", f"{macos_tag}^"],
        cwd=repo_root,
        capture_output=True,
        text=True,
    )
    if parent.returncode == 0:
        tags_output = subprocess.run(
            ["git", "tag", "--sort=-creatordate", "--merged", f"{macos_tag}^"],
            cwd=repo_root,
            capture_output=True,
            text=True,
        )
        if tags_output.returncode == 0:
            previous_tag = next(
                (candidate for candidate in tags_output.stdout.splitlines() if TAG_RE.fullmatch(candidate)),
                "",
            )
    if previous_tag:
        previous = subprocess.run(
            ["git", "show", f"{previous_tag}:orbit-app/project.yml"],
            cwd=repo_root,
            capture_output=True,
            text=True,
        )
        if previous.returncode == 0:
            previous_build = _read_yaml_value(previous.stdout, "CURRENT_PROJECT_VERSION")
            if not re.fullmatch(r"[0-9]+", previous_build) or int(build) <= int(previous_build):
                raise ValueError(f"Build {build} must exceed {previous_tag} build {previous_build}")

    if stable and not os.environ.get("SPARKLE_PRIVATE_KEY", "").strip():
        raise ValueError("Stable releases require SPARKLE_PRIVATE_KEY")

    return {
        "marketing": marketing,
        "build": build,
        "previous_tag": previous_tag or "none",
        "previous_build": previous_build or "none",
    }


def _validate_windows(repo_root: Path, windows_version: str) -> None:
    key = (
        os.environ.get("WINDOWS_UPDATER_PRIVATE_KEY", "").strip()
        or os.environ.get("TAURI_SIGNING_PRIVATE_KEY", "").strip()
    )
    if not key:
        raise ValueError("WINDOWS_UPDATER_PRIVATE_KEY is required")

    tauri_conf = json.loads((repo_root / "orbit-windows" / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))
    package_json = json.loads((repo_root / "orbit-windows" / "package.json").read_text(encoding="utf-8"))
    cargo_toml = (repo_root / "orbit-windows" / "src-tauri" / "Cargo.toml").read_text(encoding="utf-8")
    cargo_version = _read_cargo_version(cargo_toml)

    if (
        tauri_conf.get("version") != windows_version
        or package_json.get("version") != windows_version
        or cargo_version != windows_version
    ):
        raise ValueError("Windows versions must match the release tag")

    updater = tauri_conf.get("plugins", {}).get("updater", {})
    if (
        not updater.get("pubkey")
        or updater.get("requireSignedVersion") is not True
        or updater.get("dangerousInsecureTransportProtocol")
    ):
        raise ValueError("Invalid updater trust configuration")


def run_preflight(event_name: str, tag: str, target: str, run_number: str, repo_root: Path) -> dict[str, str]:
    run_macos = target in ("all", "macos")
    run_windows = target in ("all", "windows")

    if event_name in ("release", "workflow_dispatch"):
        match = TAG_RE.fullmatch(tag)
        if not match:
            raise ValueError("Invalid release tag")
        version = tag[1:]
        base_version = match.group(1)
        stable = bool(STABLE_RE.fullmatch(tag))
        macos_tag = tag
        macos_version = version
        windows_tag = tag
        windows_version = version
    elif event_name == "push":
        project_text = (repo_root / "orbit-app" / "project.yml").read_text(encoding="utf-8")
        base_version = _read_yaml_value(project_text, "MARKETING_VERSION")
        macos_tag = f"v{base_version}-ci.{run_number}"
        if not TAG_RE.fullmatch(macos_tag):
            raise ValueError("Invalid release tag")
        macos_version = macos_tag[1:]
        tauri_conf = json.loads((repo_root / "orbit-windows" / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))
        windows_version = tauri_conf["version"]
        windows_tag = f"v{windows_version}"
        if not TAG_RE.fullmatch(windows_tag):
            raise ValueError("Invalid release tag")
        tag = macos_tag
        version = macos_version
        stable = False
    else:
        raise ValueError(f"Unsupported event name: {event_name}")

    if run_macos:
        macos_info = _validate_macos(repo_root, macos_tag, base_version, stable)
    else:
        macos_info = None

    if run_windows:
        _validate_windows(repo_root, windows_version)

    outputs = {
        "tag": tag,
        "version": version,
        "base_version": base_version,
        "stable": "true" if stable else "false",
        "macos_tag": macos_tag,
        "macos_version": macos_version,
        "macos_asset": f"Orbit-{macos_tag}-AppleSilicon.dmg",
        "windows_tag": windows_tag,
        "windows_version": windows_version,
        "windows_asset": f"Orbit-{windows_tag}-Windows-x64-setup.exe",
        "run_macos": "true" if run_macos else "false",
        "run_windows": "true" if run_windows else "false",
    }

    summary = f"tag={tag} stable={outputs['stable']} run_macos={outputs['run_macos']} run_windows={outputs['run_windows']}"
    if macos_info:
        summary += (
            f" marketing={macos_info['marketing']} build={macos_info['build']}"
            f" previous_tag={macos_info['previous_tag']} previous_build={macos_info['previous_build']}"
        )
    print(summary)
    return outputs


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate Orbit release versions and signing configuration.")
    parser.add_argument("--event-name", required=True, choices=["release", "workflow_dispatch", "push"])
    parser.add_argument("--tag", default="")
    parser.add_argument("--target", default="all", choices=["all", "macos", "windows"])
    parser.add_argument("--run-number", default="1")
    parser.add_argument("--repo-root", default=".")
    parser.add_argument("--github-output", default="")
    args = parser.parse_args()

    try:
        outputs = run_preflight(
            event_name=args.event_name,
            tag=args.tag,
            target=args.target,
            run_number=args.run_number,
            repo_root=Path(args.repo_root),
        )
    except ValueError as err:
        print(f"::error::{err}", file=sys.stderr)
        return 1

    if args.github_output:
        with open(args.github_output, "a", encoding="utf-8") as fh:
            for key, value in outputs.items():
                fh.write(f"{key}={value}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
