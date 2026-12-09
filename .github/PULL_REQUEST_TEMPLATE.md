## Summary

<!-- Briefly explain what this PR changes and why. Link related issues: Closes #123 -->

## Scope

- [ ] Rust Core (`orbit-rs`)
- [ ] macOS App (`orbit-app`)
- [ ] Windows App (`orbit-windows`)
- [ ] Plugin System / Protocol (`OPP`)
- [ ] Scripts / CI / Documentation

## Verification

<!-- Check all commands you ran locally -->

- [ ] `cargo test --manifest-path orbit-rs/Cargo.toml --lib`
- [ ] `python3 -m unittest discover -s scripts/tests -v`
- [ ] `cd orbit-windows && npm run build && npm test`
- [ ] `make build-app` (macOS changes)
- [ ] `cd orbit-app && xcodegen generate` (if Swift files or `project.yml` changed)

## Checklist

- [ ] PR targets the `develop` branch
- [ ] No secrets, personal paths, or internal hostnames/IPs included
- [ ] No manually edited `docs/appcast*.xml`, `docs/windows-update.json`, or `project.pbxproj`
- [ ] Relevant docs (`README.md` / `README_cn.md` / `docs/`) updated if behavior changed

## Screenshots / Demo (optional)

<!-- Attach before/after screenshots for UI changes -->
