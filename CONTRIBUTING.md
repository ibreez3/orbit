# Contributing to Hostwren

Thank you for your interest in contributing to Hostwren! Whether you are fixing a bug, improving macOS/Windows parity, adding a theme, or publishing a plugin, your help is welcome.

> 中文读者可同时参考架构与开发约定文档 [AGENTS.md](AGENTS.md) 与 [插件接入与开发手册](docs/plugin-guide.md)。

## Ways to Contribute

- **Report bugs & request features** via [GitHub Issues](https://github.com/ibreez3/orbit/issues/new/choose).
- **Ask questions & share workflows** in [GitHub Discussions](https://github.com/ibreez3/orbit/discussions).
- **Contribute plugins** to the official online marketplace repository [ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins) (L1 zero-code YAML packs or L2 JSON-RPC 2.0 plugins).
- **Submit code, themes, or documentation** via Pull Requests against `develop`.

## Repository Layout

| Directory | Stack | Purpose |
| --- | --- | --- |
| `orbit-rs/` | Rust (`ssh2`, `rusqlite`, `aes-gcm`) | Shared SSH, SFTP, database, crypto, and OPP v1.0 plugin host |
| `orbit-app/` | SwiftUI + AppKit + SwiftTerm | Native macOS desktop client, `orbit-cli`, and `orbit-mcp` |
| `orbit-windows/` | Tauri 2 + React + TypeScript + xterm.js | Windows desktop client sharing `orbit-rs` |
| `scripts/` | Python / Shell / PowerShell | Build, signing, packaging, and manifest verification |
| `docs/` | Markdown | Guides, protocol specifications, and release feeds |

## Development Setup

### Prerequisites

- **Rust Core (all platforms)**: Rust >= 1.77 via `rustup`
- **macOS Client**: macOS 13.0+, Xcode 27.2+, `rustup target add aarch64-apple-darwin`, XcodeGen (`brew install xcodegen`)
- **Windows Client / Frontend**: Node.js 20+, npm, and Rust Windows toolchain (for Tauri bundling)

### Common Commands

```bash
# 0. Run unified read-only local quality checks (fast / full)
make check-fast
make check

# Optional: enable local pre-push fast quality hook
make install-hooks

# 1. Run Rust core unit & integration tests
ORBIT_CHECK_CBINDGEN=1 cargo test --manifest-path orbit-rs/Cargo.toml --lib
ORBIT_SKIP_CBINDGEN_WRITE=1 cargo test --manifest-path orbit-rs/Cargo.toml --tests

# 2. Run script unit tests
python3 -m unittest discover -s scripts/tests -v

# 3. Build macOS Rust static libraries & Release app
./scripts/build-rust.sh
make build-app

# 4. Regenerate Xcode project after adding/removing Swift files or editing project.yml
cd orbit-app && xcodegen generate && cd ..

# 5. Build and test Windows frontend (works on macOS/Linux/Windows)
cd orbit-windows && npm ci && npm run build && npm test
```

## Pull Request Guidelines

1. **Fork & branch from `develop`**:
   ```bash
   git checkout -b feat/your-feature origin/develop
   ```
2. **Keep `project.yml` as the source of truth**: Never hand-edit `orbit-app/Orbit.xcodeproj/project.pbxproj`. Run `cd orbit-app && xcodegen generate` when adding or removing source files.
3. **Never commit secrets or generated artifacts**: Do not commit `.a`, `.dylib`, `.dmg`, `.db`, `orbit.key`, or personal paths/hostnames/IPs. Use RFC 5737 documentation IPs (e.g. `192.0.2.10`) in tests and docs.
4. **Do not manually edit signed update feeds**: `docs/appcast.xml`, `docs/appcast-preview.xml`, and `docs/windows-update.json` are generated and signed by release CI.
5. **Cross-platform parity**: If you add a core capability in `orbit-rs`, note in your PR whether macOS (`orbit-app`) and Windows (`orbit-windows`) are both updated or tracked separately.
6. **Target `develop`**: Open your Pull Request against the `develop` branch (`main` tracks releases).

## Commit Style

We recommend concise [Conventional Commits](https://www.conventionalcommits.org/):

- `feat(plugins): add bulk container actions`
- `fix(sftp): handle symlinks during recursive download`
- `docs(readme): add Windows installation steps`
- `chore(ci): add pull request test workflow`

## Submitting Plugins

If you built a reusable plugin (Docker, Kubernetes, cloud providers, log highlight packs, etc.), please submit it to [ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins) instead of bundling it into the core binary. See [docs/plugin-guide.md](docs/plugin-guide.md) and [docs/plugin-protocol.md](docs/plugin-protocol.md).

## Code of Conduct

Participation in this project is governed by our [Code of Conduct](CODE_OF_CONDUCT.md).
