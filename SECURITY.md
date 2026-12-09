# Security Policy

## Supported Versions

Security fixes are released for the latest minor release line of Hostwren (Orbit):

| Version | Supported |
| --- | --- |
| Latest (`0.1.x`) | Yes |
| Older releases | Please upgrade to the latest release |

## Reporting a Vulnerability

Because Hostwren handles SSH connections, local credentials, AI agent approvals, and third-party plugins, we take security reports seriously.

**Please do not open a public GitHub Issue for security vulnerabilities.**

Instead, please report vulnerabilities privately through **GitHub Security Advisories**:

1. Navigate to the repository's **Security** tab → **Advisories** → **Report a vulnerability** (`https://github.com/ibreez3/orbit/security/advisories/new`).
2. Include as much detail as possible:
   - Affected platform (macOS / Windows / `orbit-rs` / `orbit-cli` / `orbit-mcp` / Plugin Runtime) and version
   - Clear reproduction steps or proof of concept
   - Impact assessment and any suggested mitigation

### What to Expect

- We aim to acknowledge receipt within **72 hours**.
- After validation, we will coordinate a fix, release timeline, and credit (if desired) before public disclosure.

## Security Architecture & Scope Notes

- **SSH Host Keys**: Direct connections, jump hosts, and tunneled targets verify SHA256 host keys before authentication. Changed keys are blocked until reviewed and double-confirmed.
- **Local Vault**: Passwords, SSH keys, and per-plugin Vault secrets are encrypted locally with AES-256-GCM using a user-restricted `orbit.key` file.
- **AI Agent Gateway**: Listens exclusively on a local Unix socket (`0600`), requires user approval per session and write grants per server, and writes an audit trail. However, commands executed by an approved agent run on the target host and may expose remote secrets visible to that account.
- **Plugin Runtime (OPP v1.0)**: Official registry installs verify SHA-256 digests and reject path traversal (Zip-Slip) and symlinks during extraction. L2 plugins run as local subprocesses with declared permissions—only install third-party plugins from sources you trust.
