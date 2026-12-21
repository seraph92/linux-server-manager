# 🐧 LSM / 🍎 MSM (Linux & macOS Server Manager)

**English** | [한국어](README.ko.md)

A cross-platform, full-screen terminal UI (TUI) dashboard and CLI toolkit for Linux and macOS server/system administration, built as a **single Rust binary (`lsm-rs`)**.

- **Linux Support**: Ubuntu, Debian, RHEL/CentOS/Rocky, Arch, etc. (`systemctl`, `journalctl`, `ss`, `ufw`, `apt`/`dnf`, `lsblk`, `lsusb`)
- **macOS Support**: Full Apple Silicon (M1–M4) & Intel compatibility (`sysctl`, `launchctl`, `log show/stream`, `lsof`, `pfctl`/`socketfilterfw`, `brew`, `csrutil`/`fdesetup`/`spctl`, `diskutil`, `tmutil`)
- **Mouse & Keyboard First**: Powered by `ratatui` + `crossterm` with SGR mouse clicks, scroll-wheel navigation, and non-blocking asynchronous background scans
- **Bilingual UI (EN / KO)**: Defaults to English; switch between English and Korean anytime inside the TUI (`[O]` or `⚙ Settings`) or via CLI (`--lang` / `lsm-rs config`)

---

## 📸 Screenshots

| Overview Dashboard (`[1]`) | Security Audit (`[7]`) |
| :---: | :---: |
| ![Overview](assets/overview.png) | ![Security](assets/security.png) |

| Disk Cleanup Wizard (`[8]` → `[w]`) |
| :---: |
| ![Disk Cleanup Wizard](assets/storage-cleanup.png) |

---

## 🚀 Quick Start

### Remote Install (No Clone / No Rust Required — Recommended)

Install the latest prebuilt binary (with SHA-256 verification and `lsm` / `msm` aliases) in a single command:

```bash
# Install globally to /usr/local/bin (auto-detects Linux/macOS & x86_64/arm64)
curl -fsSL https://raw.githubusercontent.com/seraph92/linux-server-manager/main/install.sh | bash

# Or install to ~/.local/bin without sudo
mkdir -p ~/.local/bin
curl -fsSL https://raw.githubusercontent.com/seraph92/linux-server-manager/main/install.sh | bash -s -- ~/.local/bin
```

<details>
<summary>Manual tarball download or Cargo remote install</summary>

```bash
# Linux (x86_64, static musl binary)
curl -fsSL https://github.com/seraph92/linux-server-manager/releases/latest/download/lsm-rs-linux-x86_64.tar.gz \
  | sudo tar -xz -C /usr/local/bin lsm-rs && sudo ln -sfn lsm-rs /usr/local/bin/lsm

# Linux (aarch64 / ARM64, static musl binary)
curl -fsSL https://github.com/seraph92/linux-server-manager/releases/latest/download/lsm-rs-linux-aarch64.tar.gz \
  | sudo tar -xz -C /usr/local/bin lsm-rs && sudo ln -sfn lsm-rs /usr/local/bin/lsm

# macOS (Apple Silicon / arm64)
curl -fsSL https://github.com/seraph92/linux-server-manager/releases/latest/download/lsm-rs-macos-arm64.tar.gz \
  | sudo tar -xz -C /usr/local/bin lsm-rs && sudo ln -sfn lsm-rs /usr/local/bin/lsm && sudo ln -sfn lsm-rs /usr/local/bin/msm

# macOS (Intel / x86_64)
curl -fsSL https://github.com/seraph92/linux-server-manager/releases/latest/download/lsm-rs-macos-x86_64.tar.gz \
  | sudo tar -xz -C /usr/local/bin lsm-rs && sudo ln -sfn lsm-rs /usr/local/bin/lsm && sudo ln -sfn lsm-rs /usr/local/bin/msm

# Via Cargo (if Rust is installed)
cargo install --git https://github.com/seraph92/linux-server-manager.git lsm-rs
```

</details>

### Build from Source

```bash
# 1. Clone the repository and build the release binary
git clone https://github.com/seraph92/linux-server-manager.git
cd linux-server-manager
cargo build --release

# 2. Launch the full-screen TUI dashboard
./target/release/lsm-rs

# 3. (Optional) Install globally as lsm-rs, lsm, and msm
./install.sh
```

### CLI Options & Subcommands

- `lsm-rs --tab <0-9>`: Start directly on a specific tab
- `lsm-rs --lang <en|ko>`: Override UI/CLI language for the current run (default: `en`)
- `lsm-rs --snapshot --tab <0-9>`: Render a single tab snapshot to stdout and exit
- `lsm-rs status`: Print system resource and GPU summary
- `lsm-rs ports`: Print listening ports and firewall status
- `lsm-rs pkg`: Print upgradable packages summary (Homebrew Formula+Cask / APT / DNF)
- `lsm-rs audit`: Print system security audit score and findings
- `lsm-rs storage`: Print disk partitions and storage usage
- `lsm-rs cron`: Print crontab and `systemd` timer / `launchd` schedules
- `lsm-rs hw`: Print physical disks (HDD/SSD/NVMe) and USB devices
- `lsm-rs cpu`: Print CPU architecture, virtualization (`VT-x`/`KVM`/`Hypervisor`), flags, and mitigations
- `lsm-rs sysinfo`: Print motherboard, BIOS/UEFI, memory, and PCIe hardware specs
- `lsm-rs update [VERSION] [--list] [--check] [--force]`: Check for updates, list releases, or switch to the latest or a specific version (e.g. `lsm-rs update v0.2.1`)
- `lsm-rs clean --dry-run [-v]`: Preview reclaimable disk space on macOS/Linux (omit `--dry-run` to clean default `[Safe]` items after a `[y/N]` confirmation)
- `lsm-rs apps`: List installed macOS `.app` bundles and related `~/Library` sizes
- `lsm-rs duplicates`: Scan `~/Downloads`, `~/Documents`, and `~/Desktop` for duplicate files (`>= 1 MB`, SHA-256)
- `lsm-rs config [--lang <en|ko>]`: View or persist the default language (`en` by default, stored in `~/.config/lsm-rs/config`)

---

## ✨ Features (10 Tabs + Built-in `sudo` Auth)

- **🔑 Built-in `sudo` Password Prompt**:
  - Even when launched as a standard user, privileged actions automatically trigger a masked (`*`) password prompt inside the dashboard.
  - Press **`[A]`** or click the top `sudo` badge anytime to authenticate; credentials live only in memory and are wiped on exit.

1. **`[1]` Overview**: OS/Kernel/Uptime/Load Avg, real-time CPU, RAM, Swap, Disk I/O, Network gauges, GPU monitoring (`system_profiler` / `nvidia-smi` / Linux DRM `amdgpu` & `lspci`), partitions, top CPU processes, and CPU architecture report (`[c]`)
2. **`[2]` Services**: Manage `launchctl` / `systemctl` services and inspect/sort/filter/signal (`SIGTERM`/`SIGKILL`) running processes
3. **`[3]` Logs**: Browse macOS `log show/stream` and Linux `journalctl` / log files with syntax highlighting, keyword filter (`/`), and live follow (`[f]`)
4. **`[4]` Network**: TCP socket state summary, listening ports (`lsof`/`ss`), and firewall (`socketfilterfw`/`pfctl`/`ufw`) inspection & control
5. **`[5]` Docker**: List containers/images, start/stop/restart, stream logs, open shell, view resource stats, and `system prune`
6. **`[6]` Packages**: Auto-detect Homebrew (Formula + Cask GUI apps) / APT / DNF / YUM; update, upgrade, install, remove, and clean
7. **`[7]` Security**: 100-point security audit score for macOS (`SIP`/`FileVault`/`Gatekeeper`/`AppFW`) and Linux (`UID 0`/`SSH`/permissions/firewall/brute-force), with report export (`[w]`)
8. **`[8]` Storage**:
   - Asynchronous background `du` ranking & large-file (`>20 MB`) explorer (`[v]`) with directory drill-down
   - **`[w]` Disk Cleanup Wizard**: Selectively clean Homebrew, developer caches (`npm`/`uv`/`pip`/`gradle`/`cargo`), old logs, Trash, old Downloads installers, browser caches, uninstalled app leftovers, old build artifacts (`target`/`node_modules`/`.venv`), Xcode DerivedData, and APFS local snapshots (`[d]` to preview targets)
   - **`[U]` Smart App Uninstaller (macOS)**: Preview and remove `.app` bundles together with related `~/Library` residual files
   - **`[D]` Duplicate Finder**: Two-stage size + 4 KB prefix + SHA-256 scan; removes copies while keeping one original per group
9. **`[9]` Scheduler**: Unified management of user/system `crontab` and `systemd` timers / `launchd` plists
10. **`[0]` HW/USB**: Physical disks (`diskutil`/`lsblk`/SMART diagnostics) and USB peripheral inspection

---

## ⌨️ Global Shortcuts

| Key | Action |
| :--- | :--- |
| `1` – `9`, `0` / `Tab` / `Shift+Tab` | Switch between the 10 tabs (mouse click supported) |
| `O` | Open Settings modal to switch UI language (`English` / `한국어`) |
| `A` | Authenticate administrator (`sudo`) privileges |
| `↑` / `↓` (`k` / `j`) / Mouse Wheel | Move selection up/down or scroll modals |
| `PgUp` / `PgDn` | Page-level scrolling |
| `/` | Filter items or logs in the active tab |
| `Enter` / `i` | Inspect detailed information for the selected item |
| `g` | Open Quick Action Menu |
| `q` | Clear in-memory auth session, restore terminal, and quit |

---

## 🗂 Repository Structure

```text
.
├── Cargo.toml                 # Cargo workspace root
├── install.sh                 # Release build & global install script
├── lsm-rs/                    # Main Rust TUI & CLI crate
├── legacy/                    # Zero-dependency pure Bash legacy edition (lsm.sh, lib/, modules/, bin/)
└── .github/workflows/         # GitHub Actions CI & multi-platform release workflows
```

> **Legacy Bash Edition (frozen)**: On minimal Linux servers without a Rust toolchain, [`legacy/lsm.sh`](legacy/lsm.sh) can be run directly with zero build dependencies.
> This edition is **frozen**: it receives no new features or fixes. All development happens in the Rust edition (`lsm-rs`).

---

## 🧪 Testing & Development

```bash
cargo test --workspace
cargo build --release --workspace
```

## 📄 License

[MIT License](LICENSE)
