# Contributing to LSM / MSM (`lsm-rs`)

Thank you for considering contributing to **Linux & macOS Server Manager (`lsm-rs`)**!

## Development Setup

1. Install the Rust toolchain via [rustup](https://rustup.rs/).
2. Clone the repository and run tests:

```bash
git clone https://github.com/seraph92/linux-server-manager.git
cd linux-server-manager
cargo test --workspace
```

## Before Submitting a Pull Request

Please make sure all checks pass cleanly:

```bash
cargo clippy --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
```

## Guidelines

- Keep Linux (`systemctl`, `journalctl`, `ss`, `ufw`/`firewalld`, `/sys/class/drm`, etc.) and macOS (`launchctl`, `log`, `lsof`, `pfctl`, `system_profiler`, etc.) support balanced via `is_macos()` in `lsm-rs/src/sys.rs`.
- Always quote shell arguments using `shell_quote()` when constructing shell commands.
- Keep UI strings localized in both English and Korean using `tr(en, ko)` in `lsm-rs/src/i18n.rs`.
- Add unit tests for new parsers, filters, or platform-independent logic.
