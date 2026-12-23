## Summary

<!-- Describe what this PR changes and why. Link related issues (e.g., Fixes #123). -->

## Type of Change

- [ ] Bug fix
- [ ] New feature
- [ ] Performance / power efficiency improvement
- [ ] Refactor / cleanup
- [ ] Documentation / tooling / CI

## Verification

- [ ] `pnpm check`
- [ ] `pnpm build`
- [ ] `cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check`
- [ ] `cargo clippy --manifest-path src-tauri/Cargo.toml --workspace --all-targets`
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml --workspace`
- [ ] Verified on macOS (note hardware/OS version below if relevant)

## Screenshots / Screen Recordings

<!-- Attach before/after visuals for UI, HUD, or rendering changes. -->

## Checklist

- [ ] Contribution is compatible with **GPL-3.0-or-later**
- [ ] No secrets, personal paths, copyrighted media, or third-party trademarks (e.g., Dolby/DTS logos) added
- [ ] `THIRD_PARTY_NOTICES.md` updated if a new dependency or asset was added
- [ ] IPC capability scope (`src-tauri/capabilities/default.json`) remains least-privilege
