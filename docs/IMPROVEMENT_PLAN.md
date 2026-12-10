# lsm-rs 개선 계획

작성일: 2026-12-10 · 기준 커밋: `19b8be7`

진행 상태 표기: `[ ]` 대기 · `[x]` 완료 · `[~]` 부분 완료 · `[-]` 보류/불필요

---

## P0 — 데이터 손실 방지 (최우선)

- [-] **P0-1. `lsm-rs clean` 기본 동작을 미리보기로 전환** — 변경 불필요
  - 재확인 결과 `run_clean_cli`는 삭제 전 이미 `[y/N]` 확인을 받으며, 비대화형(EOF) 입력 시 취소됨. 초기 검토의 오판.
- [x] **P0-2. 크론 삭제 로직 안전화**
  - 현재: `crontab -l | grep -vF -- <line> | crontab -` → 부분 문자열 매칭으로 다른 항목까지 삭제, `crontab -l` 실패 시 크론탭 전체 소실.
  - 변경: Rust에서 `crontab -l` 결과를 읽고(실패 시 중단), **정확히 일치하는 첫 줄만** 제거 후 `crontab -`에 stdin으로 기록. 결과 상태 확인.
  - 크론 추가도 동일 방식(셸 파이프 제거)으로 변경.
- [x] **P0-3. "오래된 빌드 산출물" 판정 개선**
  - 현재: `target/`·`node_modules/`·`.venv/` 디렉터리 자체 mtime만 확인 → 활성 프로젝트도 대상이 될 수 있음.
  - 변경: 산출물 디렉터리 + 프로젝트 매니페스트(`Cargo.toml`, `Cargo.lock`, `package.json`, lock 파일, `pyvenv.cfg` 등) + 산출물 내부 1단계 항목들의 **가장 최근 mtime**이 30일 이상일 때만 대상에 포함.

## P1 — 버그 / 보안

- [x] **P1-1. macOS 로그 프로세스 필터 셸 인젝션 제거** (`tabs/logs.rs`)
  - `log show --predicate`를 `Command` 인자 배열로 직접 호출, tail은 Rust에서 처리.
- [x] **P1-2. 디스크 마운트 매칭 오류 수정** (`tabs/hardware.rs`)
  - `disk1`이 `disk10s1`과 매칭되는 문제 → `df` 결과를 Rust에서 파싱해 `/dev/diskN` 또는 `/dev/diskNsM`만 정확히 매칭.
- [x] **P1-3. sudo 비밀번호 메모리 잔존 최소화**
  - `zeroize` 도입, `SudoManager.password`를 `Zeroizing<String>`으로, 비밀번호 모달 입력 버퍼도 사용 후 zeroize. 직접 작성한 `unsafe` 블록 제거.
- [x] **P1-4. 앱 제거 시 sudo 자동 재시도 범위 제한** (`uninstaller.rs`)
  - sudo 재시도는 `.app` 본체(`/Applications` 등 사용자 홈 밖 경로)로 제한. 홈 디렉터리 내부 잔여 파일은 일반 권한으로만 삭제.
  - `rm -rf` 셸 문자열 대신 `rm -rf -- <path>` 인자 배열로 실행.

## P2 — 신뢰성 / 성능

- [x] **P2-1. 결과 무시(`let _ = run_shell(...)`) 제거**
  - kill(SIGTERM/SIGKILL), 크론 등록/삭제 등에서 실패 시 사용자에게 오류 표시.
- [x] **P2-2. 불필요한 `bash -c` 호출 제거**
  - `kill`, `du -sk` 등 단순 명령은 `Command` 직접 호출로 변경.

## P3 — 품질 / CI

- [x] **P3-1. clippy 경고 6건 정리**
- [~] **P3-2. CI에 `cargo fmt --check`, `cargo clippy -- -D warnings` 추가**
  - clippy `-D warnings` 단계는 추가 완료.
  - `cargo fmt` 미적용 상태(274곳 차이)라 fmt 일괄 적용은 로직 변경과 **별도 커밋**으로 진행 후 `cargo fmt --check` 단계 추가 예정.
- [x] **P3-3. 위험 로직 단위 테스트 추가** (크론 줄 제거, 빌드 산출물 판정, 마운트 매칭, CLI 플래그)

## P4 — 정리 (사소한 것)

- [x] **P4-1. `install.sh` 메시지 영어화**
- [x] **P4-2. README 정리**
  - `clean` 실행 시 `[y/N]` 확인 절차 문서화 완료.
  - legacy Bash 판을 동결(frozen) 상태로 명시.
- [x] **P4-3. 추적되지 않는 `lsm-rs.sh` 처리** — 로컬 실행 스크립트로 `.gitignore`에 추가

## 후속 작업 (2차)

- [x] `app.rs` 분리 리팩터링 — `app/` 모듈로 분할 (동작 변경 없이 코드 이동만)
  - `mod.rs`(상태/이벤트 루프/마우스), `modal_keys.rs`(공통 모달 키), `storage_tools.rs`(정리 마법사/앱 삭제/중복 파일),
    `input_dialogs.rs`(입력 다이얼로그), `confirm_dialogs.rs`(확인 다이얼로그 — 서비스/네트워크/Docker/패키지/스토리지/스케줄러/하드웨어별 함수로 분리)
- [x] 릴리스 바이너리 검증 — release 워크플로에 아키텍처 확인(`lipo`/`file`) + 실행 스모크 테스트(`--version`, `--snapshot`) 추가
  - x86_64 macOS는 Apple Silicon 러너에서 Rosetta 2로 실행 검증 (Rosetta 불가 시 경고 후 아키텍처 검증만 수행)
  - Linux musl 바이너리는 정적 링크 여부 확인

---

## 진행 기록 (2026-12-10)

- P0-2: `tabs/scheduler.rs`에 `read_user_crontab`/`write_user_crontab`/`append_cron_line`/`remove_cron_line` 추가. 정확히 일치하는 첫 줄만 제거, `crontab -l` 실패 시 중단, 실패를 상태줄에 표시.
- P0-3: `cleanup.rs::artifact_unused_for_days` — 프로젝트 루트 직속 항목 + 산출물 하위 2단계 mtime 최댓값 기준.
- P1-1: `log show/stream` 프로세스 필터를 `mac_proc_predicate`로 이스케이프, `log show`는 셸 없이 직접 실행. `journal:unit` echo 문구도 quote 처리.
- P1-2: `tabs/hardware.rs::mounts_for_disk` — `df -P` 파싱, `/dev/diskN` 또는 `/dev/diskNs<숫자>`만 매칭.
- P1-3: `zeroize` 도입. `SudoManager.password`와 비밀번호 모달 입력 버퍼를 `Zeroizing<String>`으로 변경(입력 버퍼는 256바이트 고정 용량으로 재할당 방지). `unsafe` 제거.
- P1-4: `uninstaller.rs::needs_sudo_fallback` — 홈 밖 `.app` 번들만 sudo 재시도, `rm -rf -- <path>` 인자 배열로 실행.
- P2: `sys::send_signal`(PID 숫자 검증, 실패 메시지 표시), `du -sk` 직접 실행.
- P3: clippy 경고 0건, CI에 clippy 단계 추가. 단위 테스트 21 → 30개.
