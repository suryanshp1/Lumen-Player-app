# Security Policy

## Supported Versions

Only the latest release receives security fixes.

| Version | Supported |
| --- | --- |
| `1.0.x` | Yes |
| `< 1.0.0` | No |

## Reporting a Vulnerability

**Do not open a public GitHub issue for security vulnerabilities.**

Please report vulnerabilities privately using **GitHub Security Advisories** (*Security* tab -> *Report a vulnerability*). Do not disclose details publicly until a fix or mitigation is released.

Include:

- Affected Lumen Player version, macOS version, and CPU architecture
- Component involved (e.g., IPC command, `lumen-core` casting server, path validation, `libmpv` integration, Keychain handling)
- Minimal reproduction steps or proof-of-concept
- Potential impact (local file disclosure, LAN exposure, command execution, crash/DoS, secret leak)

### Response Targets

- Initial acknowledgment: within **72 hours**
- Triage and severity assessment: within **7 days**
- Fix or mitigation plan for confirmed vulnerabilities: prioritized by severity (coordinated disclosure)

## Security Architecture & Scope

Key security boundaries in Lumen Player:

- **Tauri v2 Capabilities**: Least-privilege permissions scoped to the `main` window in `src-tauri/capabilities/default.json` (no wildcard `fs:allow-all` or unrestricted `shell:allow-execute`).
- **Local Path & URL Validation**: `lumen-core::security` rejects `..` parent traversal, canonicalizes local paths, and enforces an explicit URL scheme allowlist.
- **LAN Casting & QR Remote Server**: Built-in `axum` server enforces RFC1918, loopback, and link-local client restrictions (`is_lan_ip`).
- **Credentials & Logging**: Server credentials are stored via macOS Keychain (`org.lumenplayer.desktop`). Logs and diagnostics redact URL userinfo, query parameters, and tokens (`redact_url_secrets`).
- **Native Media Dependencies**: Parsing and decoding rely on `libmpv`, `FFmpeg`, `libplacebo`, `libass`, and `libdovi`. Vulnerabilities originating inside those upstream libraries should also be coordinated with their respective projects.

### Known Design Trade-off

Lumen Player uses `macOSPrivateApi: true` (and `drawsBackground = NO` on `WKWebView`) solely to composite a transparent web UI overlay above a native `CAMetalLayer` video view. This does not weaken sandboxed IPC capability checks, though direct-distributed builds are signed/notarized via Developer ID rather than the Mac App Store sandbox.

## Out of Scope

- Denial of service requiring physical access to the unlocked macOS session
- Issues in outdated, unsupported macOS or Homebrew `mpv`/`FFmpeg` builds when fixed upstream
- Vulnerability reports without a reproducible impact or theoretical claims based solely on automated scanner output
