from __future__ import annotations

import argparse
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = SCRIPTS_DIR.parent
sys.path.insert(0, str(SCRIPTS_DIR))

import check  # noqa: E402
import check_contracts  # noqa: E402


def _seed_minimal_repo(root: Path) -> None:
    (root / "orbit-app" / "Orbit.xcodeproj").mkdir(parents=True)
    (root / "orbit-app" / "Orbit").mkdir(parents=True)
    (root / "orbit-windows" / "src-tauri").mkdir(parents=True)
    (root / "orbit-rs" / "src" / "plugins").mkdir(parents=True)
    (root / "orbit-rs" / "include").mkdir(parents=True)
    (root / "plugins" / "com.orbit.sample").mkdir(parents=True)
    (root / ".agents" / "skills" / "sample").mkdir(parents=True)
    (root / ".codex" / "agents").mkdir(parents=True)

    (root / "orbit-app" / "project.yml").write_text(
        'MARKETING_VERSION: "0.2.0"\nCURRENT_PROJECT_VERSION: "40"\n',
        encoding="utf-8",
    )
    (root / "orbit-app" / "Orbit" / "App.swift").write_text("// swift\n", encoding="utf-8")
    (root / "orbit-app" / "Orbit.xcodeproj" / "project.pbxproj").write_text(
        "/* App.swift */\n",
        encoding="utf-8",
    )
    (root / "orbit-windows" / "package.json").write_text(
        json.dumps({"name": "orbit-windows", "version": "0.2.0"}),
        encoding="utf-8",
    )
    (root / "orbit-windows" / "src-tauri" / "Cargo.toml").write_text(
        '[package]\nname = "orbit-windows"\nversion = "0.2.0"\n',
        encoding="utf-8",
    )
    (root / "orbit-windows" / "src-tauri" / "tauri.conf.json").write_text(
        json.dumps(
            {
                "version": "0.2.0",
                "plugins": {"updater": {"pubkey": "pk-test", "requireSignedVersion": True}},
            }
        ),
        encoding="utf-8",
    )
    (root / "orbit-rs" / "src" / "ffi.rs").write_text(
        '#[no_mangle]\npub extern "C" fn orbit_ping() -> i32 { strip_secret_fields(); 0 }\n'
        '#[cfg(test)]\nmod mid_tests {\n    pub extern "C" fn orbit_test_only() {}\n}\n'
        '#[no_mangle]\npub extern "C" fn orbit_after_mid_tests() -> i32 { 0 }\n',
        encoding="utf-8",
    )
    (root / "orbit-rs" / "src" / "redact.rs").write_text(
        'pub const CREDENTIAL_JSON_FIELDS: &[&str] = &["password", "private_key", "key_passphrase", "proxy_password"];\n',
        encoding="utf-8",
    )
    (root / "orbit-rs" / "src" / "desktop.rs").write_text(
        "fn redact() { crate::redact::strip_secret_fields(); }\n",
        encoding="utf-8",
    )
    (root / "orbit-rs" / "src" / "desktop_config.rs").write_text(
        "fn export() { crate::redact::strip_secret_fields(); }\n",
        encoding="utf-8",
    )
    (root / "orbit-rs" / "include" / "orbit.h").write_text(
        "ORBIT_API int32_t orbit_ping(void);\n"
        "ORBIT_API int32_t orbit_after_mid_tests(void);\n",
        encoding="utf-8",
    )
    (root / "orbit-rs" / "src" / "plugins" / "manifest.rs").write_text(
        'pub const KNOWN_PERMISSIONS: &[&str] = &["panel.render", "ai.tool"];\n',
        encoding="utf-8",
    )
    (root / "plugins" / "com.orbit.sample" / "manifest.yaml").write_text(
        "apiVersion: orbit.plugin/v1.1\n"
        "id: com.orbit.sample\n"
        "permissions:\n"
        "  - panel.render\n"
        "  - ai.tool\n"
        "contributes:\n"
        "  panels:\n"
        "    - id: main\n"
        "      renderer: webview\n"
        "      entry: ui/index.html\n",
        encoding="utf-8",
    )
    (root / "AGENTS.md").write_text("# AGENTS\n", encoding="utf-8")
    (root / "CLAUDE.md").write_text("@AGENTS.md\n", encoding="utf-8")
    (root / ".agents" / "skills" / "sample" / "SKILL.md").write_text(
        "---\nname: sample\ndescription: test\n---\n# Body\n",
        encoding="utf-8",
    )
    (root / ".codex" / "agents" / "reviewer.toml").write_text(
        'name = "reviewer"\ndeveloper_instructions = """\nok\n"""\n',
        encoding="utf-8",
    )


class ContractChecksTests(unittest.TestCase):
    def test_real_repository_passes_contract_checks(self) -> None:
        findings = check_contracts.run_all_checks(REPO_ROOT)
        self.assertEqual(findings, [], "\n".join(f.format() for f in findings))

    def test_minimal_valid_repo_passes_without_mutating_files(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _seed_minimal_repo(root)
            before = {p: p.read_bytes() for p in root.rglob("*") if p.is_file()}
            findings = check_contracts.run_all_checks(root)
            after = {p: p.read_bytes() for p in root.rglob("*") if p.is_file()}
            self.assertEqual(findings, [])
            self.assertEqual(before, after)

    def test_detects_version_drift_and_insecure_updater(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _seed_minimal_repo(root)
            (root / "orbit-windows" / "package.json").write_text(
                json.dumps({"name": "orbit-windows", "version": "0.2.1"}),
                encoding="utf-8",
            )
            (root / "orbit-windows" / "src-tauri" / "tauri.conf.json").write_text(
                json.dumps(
                    {
                        "version": "0.2.0",
                        "plugins": {"updater": {"pubkey": "pk", "requireSignedVersion": False}},
                    }
                ),
                encoding="utf-8",
            )
            rules = {f.rule for f in check_contracts.check_version_sync(root)}
            self.assertIn("L2.version_sync", rules)
            self.assertIn("L2.updater_trust", rules)

    def test_detects_ffi_header_missing_and_stale_symbols(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _seed_minimal_repo(root)
            (root / "orbit-rs" / "src" / "ffi.rs").write_text(
                'pub extern "C" fn orbit_ping() -> i32 { 0 }\n'
                'pub extern "C" fn orbit_new_export() -> i32 { 0 }\n',
                encoding="utf-8",
            )
            (root / "orbit-rs" / "include" / "orbit.h").write_text(
                "ORBIT_API int32_t orbit_ping(void);\n"
                "ORBIT_API int32_t orbit_removed_export(void);\n",
                encoding="utf-8",
            )
            findings = check_contracts.check_ffi_header_sync(root)
            self.assertEqual(len(findings), 2)
            self.assertTrue(any("orbit_new_export" in f.actual for f in findings))
            self.assertTrue(any("orbit_removed_export" in f.actual for f in findings))

    def test_detects_unregistered_swift_file_and_ignores_fixtures(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _seed_minimal_repo(root)
            # Legitimate counterexample: Fixture Swift file should NOT trigger false positive
            fixtures = root / "orbit-app" / "OrbitUITests" / "Fixtures"
            fixtures.mkdir(parents=True)
            (fixtures / "SampleFixture.swift").write_text("// fixture\n", encoding="utf-8")
            self.assertEqual(check_contracts.check_xcodegen_swift_sync(root), [])

            # Violation: real target Swift file missing from project.pbxproj
            (root / "orbit-app" / "Orbit" / "ForgottenView.swift").write_text("// view\n", encoding="utf-8")
            findings = check_contracts.check_xcodegen_swift_sync(root)
            self.assertEqual(len(findings), 1)
            self.assertIn("ForgottenView.swift", findings[0].actual)

    def test_xcodegen_swift_sync_uses_boundary_match_not_substring(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _seed_minimal_repo(root)
            (root / "orbit-app" / "Orbit.xcodeproj" / "project.pbxproj").write_text(
                "/* OrbitApp.swift in Sources */\npath = OrbitApp.swift;\n",
                encoding="utf-8",
            )
            # OrbitApp.swift must NOT falsely satisfy unregistered App.swift
            findings = check_contracts.check_xcodegen_swift_sync(root)
            self.assertEqual(len(findings), 1)
            self.assertIn("App.swift", findings[0].actual)

    def test_detects_invalid_plugin_permission_traversal_and_duplicate_mcp_name(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _seed_minimal_repo(root)
            (root / "plugins" / "com.orbit.sample" / "manifest.yaml").write_text(
                "apiVersion: orbit.plugin/v1.1\n"
                "id: com.orbit.sample\n"
                "permissions:\n"
                "  - bogus.perm\n"
                "contributes:\n"
                "  panels:\n"
                "    - id: bad\n"
                "      renderer: webview\n"
                "      entry: ../escape.html\n"
                "  aiTools:\n"
                "    - id: t1\n"
                "      mcpName: dup_tool\n"
                "    - id: t2\n"
                "      mcpName: dup_tool\n",
                encoding="utf-8",
            )
            findings = check_contracts.check_plugin_manifests(root)
            self.assertEqual(len(findings), 3)
            actuals = "\n".join(f.actual for f in findings)
            self.assertIn("bogus.perm", actuals)
            self.assertIn("../escape.html", actuals)
            self.assertIn("dup_tool", actuals)

    def test_signed_feeds_guard_blocks_manual_edits_and_allows_explicit_override(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            findings = check_contracts.check_signed_feeds_guard(
                root, modified_paths=["docs/appcast.xml", "README.md"]
            )
            self.assertEqual(len(findings), 1)
            self.assertIn("docs/appcast.xml", findings[0].location)

            allowed = check_contracts.check_signed_feeds_guard(
                root, allow_signed_feeds=True, modified_paths=["docs/appcast.xml"]
            )
            self.assertEqual(allowed, [])

    def test_signed_feeds_guard_allows_bot_history_blocks_human_dirty_and_bad_base(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "docs").mkdir()
            feed = root / "docs" / "appcast.xml"
            feed.write_text("<rss>v1</rss>\n", encoding="utf-8")
            human_env = {
                "GIT_AUTHOR_NAME": "Developer",
                "GIT_AUTHOR_EMAIL": "dev@example.com",
                "GIT_COMMITTER_NAME": "Developer",
                "GIT_COMMITTER_EMAIL": "dev@example.com",
            }
            bot_env = {
                "GIT_AUTHOR_NAME": "github-actions[bot]",
                "GIT_AUTHOR_EMAIL": "41898282+github-actions[bot]@users.noreply.github.com",
                "GIT_COMMITTER_NAME": "github-actions[bot]",
                "GIT_COMMITTER_EMAIL": "41898282+github-actions[bot]@users.noreply.github.com",
            }
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            subprocess.run(["git", "add", "docs/appcast.xml"], cwd=root, check=True)
            subprocess.run(["git", "commit", "-q", "-m", "init"], cwd=root, env=human_env, check=True)

            # 1. Release bot commit in diff_base..HEAD (e.g. develop -> main PR) MUST be allowed
            feed.write_text("<rss>v2-signed-by-bot</rss>\n", encoding="utf-8")
            subprocess.run(["git", "add", "docs/appcast.xml"], cwd=root, check=True)
            subprocess.run(["git", "commit", "-q", "-m", "chore: update appcast"], cwd=root, env=bot_env, check=True)
            self.assertEqual(check_contracts.check_signed_feeds_guard(root, diff_base="HEAD~1"), [])

            # 2. Dirty working-tree edit MUST ALWAYS be blocked, even over a bot commit
            feed.write_text("<rss>dirty-manual</rss>\n", encoding="utf-8")
            dirty_caught = check_contracts.check_signed_feeds_guard(root, diff_base="HEAD~1")
            self.assertEqual(len(dirty_caught), 1)
            self.assertIn("working tree", dirty_caught[0].actual)
            subprocess.run(["git", "checkout", "--", "docs/appcast.xml"], cwd=root, check=True)

            # 2b. Staged `git mv` moving a signed feed away MUST also be caught in working tree
            subprocess.run(["git", "mv", "docs/appcast.xml", "docs/appcast-moved.xml"], cwd=root, check=True)
            mv_caught = check_contracts.check_signed_feeds_guard(root)
            self.assertEqual(len(mv_caught), 1)
            self.assertIn("docs/appcast.xml", mv_caught[0].location)
            subprocess.run(["git", "mv", "docs/appcast-moved.xml", "docs/appcast.xml"], cwd=root, check=True)

            # 3. Human commit touching signed feed MUST be caught via diff_base
            feed.write_text("<rss>hand-edited</rss>\n", encoding="utf-8")
            subprocess.run(["git", "add", "docs/appcast.xml"], cwd=root, check=True)
            subprocess.run(["git", "commit", "-q", "-m", "manual feed edit"], cwd=root, env=human_env, check=True)
            self.assertEqual(check_contracts.check_signed_feeds_guard(root), [])
            human_caught = check_contracts.check_signed_feeds_guard(root, diff_base="HEAD~2")
            self.assertEqual(len(human_caught), 1)
            self.assertIn("docs/appcast.xml", human_caught[0].location)
            self.assertIn("non-bot", human_caught[0].actual)

            # 4. Unreachable diff_base MUST fail closed instead of silently passing
            bad_base = check_contracts.check_signed_feeds_guard(root, diff_base="refs/heads/nonexistent-base")
            self.assertEqual(len(bad_base), 1)
            self.assertIn("failed", bad_base[0].actual)

    def test_build_rs_rerun_and_crlf_and_check_py_plan_hygiene(self) -> None:
        build_rs = (REPO_ROOT / "orbit-rs" / "build.rs").read_text(encoding="utf-8")
        self.assertIn("cargo:rerun-if-changed=include/orbit.h", build_rs)
        self.assertIn(r'replace("\r\n", "\n")', build_rs)

        ci_yml = (REPO_ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
        self.assertIn('github.event_name }}" = "push"', ci_yml)
        self.assertIn("--diff-base $BEFORE", ci_yml)

        pre_push = (REPO_ROOT / ".githooks" / "pre-push").read_text(encoding="utf-8")
        self.assertIn("--diff-base", pre_push)

        with mock.patch.object(check, "_has_playwright_chromium", return_value=False):
            for mode in ("fast", "all"):
                ns = argparse.Namespace(
                    mode=mode,
                    with_macos=False,
                    require_e2e=False,
                    diff_base=None,
                    allow_signed_feeds=False,
                )
                steps, _ = check.build_plan(ns)
                names = [name for name, *_ in steps]
                self.assertEqual(len(names), len(set(names)), f"duplicate step names in {mode}: {names}")
                for name, cmd, _, extra_env in steps:
                    if cmd and "python" in Path(cmd[0]).name.lower():
                        self.assertEqual(
                            extra_env.get("PYTHONDONTWRITEBYTECODE"),
                            "1",
                            f"Python step {name} must disable bytecode writes to keep working tree clean",
                        )

        with mock.patch.object(check.subprocess, "run", side_effect=FileNotFoundError("node")):
            self.assertFalse(check._has_playwright_chromium())
        with mock.patch.object(check.subprocess, "run", side_effect=subprocess.TimeoutExpired("node", 15)):
            self.assertFalse(check._has_playwright_chromium())

    def test_agent_rules_hygiene_detects_oversized_agents_and_drifted_claude_md(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _seed_minimal_repo(root)
            (root / "AGENTS.md").write_text("x" * 24_500, encoding="utf-8")
            (root / "CLAUDE.md").write_text("duplicated rules\n", encoding="utf-8")
            findings = check_contracts.check_agent_rules_hygiene(root)
            self.assertEqual(len(findings), 2)

    def test_secret_field_authority_catches_missing_proxy_password_and_bypassed_caller(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _seed_minimal_repo(root)
            (root / "orbit-rs" / "src" / "redact.rs").write_text(
                'pub const CREDENTIAL_JSON_FIELDS: &[&str] = &["password", "private_key", "key_passphrase"];\n',
                encoding="utf-8",
            )
            (root / "orbit-rs" / "src" / "desktop_config.rs").write_text(
                'fn export() { /* manual remove */ }\n',
                encoding="utf-8",
            )
            findings = check_contracts.check_secret_field_authority(root)
            self.assertEqual(len(findings), 2)
            joined = "\n".join(f.actual for f in findings)
            self.assertIn("proxy_password", joined)
            self.assertIn("strip_secret_fields", joined)


if __name__ == "__main__":
    unittest.main()
