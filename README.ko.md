# 🐧 LSM / 🍎 MSM (Linux & macOS Server Manager)

[English](README.md) | **한국어**

**Rust 단일 바이너리(`lsm-rs`)** 기반의 크로스 플랫폼 풀스크린 서버·시스템 관리 TUI 대시보드 및 CLI 툴킷입니다.

- **Linux 지원**: Ubuntu, Debian, RHEL/CentOS/Rocky, Arch 등 (`systemctl`, `journalctl`, `ss`, `ufw`, `apt`/`dnf`, `lsblk`, `lsusb`)
- **macOS 지원**: Apple Silicon (M1–M4) & Intel Mac 완벽 호환 (`sysctl`, `launchctl`, `log show/stream`, `lsof`, `pfctl`/`socketfilterfw`, `brew`, `csrutil`/`fdesetup`/`spctl`, `diskutil`, `tmutil`)
- **마우스 & 키보드 완벽 지원**: `ratatui` + `crossterm` 기반의 안전한 SGR 마우스 클릭/휠 스크롤 및 비동기 백그라운드 스캔 지원
- **한/영 다국어 지원 (EN / KO)**: 기본값은 영어이며, TUI 화면 내부(`O` 키 또는 상단 `⚙ Settings` 클릭)나 CLI(`--lang` / `lsm-rs config`)로 언제든 한국어·영어를 전환 및 저장할 수 있습니다.

---

## 📸 스크린샷

| 요약 대시보드 (`[1]`) | 보안 감사 (`[7]`) |
| :---: | :---: |
| ![요약 대시보드](assets/overview.png) | ![보안 감사](assets/security.png) |

| 용량 확보 마법사 (`[8]` → `[w]`) |
| :---: |
| ![용량 확보 마법사](assets/storage-cleanup.png) |

---

## 🚀 빠른 시작

### 원격 설치 (클론·Rust 불필요 — 권장)

저장소를 클론하거나 Rust를 설치할 필요 없이, 한 줄 명령어로 OS/아키텍처를 자동 감지해 최신 프리빌드 바이너리를 설치합니다(SHA-256 검증 및 `lsm`/`msm` 별칭 자동 등록):

```bash
# /usr/local/bin 전역 설치 (Linux/macOS 및 x86_64/arm64 자동 감지)
curl -fsSL https://raw.githubusercontent.com/seraph92/linux-server-manager/main/install.sh | bash

# sudo 없이 ~/.local/bin 에 설치하려면:
mkdir -p ~/.local/bin
curl -fsSL https://raw.githubusercontent.com/seraph92/linux-server-manager/main/install.sh | bash -s -- ~/.local/bin
```

<details>
<summary>수동 다운로드 또는 Cargo 원격 설치</summary>

```bash
# Linux (x86_64, 정적 musl 바이너리)
curl -fsSL https://github.com/seraph92/linux-server-manager/releases/latest/download/lsm-rs-linux-x86_64.tar.gz \
  | sudo tar -xz -C /usr/local/bin lsm-rs && sudo ln -sfn lsm-rs /usr/local/bin/lsm

# Linux (aarch64 / ARM64, 정적 musl 바이너리)
curl -fsSL https://github.com/seraph92/linux-server-manager/releases/latest/download/lsm-rs-linux-aarch64.tar.gz \
  | sudo tar -xz -C /usr/local/bin lsm-rs && sudo ln -sfn lsm-rs /usr/local/bin/lsm

# macOS (Apple Silicon / arm64)
curl -fsSL https://github.com/seraph92/linux-server-manager/releases/latest/download/lsm-rs-macos-arm64.tar.gz \
  | sudo tar -xz -C /usr/local/bin lsm-rs && sudo ln -sfn lsm-rs /usr/local/bin/lsm && sudo ln -sfn lsm-rs /usr/local/bin/msm

# macOS (Intel / x86_64)
curl -fsSL https://github.com/seraph92/linux-server-manager/releases/latest/download/lsm-rs-macos-x86_64.tar.gz \
  | sudo tar -xz -C /usr/local/bin lsm-rs && sudo ln -sfn lsm-rs /usr/local/bin/lsm && sudo ln -sfn lsm-rs /usr/local/bin/msm

# Cargo로 원격 설치 (Rust가 설치된 경우)
cargo install --git https://github.com/seraph92/linux-server-manager.git lsm-rs
```

</details>

### 소스에서 직접 빌드

```bash
# 1. 저장소 클론 및 릴리즈 빌드
git clone https://github.com/seraph92/linux-server-manager.git
cd linux-server-manager
cargo build --release

# 2. 풀스크린 TUI 대시보드 실행
./target/release/lsm-rs

# 3. (선택) 시스템 전역 명령어(lsm-rs, lsm, msm)로 설치
./install.sh
```

### CLI 옵션 및 서브커맨드

- `lsm-rs --tab <0-9>`: 특정 탭으로 바로 시작
- `lsm-rs --lang <en|ko>`: 현재 실행의 UI/CLI 언어를 지정 (`en` 기본값)
- `lsm-rs --snapshot --tab <0-9>`: 지정한 탭 화면을 표준 출력으로 1회 렌더링 후 종료
- `lsm-rs status`: 서버 리소스 및 GPU 즉시 요약 출력
- `lsm-rs ports`: 열린 포트 및 방화벽 상태 즉시 출력
- `lsm-rs pkg`: 업그레이드 가능 패키지(Homebrew Formula+Cask / APT / DNF) 현황 출력
- `lsm-rs audit`: 시스템 보안 감사 점수 및 점검 결과 출력
- `lsm-rs storage`: 디스크 파티션 및 스토리지 점유 현황 출력
- `lsm-rs cron`: Crontab 및 `systemd` 타이머 / `launchd` 스케줄 현황 출력
- `lsm-rs hw`: 물리 디스크(HDD/SSD/NVMe) 및 USB 외부 디바이스 현황 출력
- `lsm-rs cpu`: CPU 아키텍처, 가상화(`VT-x`/`KVM`/`Hypervisor`), 플래그 및 취약점 리포트
- `lsm-rs sysinfo`: 메인보드, BIOS/UEFI, RAM 및 PCIe 하드웨어 스펙
- `lsm-rs update [VERSION] [--list] [--check] [--force]`: 최신 버전 확인, 릴리즈 목록 조회, 또는 특정 버전으로 업데이트/롤백 (예: `lsm-rs update v0.2.1`)
- `lsm-rs clean --dry-run [-v]`: macOS/Linux 디스크 용량 확보 가능 항목 미리보기 (`--dry-run` 없이 실행 시 `[y/N]` 확인 후 `[안전]` 항목 정리)
- `lsm-rs apps`: macOS 설치된 앱(`.app`) 본체 및 연관 `~/Library` 파일 용량 조회
- `lsm-rs duplicates`: `~/Downloads`, `~/Documents`, `~/Desktop` 내 1MB+ 중복 파일(SHA-256) 탐지
- `lsm-rs config [--lang <en|ko>]`: 기본 언어 설정 조회 및 영구 변경 (`~/.config/lsm-rs/config` 저장)

---

## ✨ 주요 기능 (10개 탭 + 내장 `sudo` 인증)

- **🔑 내장 관리자(`sudo`) 비밀번호 인증**:
  - 일반 사용자로 실행하더라도 관리자 권한이 필요한 기능 실행 시 대시보드 내 마스킹(`*`)된 비밀번호 프롬프트가 자동으로 표시됩니다.
  - 언제든 **`[A]`** 키 또는 상단 `sudo` 배지 클릭으로 즉시 인증할 수 있으며, 비밀번호는 메모리 내에만 보관되고 종료 시 즉시 초기화됩니다.

1. **`[1]` 요약 (`Overview`)**: OS/커널/가동시간/Load Avg, 실시간 CPU·RAM·Swap·디스크 I/O·네트워크 게이지, GPU 모니터링(`system_profiler`/`nvidia-smi`/Linux DRM `amdgpu`·`lspci`), 파티션 사용량, 상위 CPU 프로세스, CPU 상세 리포트(`[c]`)
2. **`[2]` 서비스/프로세스 (`Services`)**: `launchctl`/`systemctl` 서비스 제어 및 프로세스 CPU/MEM 정렬·검색·시그널(`SIGTERM`/`SIGKILL`)
3. **`[3]` 로그 (`Logs`)**: macOS `log show/stream` 및 Linux `journalctl`/로그 파일 조회, 컬러 하이라이팅, 검색 필터(`/`), 실시간 Follow 모드(`[f]`)
4. **`[4]` 네트워크 (`Network`)**: TCP 연결 상태 집계, 열린 포트(`lsof`/`ss`), 방화벽(`socketfilterfw`/`pfctl`/`ufw`) 조회 및 제어
5. **`[5]` 도커 (`Docker`)**: 컨테이너/이미지 조회, 시작/중지/재시작, 실시간 로그, 셸 접속, 리소스 통계, `system prune`
6. **`[6]` 패키지 (`Packages`)**: Homebrew(Formula + Cask GUI 앱) / APT / DNF / YUM 자동 감지, 업그레이드·설치·삭제·정리
7. **`[7]` 보안 (`Security`)**: 종합 보안 점수(100점) 산출, macOS(`SIP`/`FileVault`/`Gatekeeper`/`AppFW`) 및 Linux(`UID 0`/`SSH`/파일 권한/방화벽/Brute-force) 점검, 리포트 내보내기(`[w]`)
8. **`[8]` 스토리지 (`Storage`)**:
   - 비동기 백그라운드 `du` 용량 순위 및 20MB+ 대용량 파일 탐색(`[v]`), 하위/상위 폴더 드릴다운
   - **`[w]` 용량 확보 마법사**: Homebrew·개발 캐시(`npm`/`uv`/`pip`/`gradle`/`cargo`)·오래된 로그·휴지통·Downloads 설치 파일·브라우저 캐시·삭제된 앱 잔여물·오래된 빌드 산출물(`target`/`node_modules`/`.venv`)·Xcode DerivedData·APFS 로컬 스냅샷 선택 정리 (`[d]` 대상 파일 미리보기)
   - **`[U]` 앱 완전 삭제기 (macOS)**: `.app` 본체 + 연관 `~/Library` 파일 일괄 미리보기 및 삭제
   - **`[D]` 중복 파일 탐지기**: 크기 + 4KB 프리픽스 + SHA-256 2단계 스캔 후 원본 보존 사본 삭제
9. **`[9]` 스케줄 (`Scheduler`)**: 사용자/시스템 `crontab` 및 `systemd` 타이머 / `launchd` plist 통합 관리
10. **`[0]` 하드웨어 (`HW/USB`)**: 물리 디스크(`diskutil`/`lsblk`/SMART 진단) 및 USB 외부 디바이스 조회

---

## ⌨️ 공통 단축키

| 단축키 | 동작 설명 |
| :--- | :--- |
| `1` – `9`, `0` / `Tab` / `Shift+Tab` | 상단 10개 기능 탭 간 즉시 전환 (마우스 클릭 지원) |
| `O` | 설정 모달 열기 — 화면 언어 전환 (`English` / `한국어`) |
| `A` | 관리자(`sudo`) 비밀번호 입력 및 권한 즉시 인증 |
| `↑` / `↓` (`k` / `j`) / 마우스 휠 | 목록 항목 위/아래 이동 및 모달 스크롤 |
| `PgUp` / `PgDn` | 목록 페이지 단위 빠른 이동 |
| `/` | 현재 탭 목록 또는 로그 실시간 키워드 필터링 |
| `Enter` / `i` | 선택한 항목의 상세 상태 조회 |
| `g` | 빠른 작업 메뉴(Quick Menu) 열기 |
| `q` | 메모리 내 인증 세션 초기화 및 터미널 화면 복원 후 종료 |

---

## 🗂 저장소 구조

```text
.
├── Cargo.toml                 # Cargo 워크스페이스 루트
├── install.sh                 # Rust 릴리즈 빌드 및 전역 설치 스크립트
├── lsm-rs/                    # 메인 Rust TUI & CLI 크레이트
├── legacy/                    # Zero-dependency 순수 Bash 레거시 에디션 (lsm.sh, lib/, modules/, bin/)
└── .github/workflows/         # GitHub Actions CI & 멀티 플랫폼 릴리즈 워크플로우
```

> **Legacy Bash 에디션 (동결)**: Rust 빌드 도구를 사용할 수 없는 최소 리눅스 서버 환경에서는 [`legacy/lsm.sh`](legacy/lsm.sh)를 별도 빌드 없이 바로 실행할 수 있습니다.
> 이 에디션은 **동결(frozen)** 상태로 신규 기능 및 수정이 더 이상 반영되지 않습니다. 모든 개발은 Rust 에디션(`lsm-rs`)에서 진행됩니다.

---

## 🧪 테스트 및 개발

```bash
cargo test --workspace
cargo build --release --workspace
```

## 📄 라이선스

[MIT License](LICENSE)
