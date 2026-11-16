# 🐧 LSM (Linux Server Manager)

별도의 런타임(Python, Go, Node.js 등)이나 외부 빌드 과정 없이 **순수 Bash와 리눅스 기본 내장 유틸리티(`tput`, `awk`, `ss`, `systemctl`, `journalctl`, `whiptail` 등)**만으로 동작하는 풀스크린 대화형 리눅스 서버 관리 TUI 대시보드입니다.

---

## ✨ 주요 기능 (6개 탭 구성)

1. **`[1]` 대시보드 (`Overview`)**
   - OS 배포판, 커널 버전, 가동시간(Uptime), Load Average 요약
   - `/proc/stat`, `/proc/meminfo`, `/proc/net/dev` 기반 실시간 CPU / RAM / Swap / 네트워크 RX·TX 트래픽 게이지 바
   - 마운트 파티션별 디스크 사용량 바 및 상위 CPU 점유 프로세스 Top 5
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
   - 컨테이너 시작(`s`), 중지(`x`), 재시작(`r`), 실시간 로그(`l`), 컨테이너 내부 셸 접속(`e` - `docker exec -it`), 실시간 리소스 통계(`i`), 미사용 리소스 정리(`P` - `system prune`)
6. **`[6]` 시스템 보안 점검 (`Security`)**
   - 종합 보안 점수(100점 만점) 자동 산출 및 `[양호]` / `[주의]` / `[취약]` 배지 표시
   - UID 0 계정 점검, `sudo` 그룹 계정 확인, SSH 보안 설정(`/etc/ssh/sshd_config`), 핵심 파일(`/etc/passwd`, `/etc/shadow`) 권한, 방화벽 활성 여부, 24시간 내 SSH 로그인 실패(Brute-force) 탐지
   - SUID 바이너리 및 위험 권한 파일 심층 감사(`f`), 접속/실패 이력 조회(`u`), 점검 리포트 텍스트 파일 내보내기(`w`)

---

## 🚀 실행 방법

```bash
# 실행 권한 부여
chmod +x /home/seraph/.gemini/antigravity/scratch/linux-server-manager/lsm.sh

# 1. 일반 실행 (필요한 제어 작업 시 자동으로 sudo 프롬프트 호출)
/home/seraph/.gemini/antigravity/scratch/linux-server-manager/lsm.sh

# 2. 모든 포트 프로세스명/도커/방화벽을 즉시 조회하려면 sudo로 실행 권장
sudo /home/seraph/.gemini/antigravity/scratch/linux-server-manager/lsm.sh

# 3. 어디서나 'lsm' 명령어로 실행하도록 심볼릭 링크 등록 (선택)
sudo ln -sf /home/seraph/.gemini/antigravity/scratch/linux-server-manager/lsm.sh /usr/local/bin/lsm
```

### CLI 옵션
- `./lsm.sh --tab <1-6>`: 특정 탭으로 바로 시작
- `./lsm.sh --snapshot --tab <1-6>`: 대화형 모드 대신 현재 탭 화면을 표준 출력으로 한 번 렌더링 후 종료
- `./lsm.sh --help`: 도움말 출력

---

## ⌨️ 공통 단축키

| 단축키 | 동작 설명 |
| :--- | :--- |
| `1` ~ `6` / `Tab` / `Shift+Tab` | 상단 6개 기능 탭 간 즉시 전환 |
| `↑` / `↓` (또는 `k` / `j`) | 목록 항목 위/아래 이동 및 로그 스크롤 |
| `PgUp` / `PgDn` | 목록 페이지 단위 빠른 이동 |
| `/` | 현재 탭 목록 또는 로그 실시간 키워드 필터링 |
| `Enter` / `i` | 선택한 항목의 상세 상태 조회 |
| `g` | `whiptail` 기반 팝업 빠른 작업 메뉴 열기 |
| `q` | 터미널 화면 복원 후 프로그램 종료 |
