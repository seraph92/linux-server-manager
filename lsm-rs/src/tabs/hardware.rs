// [0] 물리 디스크(HDD/SSD/NVMe) 및 USB 외부 디바이스 관리 탭 모듈
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::i18n::{is_ko, tr};
use crate::sudo::SudoManager;
use crate::sys::{command_exists, fit_width, is_macos, run_cmd, run_shell, shell_quote};
use crate::tabs::overview::build_cpu_detail_report;
use crate::tabs::{clamp_cursor, move_cursor, DialogKind, PendingAction, TabNavKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HwMode {
    All,
    Disks,
    Usb,
}

#[derive(Debug, Clone)]
pub struct HwItem {
    pub kind: String,    // "DISK" or "USB"
    pub key_val: String, // "/dev/disk0" or "Bus:Dev|vid:pid"
    pub dev_col: String,
    pub type_col: String,
    pub size_spd: String,
    pub model: String,
    pub serial_id: String,
    pub fw_pwr: String,
    pub extra: String,
}

pub struct HardwareTab {
    pub cursor: usize,
    pub mode: HwMode,
    pub loaded: bool,
    pub disk_cnt: usize,
    pub usb_cnt: usize,
    pub items: Vec<HwItem>,
}

impl Default for HardwareTab {
    fn default() -> Self {
        Self::new()
    }
}

impl HardwareTab {
    pub fn new() -> Self {
        Self {
            cursor: 0,
            mode: HwMode::All,
            loaded: false,
            disk_cnt: 0,
            usb_cnt: 0,
            items: Vec::new(),
        }
    }

    pub fn load(&mut self, force: bool) {
        if self.loaded && !force {
            clamp_cursor(&mut self.cursor, self.items.len());
            return;
        }
        self.items.clear();
        self.disk_cnt = 0;
        self.usb_cnt = 0;

        let mut disks = Vec::new();
        let mut usbs = Vec::new();

        if is_macos() {
            if let Some(dlist) = run_shell("diskutil list physical 2>/dev/null | awk '/^\\/dev\\/disk[0-9]+/ {gsub(/\\/dev\\//,\"\",$1); print $1}'") {
                for dname in dlist.lines().map(str::trim).filter(|s| !s.is_empty()) {
                    let info = run_cmd("diskutil", &["info", dname]).unwrap_or_default();
                    let extract = |prefix: &str| -> String {
                        info.lines()
                            .find_map(|l| l.trim().strip_prefix(prefix))
                            .map(|s| s.trim().to_string())
                            .unwrap_or_default()
                    };
                    let model = {
                        let m = extract("Device / Media Name:");
                        if m.is_empty() { "Apple Disk".to_string() } else { m }
                    };
                    let sz = extract("Disk Size:")
                        .split_whitespace()
                        .take(2)
                        .collect::<Vec<_>>()
                        .join("");
                    let proto = extract("Protocol:");
                    let solid = extract("Solid State:");
                    let internal = extract("Internal:");
                    let smart = extract("SMART Status:");
                    let mtag = if internal == "No" || proto == "USB" {
                        format!("{}({})", tr("Ext", "외장"), if proto.is_empty() { "USB" } else { &proto })
                    } else if solid == "Yes" {
                        format!("SSD({})", if proto.is_empty() { "NVMe" } else { &proto })
                    } else {
                        format!("HDD({})", if proto.is_empty() { "SATA" } else { &proto })
                    };
                    let mounts = run_cmd("df", &["-P"])
                        .map(|out| mounts_for_disk(&out, dname).join(" "))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| tr("APFS/Container", "APFS/컨테이너").to_string());

                    disks.push(HwItem {
                        kind: "DISK".to_string(),
                        key_val: format!("/dev/{}", dname),
                        dev_col: format!("/dev/{}", dname),
                        type_col: mtag,
                        size_spd: if sz.is_empty() { "-".to_string() } else { sz },
                        model,
                        serial_id: format!("SMART:{}", if smart.is_empty() { "-" } else { &smart }),
                        fw_pwr: "-".to_string(),
                        extra: format!("{} → {}", if proto.is_empty() { "-" } else { &proto }, mounts),
                    });
                }
            }

            if let Some(usb_txt) = run_shell(
                "system_profiler SPUSBDataType 2>/dev/null | awk -F': ' '
                    /^        [^ ]/ { if (n != \"\") printf \"%s|%s|%s|%s|%s\\n\", n, pid, vid, spd, pwr; n=$1; gsub(/:/,\"\",n); pid=\"\"; vid=\"\"; spd=\"\"; pwr=\"\" }
                    /Product ID:/ { pid=$2 }
                    /Vendor ID:/ { vid=$2 }
                    /Speed:/ { spd=$2 }
                    /Current Available/ { pwr=$2 }
                    END { if (n != \"\") printf \"%s|%s|%s|%s|%s\\n\", n, pid, vid, spd, pwr }
                '",
            ) {
                for line in usb_txt.lines() {
                    let cols: Vec<&str> = line.split('|').collect();
                    if cols.len() >= 5 && !cols[0].trim().is_empty() {
                        let vid = if cols[2].trim().is_empty() { "0000" } else { cols[2].trim() };
                        let pid = if cols[1].trim().is_empty() { "0000" } else { cols[1].trim() };
                        usbs.push(HwItem {
                            kind: "USB".to_string(),
                            key_val: format!("{}|{}:{}", cols[0].trim(), vid, pid),
                            dev_col: "USB-Port".to_string(),
                            type_col: tr("Ext/USB Device", "외부/USB장치").to_string(),
                            size_spd: if cols[3].trim().is_empty() { "-" } else { cols[3].trim() }.to_string(),
                            model: cols[0].trim().to_string(),
                            serial_id: format!("ID {}:{}", vid, pid),
                            fw_pwr: if cols[4].trim().is_empty() { "-" } else { cols[4].trim() }.to_string(),
                            extra: "USB Bus Device".to_string(),
                        });
                    }
                }
            }
        } else {
            if let Some(dtxt) = run_cmd(
                "lsblk",
                &["-dn", "-e7", "-o", "NAME,TYPE,SIZE,TRAN,MODEL,SERIAL"],
            ) {
                for line in dtxt.lines() {
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() < 3 {
                        continue;
                    }
                    let name = cols[0];
                    let dtype = cols[1];
                    let size = cols[2];
                    let tran = cols.get(3).copied().unwrap_or("local");
                    let model = cols.get(4).copied().unwrap_or("Generic Disk");
                    let serial = cols.get(5).copied().unwrap_or("-");
                    let mtag = if dtype == "rom" {
                        "ODD/ROM"
                    } else if tran == "usb" {
                        "USB-DISK"
                    } else if tran == "nvme" || name.starts_with("nvme") {
                        "NVMe-SSD"
                    } else {
                        "DISK"
                    };
                    disks.push(HwItem {
                        kind: "DISK".to_string(),
                        key_val: format!("/dev/{}", name),
                        dev_col: format!("/dev/{}", name),
                        type_col: mtag.to_string(),
                        size_spd: size.to_string(),
                        model: model.to_string(),
                        serial_id: serial.to_string(),
                        fw_pwr: "-".to_string(),
                        extra: tran.to_uppercase(),
                    });
                }
            }
            if let Some(utxt) = run_cmd("lsusb", &[]) {
                for line in utxt.lines() {
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() >= 7 {
                        let bus = cols[1];
                        let dev = cols[3].trim_end_matches(':');
                        let vid_pid = cols[5];
                        let desc = cols[6..].join(" ");
                        usbs.push(HwItem {
                            kind: "USB".to_string(),
                            key_val: format!("{}:{}|{}", bus, dev, vid_pid),
                            dev_col: format!("Bus{}:Dev{}", bus, dev),
                            type_col: tr("USB Device", "USB장치").to_string(),
                            size_spd: "-".to_string(),
                            model: desc,
                            serial_id: format!("ID {}", vid_pid),
                            fw_pwr: "-".to_string(),
                            extra: "USB Bus Device".to_string(),
                        });
                    }
                }
            }
        }

        self.disk_cnt = disks.len();
        self.usb_cnt = usbs.len();
        match self.mode {
            HwMode::All => {
                self.items.extend(disks);
                self.items.extend(usbs);
            }
            HwMode::Disks => self.items.extend(disks),
            HwMode::Usb => self.items.extend(usbs),
        }
        self.loaded = true;
        clamp_cursor(&mut self.cursor, self.items.len());
    }

    pub fn handle_key(&mut self, key: TabNavKey, sudo: &mut SudoManager) -> PendingAction {
        let total = self.items.len();
        if move_cursor(&mut self.cursor, total, key) {
            return PendingAction::None;
        }
        let target = self.items.get(self.cursor).cloned();

        match key {
            TabNavKey::Char('r') | TabNavKey::Char('R') => {
                self.loaded = false;
                PendingAction::Status(
                    tr(
                        "Refreshed disk and USB device list.",
                        "디스크 및 USB 디바이스 목록을 새로고침했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('v') => {
                self.mode = match self.mode {
                    HwMode::All => HwMode::Disks,
                    HwMode::Disks => HwMode::Usb,
                    HwMode::Usb => HwMode::All,
                };
                self.cursor = 0;
                self.loaded = false;
                PendingAction::Status(
                    tr(
                        "Switched hardware view mode.",
                        "하드웨어 보기 모드를 전환했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Enter | TabNavKey::Char('i') => {
                if let Some(t) = target {
                    if is_macos() {
                        let script = if t.kind == "DISK" {
                            let qd = shell_quote(&t.key_val);
                            format!("diskutil info {}; echo ''; diskutil list {}", qd, qd)
                        } else {
                            "system_profiler SPUSBDataType".to_string()
                        };
                        return PendingAction::RunExternal {
                            script,
                            privileged: false,
                            reload_active_tab: false,
                            status_after: None,
                        };
                    }
                    if t.kind == "DISK" {
                        let qd = shell_quote(&t.key_val);
                        return PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                            script: format!(
                                "lsblk -o NAME,MODEL,SERIAL,SIZE,ROTA,TRAN,FSTYPE,UUID,MOUNTPOINT {}; echo ''; udevadm info --query=property --name={} | grep -E 'ID_MODEL|ID_SERIAL|ID_REVISION|ID_BUS|ID_ATA|ID_PART_TABLE|ID_USB'; echo ''; hdparm -I {} 2>/dev/null | head -n 45 || true",
                                qd, qd, qd
                            ),
                            privileged: true,
                            reload_active_tab: false,
                            status_after: None,
                        }));
                    } else {
                        let bus_dev = t.key_val.split('|').next().unwrap_or("");
                        let qb = shell_quote(bus_dev);
                        return PendingAction::RunExternal {
                            script: format!("lsusb -v -s {} 2>/dev/null | head -n 65 || lsusb -s {}; echo ''; lsusb -t", qb, qb),
                            privileged: false,
                            reload_active_tab: false,
                            status_after: None,
                        };
                    }
                }
                PendingAction::None
            }
            TabNavKey::Char('s') => {
                if !command_exists("smartctl") {
                    if !is_macos() {
                        return PendingAction::NeedConfirm {
                            message: tr(
                                "Install 'smartmontools' package for SMART disk diagnostics?",
                                "SMART 디스크 진단을 위해 'smartmontools' 패키지를 설치하시겠습니까?",
                            )
                            .to_string(),
                            kind: DialogKind::HwSmartInstall,
                        };
                    }
                    return PendingAction::Status(
                        tr(
                            "smartctl is not installed (brew install smartmontools).",
                            "smartctl이 설치되어 있지 않습니다 (brew install smartmontools).",
                        )
                        .to_string(),
                    );
                }
                let disk_dev = target
                    .filter(|t| t.kind == "DISK")
                    .map(|t| t.key_val)
                    .unwrap_or_else(|| {
                        if is_macos() {
                            "/dev/disk0".to_string()
                        } else {
                            "/dev/sda".to_string()
                        }
                    });
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("smartctl -H -i -A {}", shell_quote(&disk_dev)),
                    privileged: true,
                    reload_active_tab: false,
                    status_after: None,
                }))
            }
            TabNavKey::Char('l') => {
                let script = if is_macos() {
                    "log show --last 30m --predicate 'eventMessage CONTAINS \"USB\" OR eventMessage CONTAINS \"disk\"' --style compact 2>/dev/null | tail -n 35".to_string()
                } else {
                    "journalctl -k --no-pager -n 150 2>/dev/null | grep -iE 'usb [0-9]|new .* usb device|usb disconnect|sd [0-9]|Attached SCSI|sd[a-z]:' | tail -n 35".to_string()
                };
                PendingAction::RunExternal {
                    script,
                    privileged: false,
                    reload_active_tab: false,
                    status_after: None,
                }
            }
            TabNavKey::Char('p')
            | TabNavKey::Char('P')
            | TabNavKey::Char('h')
            | TabNavKey::Char('H') => PendingAction::ShowDetail {
                title: tr(
                    "System Hardware Detailed Specs",
                    "시스템 전체 하드웨어 상세 스펙",
                )
                .to_string(),
                content: build_system_hw_report(sudo),
            },
            TabNavKey::Char('c') | TabNavKey::Char('C') => PendingAction::ShowDetail {
                title: tr(
                    "CPU Architecture, Virtualization & Hardware Features",
                    "CPU 아키텍처, 가상화 및 하드웨어 특성 리포트",
                )
                .to_string(),
                content: build_cpu_detail_report(),
            },
            TabNavKey::Char('m') if !is_macos() => {
                let init = target
                    .filter(|t| t.kind == "DISK")
                    .map(|t| format!("{}1", t.key_val))
                    .unwrap_or_else(|| "/dev/sdb1".to_string());
                PendingAction::NeedInput {
                    title: tr(
                        "Enter partition path to mount/unmount (e.g. /dev/sdc1)",
                        "마운트 또는 언마운트할 파티션 경로 입력 (예: /dev/sdc1)",
                    )
                    .to_string(),
                    initial: init,
                    kind: DialogKind::HwMountPartInput,
                }
            }
            _ => PendingAction::None,
        }
    }

    pub fn render(&mut self, f: &mut Frame, area: Rect) -> Option<Rect> {
        self.load(false);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(5)])
            .split(area);

        let mode_str = match self.mode {
            HwMode::All => {
                if is_ko() {
                    format!(
                        "[통합: 디스크({}개) + USB({}개)] (v: 모드 전환)",
                        self.disk_cnt, self.usb_cnt
                    )
                } else {
                    format!(
                        "[All: Disks({}) + USB({})] (v: Switch Mode)",
                        self.disk_cnt, self.usb_cnt
                    )
                }
            }
            HwMode::Disks => {
                if is_ko() {
                    format!("[물리 디스크 전용 ({}개)] (v: USB 전용)", self.disk_cnt)
                } else {
                    format!("[Physical Disks Only ({})] (v: USB Only)", self.disk_cnt)
                }
            }
            HwMode::Usb => {
                if is_ko() {
                    format!("[USB 디바이스 전용 ({}개)] (v: 통합 보기)", self.usb_cnt)
                } else {
                    format!("[USB Devices Only ({})] (v: All)", self.usb_cnt)
                }
            }
        };
        let smart_str = if command_exists("smartctl") {
            tr("● smartctl available ([s])", "● smartctl 사용 가능 ([s])")
        } else {
            tr("smartctl not installed", "smartctl 미설치")
        };
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    tr(" Mode: ", " 모드: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(mode_str),
                Span::raw("  │  "),
                Span::styled(
                    "SMART: ",
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(smart_str, Style::default().fg(Color::Green)),
            ]))
            .block(
                Block::default()
                    .title(if is_ko() {
                        format!(
                            " 물리 디스크 및 USB 외부 디바이스 (총 {}개) ",
                            self.items.len()
                        )
                    } else {
                        format!(
                            " Physical Disks & USB Devices ({} total) ",
                            self.items.len()
                        )
                    })
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            ),
            chunks[0],
        );

        let rows: Vec<Row> = self
            .items
            .iter()
            .map(|item| {
                let tcol = if item.kind == "USB" {
                    Color::Magenta
                } else if item.type_col.contains("HDD") {
                    Color::Yellow
                } else {
                    Color::Green
                };
                Row::new(vec![
                    ratatui::widgets::Cell::from(fit_width(&item.dev_col, 14)),
                    ratatui::widgets::Cell::from(fit_width(&item.type_col, 16))
                        .style(Style::default().fg(tcol)),
                    ratatui::widgets::Cell::from(fit_width(&item.size_spd, 10))
                        .style(Style::default().fg(Color::Cyan)),
                    ratatui::widgets::Cell::from(fit_width(&item.model, 24)),
                    ratatui::widgets::Cell::from(fit_width(&item.serial_id, 20)),
                    ratatui::widgets::Cell::from(fit_width(&item.fw_pwr, 10)),
                    ratatui::widgets::Cell::from(item.extra.clone()),
                ])
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(14),
                Constraint::Length(16),
                Constraint::Length(10),
                Constraint::Length(24),
                Constraint::Length(20),
                Constraint::Length(10),
                Constraint::Min(12),
            ],
        )
        .header(
            Row::new(vec![
                tr("DEVICE/BUS", "장치/버스"),
                tr("TYPE", "종류(TYPE)"),
                tr("SIZE/SPD", "용량/속도"),
                tr("MODEL / DESCRIPTION", "모델명 / 설명"),
                tr("SERIAL / USB ID", "시리얼 / USB ID"),
                tr("FW/PWR", "펌웨어/전력"),
                tr("INTERFACE/MOUNT", "인터페이스/마운트"),
            ])
            .style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        )
        .row_highlight_style(
            Style::default()
                .bg(Color::Rgb(25, 65, 110))
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

        let mut state = TableState::default();
        if !self.items.is_empty() {
            state.select(Some(self.cursor));
        }
        f.render_stateful_widget(table, chunks[1], &mut state);

        Some(Rect {
            x: chunks[1].x + 1,
            y: chunks[1].y + 2,
            width: chunks[1].width.saturating_sub(2),
            height: chunks[1].height.saturating_sub(3),
        })
    }

    pub fn snapshot_lines(&mut self) -> Vec<String> {
        self.load(true);
        let mut out = vec![if is_ko() {
            format!(
                "━━ [0] 물리 디스크 & USB 디바이스 (디스크 {}개 / USB {}개) ━━",
                self.disk_cnt, self.usb_cnt
            )
        } else {
            format!(
                "━━ [0] Physical Disks & USB Devices ({} Disks / {} USB) ━━",
                self.disk_cnt, self.usb_cnt
            )
        }];
        for item in &self.items {
            out.push(format!(
                "  • {:<14} {:<16} {:<10} {:<22} {} ({})",
                item.dev_col, item.type_col, item.size_spd, item.model, item.serial_id, item.extra
            ));
        }
        out
    }
}

/// `lsm-rs sysinfo` 및 `[p]` 키에서 공용으로 사용하는 시스템 하드웨어 상세 리포트 생성
pub fn build_system_hw_report(sudo: &mut SudoManager) -> String {
    if is_macos() {
        return run_cmd(
            "system_profiler",
            &[
                "SPHardwareDataType",
                "SPMemoryDataType",
                "SPStorageDataType",
            ],
        )
        .unwrap_or_else(|| {
            tr("system_profiler output failed", "system_profiler 출력 실패").to_string()
        });
    }

    let mut s = String::new();
    s.push_str(tr(
        "━━ System Hardware Detailed Specs (Board / BIOS / Memory / PCIe) ━━\n\n",
        "━━ 시스템 전체 하드웨어 상세 스펙 (메인보드 / BIOS / 메모리 / PCIe) ━━\n\n",
    ));
    s.push_str(tr(
        "[1. System / Motherboard / BIOS Info]\n",
        "[1. 시스템 / 메인보드 / BIOS 정보]\n",
    ));
    let read_dmi = |name: &str| {
        std::fs::read_to_string(format!("/sys/devices/virtual/dmi/id/{}", name))
            .map(|v| v.trim().to_string())
            .unwrap_or_else(|_| "-".to_string())
    };
    s.push_str(&format!(
        "  • {}: {} {}\n",
        tr("System Model", "시스템 모델"),
        read_dmi("sys_vendor"),
        read_dmi("product_name")
    ));
    s.push_str(&format!(
        "  • {}: {} {}\n",
        tr("Motherboard", "메인보드   "),
        read_dmi("board_vendor"),
        read_dmi("board_name")
    ));
    let boot_mode = if std::path::Path::new("/sys/firmware/efi").exists() {
        "UEFI"
    } else {
        "Legacy BIOS"
    };
    s.push_str(&format!(
        "  • BIOS/UEFI   : {} ({}) │ {}\n",
        read_dmi("bios_version"),
        read_dmi("bios_date"),
        boot_mode
    ));

    s.push_str(tr("\n[2. Memory Info]\n", "\n[2. 메모리 정보]\n"));
    if sudo.has_access() && command_exists("dmidecode") {
        if let Ok(out) = sudo.run_privileged("dmidecode", &["-t", "memory"]) {
            for line in String::from_utf8_lossy(&out.stdout).lines().take(50) {
                s.push_str(&format!("  {}\n", line));
            }
        }
    } else if let Some(mem) = run_shell("awk '/^(MemTotal|MemFree|MemAvailable|SwapTotal)/{printf \"  • %s\\n\", $0}' /proc/meminfo 2>/dev/null") {
        s.push_str(&mem);
    }

    s.push_str(tr(
        "\n[3. PCIe Devices (lspci)]\n",
        "\n[3. PCIe 장치 (lspci)]\n",
    ));
    if let Some(pci) = run_shell("lspci 2>/dev/null | head -n 25 | sed 's/^/  /'") {
        s.push_str(&pci);
    }
    s
}

/// `df -P` 출력에서 /dev/<disk> 또는 그 파티션(/dev/<disk>s<N>)의 마운트 지점만 추출.
/// (정규식 부분일치로 disk1 이 disk10s1 에 매칭되던 문제 방지)
pub fn mounts_for_disk(df_output: &str, disk: &str) -> Vec<String> {
    let dev = format!("/dev/{}", disk);
    df_output
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 6 {
                return None;
            }
            let fs = fields[0];
            let is_match = fs == dev
                || fs
                    .strip_prefix(dev.as_str())
                    .and_then(|rest| rest.strip_prefix('s'))
                    .map(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                    .unwrap_or(false);
            is_match.then(|| fields[5..].join(" "))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mounts_for_disk_exact_partition_match() {
        let df = "Filesystem 512-blocks Used Available Capacity Mounted on\n\
/dev/disk1s1 100 50 50 50% /\n\
/dev/disk10s1 100 50 50 50% /Volumes/Ext Drive\n\
/dev/disk1 100 50 50 50% /Volumes/Raw\n\
/dev/disk1s2x 100 50 50 50% /bad\n";
        assert_eq!(mounts_for_disk(df, "disk1"), vec!["/", "/Volumes/Raw"]);
        assert_eq!(mounts_for_disk(df, "disk10"), vec!["/Volumes/Ext Drive"]);
        assert!(mounts_for_disk(df, "disk2").is_empty());
    }
}
