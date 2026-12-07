# 🐧 LSM / 🍎 MSM (Linux & macOS Server Manager)

별도의 런타임(Python, Go, Node.js 등)이나 외부 빌드 과정 없이 **순수 Bash (macOS 기본 Bash 3.2 완벽 호환)와 OS 기본 내장 유틸리티**만으로 동작하는 풀스크린 대화형 서버 관리 TUI 대시보드 및 CLI 툴킷입니다.

- **Linux 지원**: Ubuntu, Debian, RHEL/CentOS/Rocky, Arch 등 (`systemctl`, `journalctl`, `ss`, `ufw`, `apt`/`dnf`, `lsblk`, `lsusb`)
- **macOS 지원**: Apple Silicon (M1~M4) & Intel Mac 완벽 호환 (`sysctl`, `vm_stat`, `system_profiler`, `launchctl`, `log show/stream`, `lsof`, `pfctl`/`socketfilterfw`, `brew`, `csrutil`/`fdesetup`/`spctl`, `diskutil`)

---

## ✨ 주요 기능 (10개 탭 구성 + 내장 sudo 비밀번호 인증)

- **🔑 내장 관리자(sudo) 비밀번호 인증**:
  - 일반 사용자로 실행하더라도 관리자 권한이 필요한 기능(서비스 제어, 방화벽 설정, 도커 제어, 패키지 업데이트/설치, 스토리지 정리 등)을 실행할 때 **대시보드 하단에 마스킹(`*`)된 비밀번호 입력 프롬프트**가 자동으로 나타납니다.
  - 언제든 **`[A]` 키**를 눌러 즉시 `sudo` 권한을 활성화할 수 있으며, 상단 상태바에 `🔓 sudo 인증됨` / `🔒 sudo 미인증` 상태가 실시간으로 표시됩니다.

1. **`[1]` 대시보드 (`Overview`)**
   - OS 배포판, 커널 버전, 가동시간(Uptime), Load Average 및 CPU 패키지 온도 요약
   - `/proc/stat`, `/proc/meminfo`, `/proc/diskstats`, `/proc/net/dev` 기반 실시간 CPU / RAM / Swap / 디스크 I/O (Read·Write) / 네트워크(RX·TX) 게이지 바
   - **그래픽 카드(GPU) 자동 감지 및 모니터링** (`NVIDIA nvidia-smi`, `AMD amdgpu`, `Intel i915/xe` DRM sysfs 지원): GPU 모델명, 실시간 GPU 사용률 바, GPU 메모리(전용 VRAM 사용량 바 또는 공유 Aperture 크기), GPU 온도(`°C`), 작동 클럭(`MHz`) 및 상세 하드웨어 센서 조회(`v` 키)
   - 마운트 파티션별 디스크 사용량 바 및 상위 CPU 점유 프로세스
2. **`[2]` 서비스 및 프로세스 제어 (`Svc/Proc`)**
   - **systemd 서비스 모드 (`v`)**: 서비스 목록 검색(`/`), 시작(`s`), 중지(`x`), 재시작(`r`), 부팅 시 자동 실행 활성/비활성(`e`), 상세 상태(`Enter`)
   - **프로세스 모드 (`p`)**: CPU(`c`) / 메모리(`m`) 정렬 전환, 키워드 검색(`/`), 정상 종료(`t` - SIGTERM), 강제 종료(`K` - SIGKILL), 프로세스 상세/열린 파일 조회(`Enter`)
3. **`[3]` 실시간 로그 뷰어 (`Logs`)**
   - `journalctl` (전체 시스템, 에러/치명적 등급 `-p err`, 커널 로그 `-k`, 특정 서비스 유닛 `-u`) 및 `/var/log/syslog`, `/var/log/auth.log` 전환(`s` 또는 `←/→`)
   - 에러/경고 자동 컬러 하이라이팅, 키워드 필터링(`/`), 실시간 스트리밍 Follow 모드(`f`)
4. **`[4]` 네트워크 및 방화벽 (`Net/FW`)**
   - TCP 연결 상태(`LISTEN`, `ESTABLISHED`, `TIME-WAIT`, `CLOSE-WAIT`) 실시간 집계
   - 열린 포트 및 리스닝 소켓(`ss -tulnp`) 검색(`/`) 및 프로세스 확인
   - UFW / iptables 방화벽 상태 조회(`w`), 포트 허용(`a`), 포트 차단(`d`), 방화벽 활성/비활성 토글(`t`)
5. **`[5]` 도커 컨테이너 관리 (`Docker`)**
   - 실행/중지된 컨테이너 및 이미지 현황 조회
   - 컨테이너 시작(`s`), 중지(`x`), 재시작(`r`), 실시간 로그(`l`), 컨테이너 내부 셸 접속(`e`), 실시간 리소스 통계(`i`), 미사용 리소스 정리(`P` - `system prune`)
6. **`[6]` 시스템 패키지 관리 (`Packages`)**
   - 패키지 매니저(`APT` / `DNF` / `YUM`) 자동 감지, 전체 설치 패키지 수, 재부팅 필요 여부(`/var/run/reboot-required`) 표시
   - 업그레이드 가능 패키지 및 보안(`security`) 업데이트 하이라이팅 조회 / 전체 설치 패키지 조회 모드 전환(`v`)
   - 패키지 저장소 인덱스 갱신(`u` - `apt update`), 전체 패키지 일괄 업그레이드(`U` - `apt upgrade -y`), 선택 패키지 단독 업데이트(`s`), 신규 패키지 설치(`i`), 패키지 삭제(`x`), 불필요 의존성 및 캐시 정리(`a` - `autoremove & autoclean`), 패키지 상세 정보(`Enter`)
7. **`[7]` 시스템 보안 점검 (`Security`)**
   - 종합 보안 점수(100점 만점) 자동 산출 및 `[양호]` / `[주의]` / `[취약]` 배지 표시
   - UID 0 계정 점검, `sudo` 그룹 계정 확인, SSH 보안 설정(`/etc/ssh/sshd_config`), 핵심 파일(`/etc/passwd`, `/etc/shadow`) 권한, 방화벽 활성 여부, 24시간 내 SSH 로그인 실패(Brute-force) 탐지
   - SUID 바이너리 및 위험 권한 파일 심층 감사(`f`), 접속/실패 이력 조회(`u`), 점검 리포트 텍스트 파일 내보내기(`w`)
8. **`[8]` 스토리지 심층 분석 & 디스크 용량 정리 (`Storage`)**
   - 실시간 디스크 Read/Write I/O 속도, 시스템 저널 로그 점유량, APT 캐시 크기 및 파티션별 Inode 사용률 표시
   - 지정 경로(기본 `/var`, `p` 키로 변경 가능)의 **하위 디렉터리별 용량 순위(`du -xh`)** 및 **20MB 이상 대용량 파일 탐색(`find`)** 모드 전환(`v` 키), 하위/상위 폴더 탐색(`Enter` / `u` 키)
   - 원클릭 용량 확보: 7일 이전 시스템 저널 로그 정리(`l`), APT 캐시 및 `/tmp` 오래된 임시 파일 정리(`c`), 선택 항목 삭제(`x`), 블록 디바이스 트리(`lsblk`) 조회(`b`)
9. **`[9]` 스케줄러 관리 (`Scheduler`)**
   - **Crontab 모드**: 현재 사용자(`crontab -l`) 및 시스템(`/etc/crontab`, `/etc/cron.d/*`) 크론 작업 통합 조회, 새 크론 작업 대화형 등록(`a`), 사용자 크론 삭제(`x`), 선택한 크론 명령어 즉시 테스트 실행(`t`), `crontab -e` 편집기 호출(`E`)
   - **systemd Timers 모드 (`v` 키 전환)**: 시스템 전체 `systemd` 타이머의 다음 실행 예정 시각(NEXT), 마지막 실행 경과 시간(LAST), 연결된 서비스 유닛 표시 및 서비스 즉시 수동 트리거(`t`), 타이머 시작/중지(`s`/`x`), 활성/비활성(`e`), 상세 로그 조회(`Enter`)
10. **`[0]` 물리 디스크(HDD/SSD/NVMe) & USB 외부 디바이스 (`HDD/USB`)**
   - **물리 디스크 상세 정보 (`lsblk`, `udevadm`, `/sys/block`, `hdparm`, `smartctl`)**:
     - 디바이스명(`/dev/sda`, `/dev/sdb`, `/dev/sr0`), 미디어 종류(`SATA-HDD`, `SATA-SSD`, `NVMe-SSD`, `USB-DISK`, `ODD/ROM`), 용량, 모델명(`ST3500630AS`, `SHGS31-500GS-2` 등), 시리얼 번호, 펌웨어 버전, 버스/스케줄러, 마운트/LVM 구조 표시
     - **`[Enter]`**: 파티션/UUID 구조, `udevadm` 하드웨어 속성, `hdparm -I` ATA/SATA 컨트롤러 상세 스펙 조회
     - **`[s]`**: `smartctl -H -i -A` 기반 SMART 디스크 건강 상태/온도/수명 진단 (`smartmontools` 미설치 시 자동 설치 프롬프트 지원)
     - **`[m]`**: 외장 USB 스토리지 및 파티션 대화형 마운트(`mount`) / 안전 제거(`umount`)
   - **USB 버스 및 외부 연결 디바이스 (`lsusb`, `/sys/bus/usb/devices`)**:
     - Bus/Device 주소, USB 규격(`USB 2.0` / `USB 3.x`) 및 구분(루트허브/내장허브/외부장치), 링크 속도(`480Mbps`, `5000Mbps`), 디바이스명/제조사, `Vendor:Product ID`, 최대 소비 전력(`bMaxPower`) 표시
     - **`[Enter]`**: `lsusb -v` 상세 디스크립터 및 `lsusb -t` 드라이버 트리 조회
     - **`[l]`**: 실시간 USB 및 외장 디스크 연결/해제(Hotplug) 커널 이벤트 로그 조회
     - **`[p]`**: `lshw -short` / `lspci` 기반 시스템 전체 하드웨어 트리 조회

---

## 🚀 실행 방법

```bash
# 실행 권한 부여
chmod +x ~/work/linux-server-manager/lsm.sh

# 1. 대시보드 실행 (관리자 작업 실행 시 또는 [A] 키 입력 시 대시보드 내에서 sudo 비밀번호 입력)
~/work/linux-server-manager/lsm.sh

# 2. 어디서나 'lsm', 'lsm-status', 'lsm-ports', 'lsm-pkg', 'lsm-audit' 명령어로 실행하도록 등록 (선택)
~/work/linux-server-manager/install.sh
```

### CLI 옵션 및 서브 명령어
- `./lsm.sh --tab <0-9>`: 특정 탭으로 바로 시작
- `./lsm.sh --snapshot --tab <0-9>`: 대화형 모드 대신 현재 탭 화면을 표준 출력으로 한 번 렌더링 후 종료
- `./bin/lsm-status`: 서버 리소스 및 GPU 즉시 요약 출력
- `./bin/lsm-ports`: 열린 포트 및 방화벽 상태 즉시 출력
- `./bin/lsm-pkg`: 업그레이드 가능 패키지 현황 즉시 출력
- `./bin/lsm-audit`: 시스템 보안 감사 결과 즉시 출력
- `./bin/lsm-storage`: 디스크 I/O, 파티션/Inode 및 스토리지 점유 현황 즉시 출력
- `./bin/lsm-cron`: Crontab 및 systemd 타이머 스케줄 현황 즉시 출력
- `./bin/lsm-hw`: 물리 디스크(HDD/SSD/ODD) 및 USB 외부 연결 디바이스 상세 현황 즉시 출력

---

## ⌨️ 공통 단축키

| 단축키 | 동작 설명 |
| :--- | :--- |
| `1` ~ `9`, `0` / `Tab` / `Shift+Tab` | 상단 10개 기능 탭 간 즉시 전환 |
| `A` | 관리자(`sudo`) 비밀번호 입력 및 권한 즉시 인증 |
| `↑` / `↓` (또는 `k` / `j`) | 목록 항목 위/아래 이동 및 로그 스크롤 |
| `PgUp` / `PgDn` | 목록 페이지 단위 빠른 이동 |
| `/` | 현재 탭 목록 또는 로그 실시간 키워드 필터링 |
| `Enter` / `i` | 선택한 항목의 상세 상태 조회 |
| `g` | `whiptail` 기반 팝업 빠른 작업 메뉴 열기 |
| `q` | 메모리 내 인증 세션 초기화 및 터미널 화면 복원 후 종료 |

---

## 🦀 Rust 버전 (`lsm-rs`) — macOS 마우스 완벽 지원 & 단일 바이너리

macOS 기본 Bash(3.2) 환경에서 마우스 SGR 이스케이프 시퀀스 처리 시 메뉴/단축키가 꼬이는 문제를 근본적으로 해결하기 위해, `ratatui` + `crossterm` 기반의 동일 기능 **Rust 단일 바이너리(`lsm-rs`)**를 제공합니다.

### 빌드 및 실행
```bash
cd ~/work/linux-server-manager/lsm-rs

# 릴리즈 빌드
cargo build --release

# 풀스크린 TUI 대시보드 실행
./target/release/lsm-rs

# 특정 탭으로 시작 / 스냅샷 출력
./target/release/lsm-rs --tab 4
./target/release/lsm-rs --snapshot --tab 2
```

### 단일 바이너리 서브커맨드
기존 `bin/lsm-*` 스크립트와 동일한 요약을 서브커맨드로 즉시 실행할 수 있습니다.
- `./target/release/lsm-rs status`: 서버 리소스 및 GPU 즉시 요약 (Tab 1)
- `./target/release/lsm-rs ports`: 열린 포트 및 방화벽 상태 (Tab 4)
- `./target/release/lsm-rs pkg`: 업그레이드 가능 패키지 현황 (Tab 6)
- `./target/release/lsm-rs audit`: 시스템 보안 감사 결과 (Tab 7)
- `./target/release/lsm-rs storage`: 스토리지 점유 현황 (Tab 8)
- `./target/release/lsm-rs cron`: Crontab 및 타이머/launchd 현황 (Tab 9)
- `./target/release/lsm-rs hw`: 물리 디스크(HDD/SSD/NVMe) 및 USB 디바이스 (Tab 0)
- `./target/release/lsm-rs cpu`: CPU 아키텍처, 가상화(Hypervisor/KVM) 및 취약점 리포트
- `./target/release/lsm-rs sysinfo`: 메인보드, BIOS, 메모리 및 PCIe 하드웨어 스펙
- `./target/release/lsm-rs clean --dry-run`: macOS/Linux 디스크 용량 확보 가능 항목 미리보기 (`-v` 추가 시 대상 파일/폴더 목록 출력, `--dry-run` 없이 실행 시 안전 항목 정리)
- `./target/release/lsm-rs apps`: macOS 설치된 앱(`.app`) 본체 및 연관 `~/Library` 파일 용량 조회
- `./target/release/lsm-rs duplicates`: `~/Downloads`, `~/Documents`, `~/Desktop` 내 1MB+ 중복 파일(SHA-256) 탐지

> 💡 **macOS 용량 확보 & 앱 관리**: TUI `[8]` 스토리지 탭에서 **`[w]`** 용량 확보 마법사(`[d]` 대상 미리보기), **`[U]`** 앱 완전 삭제기(`.app` + 연관 `Library` 일괄 삭제), **`[D]`** 중복 파일 탐지기(각 그룹 원본 1개 보존)를 사용할 수 있으며, `[6]` 패키지 탭은 Homebrew Formula와 Cask(GUI 앱)를 함께 관리합니다.

### 테스트
```bash
cd ~/work/linux-server-manager/lsm-rs && cargo test
```
