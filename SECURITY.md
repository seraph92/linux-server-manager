# Security Policy

## Supported Versions

Security updates are provided for the latest release and the `main` branch of `lsm-rs`.

## Privilege & Credential Handling

- `lsm-rs` executes privileged system commands via `sudo` only when explicitly requested by the user.
- Passwords entered through the built-in TUI prompt are stored solely in memory for the active session and cleared on exit (never written to disk).
- Destructive operations (package removal, disk cleanup, duplicate file deletion, app uninstallation) require explicit confirmation and support dry-run / preview modes.

## Reporting a Vulnerability

If you discover a security vulnerability (such as command injection, unintended privilege escalation, or unsafe file deletion), please **do not** open a public issue.

Instead, report it privately via GitHub Security Advisories on this repository so it can be investigated and patched before public disclosure.
