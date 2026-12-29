#!/usr/bin/env python3
"""Read-only L2 static contract checker for Orbit (Hostwren).

Never modifies any inspected file. Exits non-zero with file location,
actual vs expected values, and remediation command on any violation.
"""
from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, List, Optional, Sequence, Set, Tuple

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from release_preflight import _read_cargo_version, _read_yaml_value  # noqa: E402

PROTECTED_SIGNED_FEEDS = (
    "docs/appcast.xml",
    "docs/appcast-preview.xml",
    "docs/windows-update.json",
)

SIGNED_FEED_BOT_IDENTITY = (
    "github-actions[bot]|41898282+github-actions[bot]@users.noreply.github.com|"
    "github-actions[bot]|41898282+github-actions[bot]@users.noreply.github.com"
)

MACOS_SWIFT_SOURCE_DIRS = (
    "orbit-app/Orbit",
    "orbit-app/AgentKit",
    "orbit-app/OrbitCLI",
    "orbit-app/OrbitMCP",
    "orbit-app/OrbitTests",
    "orbit-app/OrbitUITests",
)

REQUIRED_SECRET_JSON_FIELDS = (
    "password",
    "private_key",
    "key_passphrase",
    "proxy_password",
)

AGENTS_MD_MAX_BYTES = 24_000


@dataclass(frozen=True)
class Finding:
    rule: str
    location: str
    actual: str
    expected: str
    fix: str

    def format(self) -> str:
        return (
            f"[FAIL] {self.rule}\n"
            f"  location: {self.location}\n"
            f"  actual:   {self.actual}\n"
            f"  expected: {self.expected}\n"
            f"  fix:      {self.fix}"
        )


def check_version_sync(repo_root: Path) -> List[Finding]:
    findings: List[Finding] = []
    project_yml = repo_root / "orbit-app" / "project.yml"
    tauri_conf_path = repo_root / "orbit-windows" / "src-tauri" / "tauri.conf.json"
    pkg_json_path = repo_root / "orbit-windows" / "package.json"
    cargo_toml_path = repo_root / "orbit-windows" / "src-tauri" / "Cargo.toml"

    try:
        project_text = project_yml.read_text(encoding="utf-8")
        marketing = _read_yaml_value(project_text, "MARKETING_VERSION")
        build = _read_yaml_value(project_text, "CURRENT_PROJECT_VERSION")
    except (OSError, ValueError) as exc:
        return [
            Finding(
                rule="L2.version_sync",
                location="orbit-app/project.yml",
                actual=str(exc),
                expected="valid MARKETING_VERSION and positive integer CURRENT_PROJECT_VERSION",
                fix="Restore MARKETING_VERSION and CURRENT_PROJECT_VERSION in orbit-app/project.yml",
            )
        ]

    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", marketing):
        findings.append(
            Finding(
                rule="L2.version_sync",
                location="orbit-app/project.yml",
                actual=f"MARKETING_VERSION={marketing}",
                expected="semver X.Y.Z",
                fix="Set MARKETING_VERSION in orbit-app/project.yml to X.Y.Z",
            )
        )

    if not re.fullmatch(r"[0-9]+", build) or int(build) <= 0:
        findings.append(
            Finding(
                rule="L2.version_sync",
                location="orbit-app/project.yml",
                actual=f"CURRENT_PROJECT_VERSION={build}",
                expected="positive integer build number",
                fix="Set CURRENT_PROJECT_VERSION in orbit-app/project.yml to a positive integer",
            )
        )

    try:
        tauri_conf = json.loads(tauri_conf_path.read_text(encoding="utf-8"))
        pkg_json = json.loads(pkg_json_path.read_text(encoding="utf-8"))
        cargo_version = _read_cargo_version(cargo_toml_path.read_text(encoding="utf-8"))
    except (OSError, ValueError, json.JSONDecodeError) as exc:
        findings.append(
            Finding(
                rule="L2.version_sync",
                location="orbit-windows/",
                actual=str(exc),
                expected="valid Windows version metadata files",
                fix="Fix JSON/TOML syntax in tauri.conf.json, package.json, and Cargo.toml",
            )
        )
        return findings

    versions = {
        "orbit-app/project.yml": marketing,
        "orbit-windows/src-tauri/tauri.conf.json": str(tauri_conf.get("version", "")),
        "orbit-windows/package.json": str(pkg_json.get("version", "")),
        "orbit-windows/src-tauri/Cargo.toml": cargo_version,
    }
    if len(set(versions.values())) != 1:
        actual_desc = ", ".join(f"{k}={v}" for k, v in versions.items())
        findings.append(
            Finding(
                rule="L2.version_sync",
                location="orbit-app/project.yml + orbit-windows/*",
                actual=actual_desc,
                expected=f"all 4 version declarations equal to {marketing}",
                fix="Synchronize version across project.yml, tauri.conf.json, package.json, and src-tauri/Cargo.toml, then run `cd orbit-app && xcodegen generate`",
            )
        )

    updater = tauri_conf.get("plugins", {}).get("updater", {})
    if (
        not updater.get("pubkey")
        or updater.get("requireSignedVersion") is not True
        or updater.get("dangerousInsecureTransportProtocol")
    ):
        findings.append(
            Finding(
                rule="L2.updater_trust",
                location="orbit-windows/src-tauri/tauri.conf.json",
                actual=json.dumps(updater, ensure_ascii=False),
                expected="non-empty pubkey, requireSignedVersion=true, dangerousInsecureTransportProtocol unset/false",
                fix="Restore signed updater settings under plugins.updater in orbit-windows/src-tauri/tauri.conf.json",
            )
        )

    return findings


def _strip_cfg_test_blocks(rust_source: str) -> str:
    """Remove `#[cfg(test)]` blocks (including mid-file `mod` blocks) by brace depth."""
    lines = rust_source.splitlines(keepends=True)
    out: List[str] = []
    i = 0
    while i < len(lines):
        if re.match(r"^\s*#\[cfg\(test\)\]\s*$", lines[i]):
            i += 1
            depth = 0
            seen_brace = False
            while i < len(lines):
                line = lines[i]
                code = re.sub(r"//.*", "", line)
                code = re.sub(r'"(?:\\.|[^"\\])*"', '""', code)
                opens = code.count("{")
                closes = code.count("}")
                if opens > 0:
                    seen_brace = True
                depth += opens - closes
                i += 1
                if seen_brace and depth <= 0:
                    break
                if not seen_brace and ";" in code:
                    break
            continue
        out.append(lines[i])
        i += 1
    return "".join(out)


def _extract_ffi_rust_symbols(ffi_source: str) -> Set[str]:
    prod_source = _strip_cfg_test_blocks(ffi_source)
    return set(re.findall(r'pub\s+extern\s+"C"\s+fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(', prod_source))


def _extract_header_symbols(header_source: str) -> Set[str]:
    symbols: Set[str] = set()
    for line in header_source.splitlines():
        stripped = line.strip()
        if not stripped.startswith("ORBIT_API "):
            continue
        # Match function name immediately preceding the parameter list `(`
        match = re.search(r"\b([A-Za-z_][A-Za-z0-9_]*)\s*\(", stripped)
        if match:
            symbols.add(match.group(1))
    return symbols


def check_ffi_header_sync(repo_root: Path) -> List[Finding]:
    ffi_path = repo_root / "orbit-rs" / "src" / "ffi.rs"
    header_path = repo_root / "orbit-rs" / "include" / "orbit.h"
    if not ffi_path.is_file() or not header_path.is_file():
        return [
            Finding(
                rule="L2.ffi_header_sync",
                location="orbit-rs/src/ffi.rs <-> orbit-rs/include/orbit.h",
                actual="missing ffi.rs or include/orbit.h",
                expected="both files present",
                fix="Run `./scripts/build-rust.sh` to generate orbit-rs/include/orbit.h",
            )
        ]

    rust_syms = _extract_ffi_rust_symbols(ffi_path.read_text(encoding="utf-8"))
    header_syms = _extract_header_symbols(header_path.read_text(encoding="utf-8"))

    missing_in_header = sorted(rust_syms - header_syms)
    stale_in_header = sorted(header_syms - rust_syms)

    findings: List[Finding] = []
    if missing_in_header:
        findings.append(
            Finding(
                rule="L2.ffi_header_sync",
                location="orbit-rs/include/orbit.h",
                actual=f"missing {len(missing_in_header)} exported FFI symbol(s): {', '.join(missing_in_header)}",
                expected="all `pub extern \"C\" fn` symbols from orbit-rs/src/ffi.rs declared in orbit.h",
                fix="Run `./scripts/build-rust.sh` (or `cargo check --manifest-path orbit-rs/Cargo.toml`) to regenerate orbit-rs/include/orbit.h",
            )
        )
    if stale_in_header:
        findings.append(
            Finding(
                rule="L2.ffi_header_sync",
                location="orbit-rs/include/orbit.h",
                actual=f"stale {len(stale_in_header)} header symbol(s) absent from ffi.rs: {', '.join(stale_in_header)}",
                expected="orbit.h contains only symbols exported by orbit-rs/src/ffi.rs",
                fix="Run `./scripts/build-rust.sh` to regenerate orbit-rs/include/orbit.h",
            )
        )
    return findings


def check_xcodegen_swift_sync(repo_root: Path) -> List[Finding]:
    pbxproj_path = repo_root / "orbit-app" / "Orbit.xcodeproj" / "project.pbxproj"
    if not pbxproj_path.is_file():
        return [
            Finding(
                rule="L2.xcodegen_swift_sync",
                location="orbit-app/Orbit.xcodeproj/project.pbxproj",
                actual="project.pbxproj not found",
                expected="generated Xcode project file",
                fix="Run `cd orbit-app && xcodegen generate && cd ..`",
            )
        ]

    pbxproj = pbxproj_path.read_text(encoding="utf-8")
    missing_files: List[str] = []
    for rel_dir in MACOS_SWIFT_SOURCE_DIRS:
        base = repo_root / rel_dir
        if not base.is_dir():
            continue
        for swift_file in sorted(base.rglob("*.swift")):
            rel_parts = swift_file.relative_to(base).parts
            if "Fixtures" in rel_parts or "DerivedData" in rel_parts:
                continue
            name = swift_file.name
            if not re.search(rf'(?:^|[/\s"=]){re.escape(name)}(?:["\s;,]|$)', pbxproj):
                missing_files.append(str(swift_file.relative_to(repo_root)))

    if not missing_files:
        return []
    return [
        Finding(
            rule="L2.xcodegen_swift_sync",
            location="orbit-app/Orbit.xcodeproj/project.pbxproj",
            actual=f"Swift source(s) missing from project.pbxproj: {', '.join(missing_files)}",
            expected="every Swift file under orbit-app target directories registered in project.pbxproj",
            fix="Run `cd orbit-app && xcodegen generate && cd ..` (never hand-edit project.pbxproj)",
        )
    ]


def _extract_known_permissions(manifest_rs: str) -> Set[str]:
    match = re.search(
        r"pub\s+const\s+KNOWN_PERMISSIONS\s*:\s*&\[&str\]\s*=\s*&\[(.*?)\];",
        manifest_rs,
        re.DOTALL,
    )
    if not match:
        return set()
    return set(re.findall(r'"([^"]+)"', match.group(1)))


def _parse_manifest_yaml_fields(raw: str) -> Tuple[Optional[str], Optional[str], List[str], List[str], List[str]]:
    """Extract apiVersion, id, permissions, webview entries, and mcpNames from manifest.yaml."""
    api_version: Optional[str] = None
    plugin_id: Optional[str] = None
    permissions: List[str] = []
    webview_entries: List[str] = []
    mcp_names: List[str] = []

    in_permissions = False
    perm_indent = 0
    in_panels = False
    panels_indent = 0
    cur_panel_renderer: Optional[str] = None
    cur_panel_entry: Optional[str] = None

    def flush_panel() -> None:
        nonlocal cur_panel_renderer, cur_panel_entry
        if cur_panel_renderer == "webview":
            webview_entries.append(cur_panel_entry or "")
        cur_panel_renderer = None
        cur_panel_entry = None

    for raw_line in raw.splitlines():
        line = re.sub(r"\s+#.*$", "", raw_line)
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip(" "))

        if indent == 0:
            if in_permissions:
                in_permissions = False
            if in_panels:
                flush_panel()
                in_panels = False

            m_api = re.match(r'^apiVersion\s*:\s*"?([^"\s]+)"?$', stripped)
            if m_api:
                api_version = m_api.group(1)
                continue
            m_id = re.match(r'^id\s*:\s*"?([^"\s]+)"?$', stripped)
            if m_id:
                plugin_id = m_id.group(1)
                continue
            if re.match(r"^permissions\s*:\s*\[\s*\]\s*$", stripped):
                continue
            m_inline_perm = re.match(r"^permissions\s*:\s*\[(.+)\]\s*$", stripped)
            if m_inline_perm:
                for item in m_inline_perm.group(1).split(","):
                    val = item.strip().strip('"').strip("'")
                    if val:
                        permissions.append(val)
                continue
            if re.match(r"^permissions\s*:\s*$", stripped):
                in_permissions = True
                perm_indent = indent
                continue

        if in_permissions:
            if indent <= perm_indent and not stripped.startswith("-"):
                in_permissions = False
            elif stripped.startswith("- "):
                val = stripped[2:].strip().strip('"').strip("'")
                if val:
                    permissions.append(val)
                continue

        if re.match(r"^panels\s*:\s*$", stripped):
            in_panels = True
            panels_indent = indent
            flush_panel()
            continue

        if in_panels:
            if indent <= panels_indent and not stripped.startswith("-"):
                flush_panel()
                in_panels = False
            else:
                body = stripped
                if body.startswith("- "):
                    flush_panel()
                    body = body[2:].strip()
                m_rend = re.match(r'^renderer\s*:\s*"?([^"\s]+)"?$', body)
                if m_rend:
                    cur_panel_renderer = m_rend.group(1)
                m_entry = re.match(r'^entry\s*:\s*"?([^"\s]+)"?$', body)
                if m_entry:
                    cur_panel_entry = m_entry.group(1)

        m_mcp = re.match(r'^(?:-\s+)?mcpName\s*:\s*"?([^"\s]+)"?$', stripped)
        if m_mcp:
            mcp_names.append(m_mcp.group(1))

    flush_panel()
    return api_version, plugin_id, permissions, webview_entries, mcp_names


def check_plugin_manifests(repo_root: Path) -> List[Finding]:
    manifest_rs_path = repo_root / "orbit-rs" / "src" / "plugins" / "manifest.rs"
    if not manifest_rs_path.is_file():
        return []
    known_permissions = _extract_known_permissions(manifest_rs_path.read_text(encoding="utf-8"))
    if not known_permissions:
        return [
            Finding(
                rule="L2.plugin_manifest_contracts",
                location="orbit-rs/src/plugins/manifest.rs",
                actual="could not parse KNOWN_PERMISSIONS",
                expected="non-empty pub const KNOWN_PERMISSIONS: &[&str]",
                fix="Ensure KNOWN_PERMISSIONS is defined in orbit-rs/src/plugins/manifest.rs",
            )
        ]

    plugins_root = repo_root / "plugins"
    if not plugins_root.is_dir():
        return []

    findings: List[Finding] = []
    for manifest_file in sorted(plugins_root.glob("*/manifest.yaml")):
        rel = str(manifest_file.relative_to(repo_root))
        raw = manifest_file.read_text(encoding="utf-8")
        api_version, plugin_id, permissions, webview_entries, mcp_names = _parse_manifest_yaml_fields(raw)

        if api_version not in ("orbit.plugin/v1", "orbit.plugin/v1.1"):
            findings.append(
                Finding(
                    rule="L2.plugin_manifest_contracts",
                    location=rel,
                    actual=f"apiVersion={api_version}",
                    expected="orbit.plugin/v1 or orbit.plugin/v1.1",
                    fix=f"Set valid apiVersion in {rel}",
                )
            )
        if not plugin_id or not re.fullmatch(r"[A-Za-z0-9._-]+", plugin_id):
            findings.append(
                Finding(
                    rule="L2.plugin_manifest_contracts",
                    location=rel,
                    actual=f"id={plugin_id}",
                    expected="non-empty [A-Za-z0-9._-]+ plugin id",
                    fix=f"Fix plugin id in {rel}",
                )
            )
        for perm in permissions:
            base = perm.split(":", 1)[0].strip()
            if base not in known_permissions:
                findings.append(
                    Finding(
                        rule="L2.plugin_manifest_contracts",
                        location=rel,
                        actual=f"unknown permission '{perm}'",
                        expected=f"permission base in {sorted(known_permissions)}",
                        fix=f"Use a supported permission in {rel} or register '{base}' in orbit-rs/src/plugins/manifest.rs",
                    )
                )
        for entry in webview_entries:
            if not entry or entry.startswith("/") or "\\" in entry or ".." in Path(entry).parts:
                findings.append(
                    Finding(
                        rule="L2.plugin_manifest_contracts",
                        location=rel,
                        actual=f"invalid webview entry '{entry}'",
                        expected="relative path inside plugin directory without traversal",
                        fix=f"Set a safe relative webview entry (e.g. ui/index.html) in {rel}",
                    )
                )
        seen_mcp: Set[str] = set()
        for name in mcp_names:
            if name in seen_mcp:
                findings.append(
                    Finding(
                        rule="L2.plugin_manifest_contracts",
                        location=rel,
                        actual=f"duplicate mcpName '{name}'",
                        expected="unique mcpName per plugin",
                        fix=f"Deduplicate aiTools[].mcpName in {rel}",
                    )
                )
            seen_mcp.add(name)

    return findings


def _git_working_tree_paths(repo_root: Path) -> Tuple[Set[str], Optional[str]]:
    if not (repo_root / ".git").exists():
        return set(), None
    status = subprocess.run(
        ["git", "status", "--porcelain=v1", "-uall"],
        cwd=repo_root,
        capture_output=True,
        text=True,
    )
    if status.returncode != 0:
        detail = (status.stderr or status.stdout).strip() or f"exit {status.returncode}"
        return set(), f"git status failed: {detail}"
    modified: Set[str] = set()
    for line in status.stdout.splitlines():
        if len(line) >= 4:
            path_part = line[3:]
            if " -> " in path_part:
                for side in path_part.split(" -> ", 1):
                    modified.add(side.strip().strip('"'))
            else:
                modified.add(path_part.strip().strip('"'))
    return modified, None


def _git_diff_paths(repo_root: Path, diff_base: str) -> Tuple[Set[str], Optional[str]]:
    diff = subprocess.run(
        ["git", "diff", "--name-only", f"{diff_base}...HEAD"],
        cwd=repo_root,
        capture_output=True,
        text=True,
    )
    if diff.returncode != 0:
        detail = (diff.stderr or diff.stdout).strip() or f"exit {diff.returncode}"
        return set(), f"git diff {diff_base}...HEAD failed: {detail}"
    return {line.strip() for line in diff.stdout.splitlines() if line.strip()}, None


def _is_bot_only_signed_feed_history(
    repo_root: Path, diff_base: str, rel_path: str
) -> Tuple[bool, str]:
    log = subprocess.run(
        ["git", "log", "--format=%an|%ae|%cn|%ce", f"{diff_base}..HEAD", "--", rel_path],
        cwd=repo_root,
        capture_output=True,
        text=True,
    )
    if log.returncode != 0:
        detail = (log.stderr or log.stdout).strip() or f"exit {log.returncode}"
        return False, f"git log failed for {rel_path}: {detail}"
    identities = [line.strip() for line in log.stdout.splitlines() if line.strip()]
    if not identities:
        return False, f"diff modified {rel_path} without verifiable bot commits in {diff_base}..HEAD"
    non_bot = sorted({ident for ident in identities if ident != SIGNED_FEED_BOT_IDENTITY})
    if non_bot:
        return False, f"non-bot commit(s) modified {rel_path}: {', '.join(non_bot)}"
    return True, ""


def check_signed_feeds_guard(
    repo_root: Path,
    allow_signed_feeds: bool = False,
    diff_base: Optional[str] = None,
    modified_paths: Optional[Iterable[str]] = None,
) -> List[Finding]:
    if allow_signed_feeds:
        return []
    if modified_paths is not None:
        touched = sorted(p for p in PROTECTED_SIGNED_FEEDS if p in set(modified_paths))
        if not touched:
            return []
        return [
            Finding(
                rule="L2.signed_feeds_guard",
                location=", ".join(touched),
                actual=f"signed release feed(s) modified in working tree/diff: {', '.join(touched)}",
                expected="signed update feeds are only updated by release CI (.github/workflows/release.yml)",
                fix=f"Revert manual edits (`git checkout -- {' '.join(touched)}`) or pass `--allow-signed-feeds` only in release bot runs",
            )
        ]

    findings: List[Finding] = []
    dirty_paths, status_err = _git_working_tree_paths(repo_root)
    if status_err:
        findings.append(
            Finding(
                rule="L2.signed_feeds_guard",
                location=".git",
                actual=status_err,
                expected="working tree inspectable via `git status` (fail-closed)",
                fix="Repair git working tree state or re-run from repository root",
            )
        )
        return findings

    dirty_feeds = sorted(p for p in PROTECTED_SIGNED_FEEDS if p in dirty_paths)
    if dirty_feeds:
        findings.append(
            Finding(
                rule="L2.signed_feeds_guard",
                location=", ".join(dirty_feeds),
                actual=f"signed release feed(s) modified in working tree: {', '.join(dirty_feeds)}",
                expected="signed update feeds are never edited manually in the working tree",
                fix=f"Revert manual edits (`git checkout -- {' '.join(dirty_feeds)}`) or pass `--allow-signed-feeds` only in release bot runs",
            )
        )

    if diff_base:
        diff_paths, diff_err = _git_diff_paths(repo_root, diff_base)
        if diff_err:
            findings.append(
                Finding(
                    rule="L2.signed_feeds_guard",
                    location=f"git diff {diff_base}...HEAD",
                    actual=diff_err,
                    expected=f"reachable git ref `{diff_base}` with full commit history (fail-closed)",
                    fix=f"Fetch full history (`git fetch --unshallow` or `fetch-depth: 0`) and pass a valid `--diff-base`",
                )
            )
            return findings

        committed_feeds = sorted(
            p for p in PROTECTED_SIGNED_FEEDS if p in diff_paths and p not in dirty_feeds
        )
        for feed in committed_feeds:
            bot_only, reason = _is_bot_only_signed_feed_history(repo_root, diff_base, feed)
            if not bot_only:
                findings.append(
                    Finding(
                        rule="L2.signed_feeds_guard",
                        location=feed,
                        actual=reason,
                        expected=f"only `{SIGNED_FEED_BOT_IDENTITY}` release commits may touch signed update feeds",
                        fix=f"Remove manual edits to {feed} from branch history or pass `--allow-signed-feeds` only in release bot runs",
                    )
                )
    return findings


def check_agent_rules_hygiene(repo_root: Path) -> List[Finding]:
    findings: List[Finding] = []
    agents_md = repo_root / "AGENTS.md"
    if agents_md.is_file():
        size = agents_md.stat().st_size
        if size >= AGENTS_MD_MAX_BYTES:
            findings.append(
                Finding(
                    rule="L2.agent_rules_hygiene",
                    location="AGENTS.md",
                    actual=f"{size} bytes",
                    expected=f"< {AGENTS_MD_MAX_BYTES} bytes",
                    fix="Move detailed reference material from AGENTS.md to .agents/references/",
                )
            )

    claude_md = repo_root / "CLAUDE.md"
    if claude_md.is_file():
        content = claude_md.read_text(encoding="utf-8").strip()
        if content != "@AGENTS.md":
            findings.append(
                Finding(
                    rule="L2.agent_rules_hygiene",
                    location="CLAUDE.md",
                    actual=f"content length={len(content)} (not `@AGENTS.md`)",
                    expected="exact `@AGENTS.md` pointer to avoid rule duplication",
                    fix="Keep CLAUDE.md as `@AGENTS.md` and maintain rules only in AGENTS.md",
                )
            )

    skills_dir = repo_root / ".agents" / "skills"
    if skills_dir.is_dir():
        for skill_md in sorted(skills_dir.glob("*/SKILL.md")):
            text = skill_md.read_text(encoding="utf-8")
            m = re.match(r"^---\n(.*?)\n---\n", text, re.DOTALL)
            if not m or "name:" not in m.group(1) or "description:" not in m.group(1):
                findings.append(
                    Finding(
                        rule="L2.agent_rules_hygiene",
                        location=str(skill_md.relative_to(repo_root)),
                        actual="missing or incomplete YAML frontmatter",
                        expected="YAML frontmatter containing `name:` and `description:`",
                        fix=f"Add valid YAML frontmatter to {skill_md.relative_to(repo_root)}",
                    )
                )

    codex_dir = repo_root / ".codex" / "agents"
    if codex_dir.is_dir():
        try:
            import tomllib  # type: ignore[import-not-found]
        except ModuleNotFoundError:
            tomllib = None
        for toml_file in sorted(codex_dir.glob("*.toml")):
            raw = toml_file.read_text(encoding="utf-8")
            if tomllib is not None:
                try:
                    tomllib.loads(raw)
                except Exception as exc:
                    findings.append(
                        Finding(
                            rule="L2.agent_rules_hygiene",
                            location=str(toml_file.relative_to(repo_root)),
                            actual=f"invalid TOML: {exc}",
                            expected="valid TOML syntax",
                            fix=f"Fix TOML syntax in {toml_file.relative_to(repo_root)}",
                        )
                    )
            else:
                if '"""' in raw and raw.count('"""') % 2 != 0:
                    findings.append(
                        Finding(
                            rule="L2.agent_rules_hygiene",
                            location=str(toml_file.relative_to(repo_root)),
                            actual="unclosed triple-quoted string in TOML",
                            expected="balanced triple quotes in TOML",
                            fix=f"Close triple-quoted string in {toml_file.relative_to(repo_root)}",
                        )
                    )
                if not re.search(r'^\s*name\s*=\s*"[^"]+"', raw, re.MULTILINE):
                    findings.append(
                        Finding(
                            rule="L2.agent_rules_hygiene",
                            location=str(toml_file.relative_to(repo_root)),
                            actual="missing `name = \"...\"` declaration",
                            expected="valid agent TOML with `name` field",
                            fix=f"Add `name = \"...\"` in {toml_file.relative_to(repo_root)}",
                        )
                    )

    return findings


def check_secret_field_authority(repo_root: Path) -> List[Finding]:
    findings: List[Finding] = []
    redact_path = repo_root / "orbit-rs" / "src" / "redact.rs"
    if not redact_path.is_file():
        return []
    redact_src = redact_path.read_text(encoding="utf-8")
    match = re.search(
        r"pub\s+const\s+CREDENTIAL_JSON_FIELDS\s*:\s*&\[&str\]\s*=\s*&\[(.*?)\];",
        redact_src,
        re.DOTALL,
    )
    if not match:
        return [
            Finding(
                rule="L2.secret_field_authority",
                location="orbit-rs/src/redact.rs",
                actual="CREDENTIAL_JSON_FIELDS constant not found",
                expected=f"CREDENTIAL_JSON_FIELDS containing {list(REQUIRED_SECRET_JSON_FIELDS)}",
                fix="Define `pub const CREDENTIAL_JSON_FIELDS` in orbit-rs/src/redact.rs",
            )
        ]

    declared = set(re.findall(r'"([^"]+)"', match.group(1)))
    missing_fields = [f for f in REQUIRED_SECRET_JSON_FIELDS if f not in declared]
    if missing_fields:
        findings.append(
            Finding(
                rule="L2.secret_field_authority",
                location="orbit-rs/src/redact.rs",
                actual=f"CREDENTIAL_JSON_FIELDS missing: {', '.join(missing_fields)}",
                expected=f"all required fields present: {', '.join(REQUIRED_SECRET_JSON_FIELDS)}",
                fix="Add missing secret fields to CREDENTIAL_JSON_FIELDS in orbit-rs/src/redact.rs",
            )
        )

    for rel in ("orbit-rs/src/desktop.rs", "orbit-rs/src/desktop_config.rs", "orbit-rs/src/ffi.rs"):
        path = repo_root / rel
        if not path.is_file():
            continue
        src = _strip_cfg_test_blocks(path.read_text(encoding="utf-8"))
        if "strip_secret_fields" not in src:
            findings.append(
                Finding(
                    rule="L2.secret_field_authority",
                    location=rel,
                    actual="does not call `strip_secret_fields`",
                    expected="use `crate::redact::strip_secret_fields` instead of hand-coded field lists",
                    fix=f"Route non-secret export/DTO stripping in {rel} through `crate::redact::strip_secret_fields`",
                )
            )
    return findings


def run_all_checks(
    repo_root: Path,
    allow_signed_feeds: bool = False,
    diff_base: Optional[str] = None,
) -> List[Finding]:
    findings: List[Finding] = []
    findings.extend(check_version_sync(repo_root))
    findings.extend(check_ffi_header_sync(repo_root))
    findings.extend(check_xcodegen_swift_sync(repo_root))
    findings.extend(check_plugin_manifests(repo_root))
    findings.extend(check_secret_field_authority(repo_root))
    findings.extend(check_signed_feeds_guard(repo_root, allow_signed_feeds=allow_signed_feeds, diff_base=diff_base))
    findings.extend(check_agent_rules_hygiene(repo_root))
    return findings


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Run read-only Orbit L2 static contract checks.")
    parser.add_argument("--repo-root", default=".", help="Repository root directory")
    parser.add_argument("--diff-base", default=None, help="Optional git ref for PR diff checks")
    parser.add_argument(
        "--allow-signed-feeds",
        action="store_true",
        help="Allow modifications to CI-signed update feeds",
    )
    args = parser.parse_args(argv)

    repo_root = Path(args.repo_root).resolve()
    findings = run_all_checks(
        repo_root,
        allow_signed_feeds=args.allow_signed_feeds,
        diff_base=args.diff_base,
    )
    if findings:
        for item in findings:
            print(item.format(), file=sys.stderr)
        print(f"\nContract checks failed: {len(findings)} issue(s).", file=sys.stderr)
        return 1

    print("Contract checks passed: version_sync, ffi_header_sync, xcodegen_swift_sync, plugin_manifest_contracts, secret_field_authority, signed_feeds_guard, agent_rules_hygiene")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
