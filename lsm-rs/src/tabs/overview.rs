// [1] 시스템 리소스 및 GPU 모니터링 대시보드 탭 모듈
use std::time::Instant;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, Paragraph, Row, Table};
use ratatui::Frame;
use sysinfo::{Disks, Networks, System};

use crate::i18n::{is_ko, tr};
use crate::sudo::SudoManager;
use crate::sys::{fit_width, format_bps, format_bytes, is_macos, run_cmd, run_shell};
use crate::tabs::{PendingAction, TabNavKey};

#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub model: String,
    pub detail: String,
    pub util_pct: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct DiskUsageRow {
    pub mount: String,
    pub used: u64,
    pub total: u64,
    pub pct: u16,
    pub fs: String,
}

#[derive(Debug, Clone)]
pub struct NetIfaceRow {
    pub name: String,
    pub state: String,
    pub ip: String,
}

#[derive(Debug, Clone)]
pub struct TopProcRow {
    pub pid: String,
    pub user: String,
    pub cpu: f32,
    pub mem_mb: u64,
    pub cmd: String,
}

/// 대시보드 요약 탭 상태
pub struct OverviewTab {
    sys: System,
    disks: Disks,
    networks: Networks,
    last_sample: Option<Instant>,
    pub os_name: String,
    pub kernel: String,
    pub uptime_str: String,
    pub load_avg: String,
    pub cpu_pct: u16,
    pub cpu_cores: usize,
    pub cpu_temp: Option<i32>,
    pub ram_used: u64,
    pub ram_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
    pub disk_r_bps: u64,
    pub disk_w_bps: u64,
    prev_disk_r: u64,
    prev_disk_w: u64,
    pub gpus: Vec<GpuInfo>,
    pub disk_rows: Vec<DiskUsageRow>,
    pub net_ifaces: Vec<NetIfaceRow>,
    pub top_procs: Vec<TopProcRow>,
}

impl Default for OverviewTab {
    fn default() -> Self {
        Self::new()
    }
}

impl OverviewTab {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();
        let disks = Disks::new_with_refreshed_list();
        let networks = Networks::new_with_refreshed_list();
        Self {
            sys,
            disks,
            networks,
            last_sample: None,
            os_name: System::long_os_version().unwrap_or_else(|| std::env::consts::OS.to_string()),
            kernel: System::kernel_version().unwrap_or_else(|| "-".to_string()),
            uptime_str: String::new(),
            load_avg: String::new(),
            cpu_pct: 0,
            cpu_cores: 1,
            cpu_temp: None,
            ram_used: 0,
            ram_total: 1,
            swap_used: 0,
            swap_total: 0,
            net_rx_bps: 0,
            net_tx_bps: 0,
            disk_r_bps: 0,
            disk_w_bps: 0,
            prev_disk_r: 0,
            prev_disk_w: 0,
            gpus: Vec::new(),
            disk_rows: Vec::new(),
            net_ifaces: Vec::new(),
            top_procs: Vec::new(),
        }
    }

    /// 메트릭 주기적 샘플링 (CPU, RAM, Swap, Disk I/O, Network, GPU, Top Processes)
    pub fn refresh(&mut self) {
        let now = Instant::now();
        let dt_secs = self
            .last_sample
            .map(|t| now.duration_since(t).as_secs_f64().max(0.2))
            .unwrap_or(1.0);

        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.sys
            .refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        self.disks.refresh(true);
        self.networks.refresh(true);

        self.cpu_cores = self.sys.cpus().len().max(1);
        self.cpu_pct = self.sys.global_cpu_usage().round().clamp(0.0, 100.0) as u16;
        self.ram_total = self.sys.total_memory().max(1);
        self.ram_used = self.sys.used_memory();
        self.swap_total = self.sys.total_swap();
        self.swap_used = self.sys.used_swap();

        let up = System::uptime();
        let days = up / 86400;
        let hrs = (up % 86400) / 3600;
        let mins = (up % 3600) / 60;
        self.uptime_str = if days > 0 {
            if is_ko() {
                format!("{}일 {}시간 {}분", days, hrs, mins)
            } else {
                format!("{}d {}h {}m", days, hrs, mins)
            }
        } else if is_ko() {
            format!("{}시간 {}분", hrs, mins)
        } else {
            format!("{}h {}m", hrs, mins)
        };

        let la = System::load_average();
        self.load_avg = format!("{:.2}, {:.2}, {:.2}", la.one, la.five, la.fifteen);

        // 네트워크 RX/TX 합산
        let mut rx_delta = 0u64;
        let mut tx_delta = 0u64;
        for (name, data) in self.networks.iter() {
            if name == "lo" || name == "lo0" {
                continue;
            }
            rx_delta = rx_delta.saturating_add(data.received());
            tx_delta = tx_delta.saturating_add(data.transmitted());
        }
        self.net_rx_bps = ((rx_delta as f64) / dt_secs) as u64;
        self.net_tx_bps = ((tx_delta as f64) / dt_secs) as u64;

        // 디스크 I/O (프로세스 기준 합산 또는 Linux /proc/diskstats)
        let (dr, dw) = sample_disk_io_totals(&self.sys);
        if self.last_sample.is_some() && dr >= self.prev_disk_r && dw >= self.prev_disk_w {
            self.disk_r_bps = (((dr - self.prev_disk_r) as f64) / dt_secs) as u64;
            self.disk_w_bps = (((dw - self.prev_disk_w) as f64) / dt_secs) as u64;
        }
        self.prev_disk_r = dr;
        self.prev_disk_w = dw;
        self.last_sample = Some(now);

        // 파티션 목록
        self.disk_rows.clear();
        for d in self.disks.list() {
            let total = d.total_space();
            if total == 0 {
                continue;
            }
            let mp = d.mount_point().to_string_lossy().to_string();
            if mp.starts_with("/System/Volumes/") && mp != "/System/Volumes/Data" {
                continue;
            }
            let avail = d.available_space();
            let used = total.saturating_sub(avail);
            let pct = ((used as f64 / total as f64) * 100.0).round() as u16;
            self.disk_rows.push(DiskUsageRow {
                mount: mp,
                used,
                total,
                pct,
                fs: d.name().to_string_lossy().to_string(),
            });
            if self.disk_rows.len() >= 4 {
                break;
            }
        }

        // 상위 프로세스 (CPU 내림차순)
        let mut procs: Vec<_> = self.sys.processes().values().collect();
        procs.sort_by(|a, b| {
            b.cpu_usage()
                .partial_cmp(&a.cpu_usage())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        self.top_procs = procs
            .into_iter()
            .take(6)
            .map(|p| TopProcRow {
                pid: p.pid().to_string(),
                user: p
                    .user_id()
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                cpu: p.cpu_usage(),
                mem_mb: p.memory() / (1024 * 1024),
                cmd: p.name().to_string_lossy().to_string(),
            })
            .collect();

        self.gpus = detect_gpus();
        if self.net_ifaces.is_empty() {
            self.net_ifaces = detect_net_ifaces();
        }
        self.cpu_temp = read_cpu_temp();
    }

    pub fn handle_key(&mut self, key: TabNavKey, _sudo: &mut SudoManager) -> PendingAction {
        match key {
            TabNavKey::Char('r') | TabNavKey::Char('R') => {
                self.gpus.clear();
                self.net_ifaces.clear();
                self.refresh();
                PendingAction::Status(
                    tr(
                        "Refreshed resource & GPU metrics.",
                        "리소스 및 GPU 데이터를 새로고침했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('c') | TabNavKey::Char('C') => PendingAction::ShowDetail {
                title: tr(
                    "CPU Architecture, Virtualization & Hardware Features",
                    "CPU 아키텍처, 가상화 및 하드웨어 특성 리포트",
                )
                .to_string(),
                content: build_cpu_detail_report(),
            },
            TabNavKey::Char('v') | TabNavKey::Char('V') => {
                let script = if is_macos() {
                    "system_profiler SPDisplaysDataType".to_string()
                } else {
                    "lspci | grep -iE 'vga|3d|display'; echo ''; nvidia-smi 2>/dev/null || ls -la /sys/class/drm/ 2>/dev/null".to_string()
                };
                PendingAction::RunExternal {
                    script,
                    privileged: false,
                    reload_active_tab: false,
                    status_after: None,
                }
            }
            _ => PendingAction::None,
        }
    }

    pub fn render(&mut self, f: &mut Frame, area: Rect) -> Option<Rect> {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(4),                                      // 시스템 요약
                Constraint::Length(6), // CPU/RAM/Swap/IO 게이지
                Constraint::Length(3 + self.gpus.len().min(2) as u16), // GPU
                Constraint::Length(3 + self.disk_rows.len().max(1) as u16), // 디스크 & 네트워크
                Constraint::Min(5),    // 상위 프로세스
            ])
            .split(area);

        // 1. 시스템 요약
        let temp_str = self
            .cpu_temp
            .map(|t| format!("{}°C", t))
            .unwrap_or_else(|| "N/A".to_string());
        let summary_text = vec![
            Line::from(vec![
                Span::styled(
                    "OS: ",
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!(
                    "{} ({} {})  │  ",
                    self.os_name,
                    tr("Kernel", "커널"),
                    self.kernel
                )),
                Span::styled(
                    tr("Uptime: ", "가동시간: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(&self.uptime_str),
            ]),
            Line::from(vec![
                Span::styled(
                    "Load Avg: ",
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("{}  │  ", self.load_avg)),
                Span::styled(
                    tr("Cores: ", "코어: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("{}  │  ", self.cpu_cores)),
                Span::styled(
                    tr("CPU Temp: ", "CPU 온도: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(temp_str),
                Span::raw(format!(
                    "  │  {} ↓ {} / ↑ {}  │  {} R {} / W {}",
                    tr("Net", "네트워크"),
                    format_bps(self.net_rx_bps),
                    format_bps(self.net_tx_bps),
                    tr("Disk", "디스크"),
                    format_bps(self.disk_r_bps),
                    format_bps(self.disk_w_bps)
                )),
            ]),
        ];
        let summary = Paragraph::new(summary_text).block(
            Block::default()
                .title(tr(" System Overview ", " 시스템 개요 (System Overview) "))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(summary, chunks[0]);

        // 2. CPU / RAM / Swap 게이지
        let gauge_block = Block::default()
            .title(tr(
                " Real-Time Resources (CPU / RAM / Swap) ",
                " 실시간 리소스 (CPU / RAM / Swap) ",
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray));
        let inner = gauge_block.inner(chunks[1]);
        f.render_widget(gauge_block, chunks[1]);

        let g_rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(0),
            ])
            .split(inner);

        let cpu_color = pct_color(self.cpu_pct);
        let cpu_g = Gauge::default()
            .gauge_style(Style::default().fg(cpu_color).bg(Color::DarkGray))
            .percent(self.cpu_pct.min(100))
            .label(format!(
                "{}: {}%",
                tr("CPU Usage", "CPU 사용률"),
                self.cpu_pct
            ));
        f.render_widget(cpu_g, g_rows[0]);

        let ram_pct = ((self.ram_used as f64 / self.ram_total as f64) * 100.0).round() as u16;
        let ram_g = Gauge::default()
            .gauge_style(Style::default().fg(pct_color(ram_pct)).bg(Color::DarkGray))
            .percent(ram_pct.min(100))
            .label(format!(
                "RAM: {} / {} ({}%)",
                format_bytes(self.ram_used),
                format_bytes(self.ram_total),
                ram_pct
            ));
        f.render_widget(ram_g, g_rows[1]);

        let swap_pct = if self.swap_total > 0 {
            ((self.swap_used as f64 / self.swap_total as f64) * 100.0).round() as u16
        } else {
            0
        };
        let swap_g = Gauge::default()
            .gauge_style(Style::default().fg(Color::Magenta).bg(Color::DarkGray))
            .percent(swap_pct.min(100))
            .label(format!(
                "Swap: {} / {} ({}%)",
                format_bytes(self.swap_used),
                format_bytes(self.swap_total),
                swap_pct
            ));
        f.render_widget(swap_g, g_rows[2]);

        let iface_line = if self.net_ifaces.is_empty() {
            tr(
                "Checking active network interfaces...",
                "활성 네트워크 인터페이스 확인 중",
            )
            .to_string()
        } else {
            self.net_ifaces
                .iter()
                .map(|n| format!("{}({})={}", n.name, n.state, n.ip))
                .collect::<Vec<_>>()
                .join("  │  ")
        };
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("NIC: ", Style::default().fg(Color::Cyan)),
                Span::raw(iface_line),
            ])),
            g_rows[3],
        );

        // 3. GPU 섹션
        let gpu_lines: Vec<Line> = if self.gpus.is_empty() {
            vec![Line::from(tr(
                " No GPU detected.",
                " 감지된 GPU 정보가 없습니다.",
            ))]
        } else {
            self.gpus
                .iter()
                .take(2)
                .map(|g| {
                    let util = format_gpu_util(g.util_pct);
                    Line::from(vec![
                        Span::styled(" • ", Style::default().fg(Color::Cyan)),
                        Span::styled(
                            &g.model,
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(format!("  {}{}", g.detail, util)),
                    ])
                })
                .collect()
        };
        f.render_widget(
            Paragraph::new(gpu_lines).block(
                Block::default()
                    .title(tr(
                        " Graphics Card (GPU) [v: Details] ",
                        " 그래픽 카드 (GPU) [v: 상세] ",
                    ))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            ),
            chunks[2],
        );

        // 4. 마운트 파티션 사용량
        let disk_lines: Vec<Line> = if self.disk_rows.is_empty() {
            vec![Line::from(tr(
                " No mounted disks found",
                " 마운트된 디스크 정보 없음",
            ))]
        } else {
            self.disk_rows
                .iter()
                .map(|d| {
                    let c = pct_color(d.pct);
                    Line::from(vec![
                        Span::styled(
                            format!(" {:<20} ", fit_width(&d.mount, 20)),
                            Style::default().add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(format!("{:>3}% ", d.pct), Style::default().fg(c)),
                        Span::raw(format!(
                            "({} / {})  [{}]",
                            format_bytes(d.used),
                            format_bytes(d.total),
                            d.fs
                        )),
                    ])
                })
                .collect()
        };
        f.render_widget(
            Paragraph::new(disk_lines).block(
                Block::default()
                    .title(tr(
                        " Disk Partitions ",
                        " 디스크 파티션 사용량 (Partitions) ",
                    ))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            ),
            chunks[3],
        );

        // 5. 상위 프로세스
        let rows: Vec<Row> = self
            .top_procs
            .iter()
            .map(|p| {
                Row::new(vec![
                    p.pid.clone(),
                    fit_width(&p.user, 10),
                    format!("{:.1}%", p.cpu),
                    format!("{} MB", p.mem_mb),
                    p.cmd.clone(),
                ])
            })
            .collect();
        let table = Table::new(
            rows,
            [
                Constraint::Length(8),
                Constraint::Length(12),
                Constraint::Length(9),
                Constraint::Length(10),
                Constraint::Min(20),
            ],
        )
        .header(
            Row::new(vec![
                "PID",
                "USER",
                "CPU%",
                "MEM",
                tr("COMMAND", "명령어(COMMAND)"),
            ])
            .style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .block(
            Block::default()
                .title(tr(
                    " Top CPU Processes ",
                    " 상위 CPU 점유 프로세스 (Top Processes) ",
                ))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(table, chunks[4]);
        None
    }

    pub fn snapshot_lines(&mut self) -> Vec<String> {
        self.refresh();
        // 첫 CPU 샘플은 0일 수 있어 짧은 대기 후 재샘플링
        std::thread::sleep(std::time::Duration::from_millis(250));
        self.refresh();

        let ram_pct = ((self.ram_used as f64 / self.ram_total as f64) * 100.0).round() as u16;
        let swap_pct = if self.swap_total > 0 {
            ((self.swap_used as f64 / self.swap_total as f64) * 100.0).round() as u16
        } else {
            0
        };
        let mut out = vec![
            tr(
                "━━ [1] System Resource & GPU Overview ━━",
                "━━ [1] 시스템 리소스 및 GPU 요약 (Overview) ━━",
            )
            .to_string(),
            format!("OS / Kernel : {} ({})", self.os_name, self.kernel),
            format!(
                "{:<11} : {} | Load Avg: {}",
                tr("Uptime", "가동시간"),
                self.uptime_str,
                self.load_avg
            ),
            format!(
                "CPU ({:>2}{}) : {}%{}",
                self.cpu_cores,
                tr("c", "코어"),
                self.cpu_pct,
                self.cpu_temp
                    .map(|t| format!(" ({}°C)", t))
                    .unwrap_or_default()
            ),
            format!(
                "RAM         : {} / {} ({}%)",
                format_bytes(self.ram_used),
                format_bytes(self.ram_total),
                ram_pct
            ),
            format!(
                "Swap        : {} / {} ({}%)",
                format_bytes(self.swap_used),
                format_bytes(self.swap_total),
                swap_pct
            ),
            format!(
                "{:<11} : RX {} / TX {}",
                tr("Network", "네트워크"),
                format_bps(self.net_rx_bps),
                format_bps(self.net_tx_bps)
            ),
            format!(
                "{:<11} : Read {} / Write {}",
                tr("Disk I/O", "디스크 I/O"),
                format_bps(self.disk_r_bps),
                format_bps(self.disk_w_bps)
            ),
        ];
        if !self.gpus.is_empty() {
            out.push("── GPU ──".to_string());
            for g in &self.gpus {
                let util = format_gpu_util(g.util_pct);
                out.push(format!("  • {} | {}{}", g.model, g.detail, util));
            }
        }
        out.push(tr("── Partitions ──", "── 파티션 ──").to_string());
        for d in &self.disk_rows {
            out.push(format!(
                "  • {:<20} {:>3}% ({}/{}) [{}]",
                d.mount,
                d.pct,
                format_bytes(d.used),
                format_bytes(d.total),
                d.fs
            ));
        }
        out.push(tr("── Top CPU Processes ──", "── 상위 CPU 프로세스 ──").to_string());
        for p in &self.top_procs {
            out.push(format!(
                "  • PID {:<7} CPU {:>5.1}% MEM {:>5}MB  {}",
                p.pid, p.cpu, p.mem_mb, p.cmd
            ));
        }
        out
    }
}

fn pct_color(pct: u16) -> Color {
    if pct >= 85 {
        Color::Red
    } else if pct >= 65 {
        Color::Yellow
    } else {
        Color::Green
    }
}

fn sample_disk_io_totals(sys: &System) -> (u64, u64) {
    if !is_macos() {
        if let Ok(content) = std::fs::read_to_string("/proc/diskstats") {
            let mut r_sec = 0u64;
            let mut w_sec = 0u64;
            for line in content.lines() {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 10 {
                    let dev = cols[2];
                    if dev.starts_with("sd")
                        || dev.starts_with("nvme")
                        || dev.starts_with("vd")
                        || dev.starts_with("xvd")
                    {
                        r_sec = r_sec.saturating_add(cols[5].parse::<u64>().unwrap_or(0));
                        w_sec = w_sec.saturating_add(cols[9].parse::<u64>().unwrap_or(0));
                    }
                }
            }
            return (r_sec.saturating_mul(512), w_sec.saturating_mul(512));
        }
    }
    let mut r = 0u64;
    let mut w = 0u64;
    for p in sys.processes().values() {
        let du = p.disk_usage();
        r = r.saturating_add(du.total_read_bytes);
        w = w.saturating_add(du.total_written_bytes);
    }
    (r, w)
}

fn read_cpu_temp() -> Option<i32> {
    if is_macos() {
        return None;
    }
    let entries = std::fs::read_dir("/sys/class/hwmon").ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if let Ok(raw) = std::fs::read_to_string(p.join("temp1_input")) {
            if let Ok(mv) = raw.trim().parse::<i32>() {
                return Some(mv / 1000);
            }
        }
    }
    None
}

fn format_gpu_util(util_pct: Option<u8>) -> String {
    util_pct
        .map(|u| {
            if is_ko() {
                format!(" [사용률 {}%]", u)
            } else {
                format!(" [Util {}%]", u)
            }
        })
        .unwrap_or_default()
}

fn detect_gpus() -> Vec<GpuInfo> {
    let mut out = Vec::new();
    if is_macos() {
        if let Some(txt) = run_cmd("system_profiler", &["SPDisplaysDataType"]) {
            let mut model = String::new();
            let mut cores = "-".to_string();
            let mut vram = "Unified".to_string();
            let mut metal = "-".to_string();
            for line in txt.lines() {
                let trimmed = line.trim();
                if let Some(v) = trimmed.strip_prefix("Chipset Model:") {
                    if !model.is_empty() {
                        out.push(GpuInfo {
                            model: model.clone(),
                            detail: format!(
                                "{}: {} │ {}: {} │ Metal: {}",
                                tr("Cores", "코어"),
                                cores,
                                tr("Memory", "메모리"),
                                vram,
                                metal
                            ),
                            util_pct: None,
                        });
                    }
                    model = v.trim().to_string();
                    cores = "-".to_string();
                    vram = "Unified".to_string();
                    metal = "-".to_string();
                } else if let Some(v) = trimmed.strip_prefix("Total Number of Cores:") {
                    cores = v.trim().to_string();
                } else if let Some(v) = trimmed.strip_prefix("VRAM") {
                    if let Some((_, val)) = v.split_once(':') {
                        vram = val.trim().to_string();
                    }
                } else if let Some(v) = trimmed.strip_prefix("Metal Support:") {
                    metal = v.trim().to_string();
                }
            }
            if !model.is_empty() {
                out.push(GpuInfo {
                    model,
                    detail: format!(
                        "{}: {} │ {}: {} │ Metal: {}",
                        tr("Cores", "코어"),
                        cores,
                        tr("Memory", "메모리"),
                        vram,
                        metal
                    ),
                    util_pct: None,
                });
            }
        }
        return out;
    }

    if let Some(nv) = run_cmd(
        "nvidia-smi",
        &[
            "--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu",
            "--format=csv,noheader,nounits",
        ],
    ) {
        for line in nv.lines() {
            let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
            if cols.len() >= 5 {
                let util = cols[1].parse::<u8>().ok();
                out.push(GpuInfo {
                    model: cols[0].to_string(),
                    detail: format!(
                        "VRAM: {}/{} MiB │ {}: {}°C",
                        cols[2],
                        cols[3],
                        tr("Temp", "온도"),
                        cols[4]
                    ),
                    util_pct: util,
                });
            }
        }
    }

    let has_nvidia = !out.is_empty();
    let drm_gpus = detect_linux_drm_gpus(has_nvidia);
    out.extend(drm_gpus);

    if out.is_empty() {
        if let Some(lspci_out) = run_cmd("lspci", &[]) {
            for line in lspci_out.lines() {
                if let Some(model) = parse_lspci_gpu_line(line) {
                    out.push(GpuInfo {
                        model,
                        detail: "PCI Display".to_string(),
                        util_pct: None,
                    });
                }
            }
        }
    }
    out
}

fn parse_lspci_gpu_line(line: &str) -> Option<String> {
    let lower = line.to_lowercase();
    if !(lower.contains("vga compatible controller")
        || lower.contains("3d controller")
        || lower.contains("display controller"))
    {
        return None;
    }
    // Format: "65:00.0 VGA compatible controller: Advanced Micro Devices, Inc. [AMD/ATI] Phoenix1 (rev c3)"
    let (_, desc) = line.split_once(": ")?;
    let trimmed = desc.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip trailing "(rev XX)" if present
    let clean = match trimmed.rfind(" (rev ") {
        Some(idx) if trimmed.ends_with(')') => trimmed[..idx].trim(),
        _ => trimmed,
    };
    Some(clean.to_string())
}

fn read_trimmed_u64(path: &std::path::Path) -> Option<u64> {
    std::fs::read_to_string(path)
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
}

fn read_drm_temp_c(dev_dir: &std::path::Path) -> Option<u64> {
    let hwmon_dir = dev_dir.join("hwmon");
    let entries = std::fs::read_dir(hwmon_dir).ok()?;
    for entry in entries.flatten() {
        if let Some(millideg) = read_trimmed_u64(&entry.path().join("temp1_input")) {
            return Some(millideg / 1000);
        }
    }
    None
}

fn detect_linux_drm_gpus(skip_nvidia: bool) -> Vec<GpuInfo> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return out;
    };
    let mut card_dirs: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                return false;
            };
            name.starts_with("card")
                && !name.contains('-')
                && name[4..].chars().all(|c| c.is_ascii_digit())
        })
        .collect();
    card_dirs.sort();

    for card in card_dirs {
        let dev_dir = card.join("device");
        if !dev_dir.exists() {
            continue;
        }
        let uevent = std::fs::read_to_string(dev_dir.join("uevent")).unwrap_or_default();
        let mut driver = String::new();
        let mut pci_slot = String::new();
        for line in uevent.lines() {
            if let Some(v) = line.strip_prefix("DRIVER=") {
                driver = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("PCI_SLOT_NAME=") {
                pci_slot = v.trim().to_string();
            }
        }
        if skip_nvidia && driver == "nvidia" {
            continue;
        }

        let model = if !pci_slot.is_empty() {
            run_cmd("lspci", &["-s", &pci_slot])
                .and_then(|s| s.lines().next().and_then(parse_lspci_gpu_line))
                .unwrap_or_else(|| {
                    if driver.is_empty() {
                        pci_slot.clone()
                    } else {
                        format!("GPU ({})", driver)
                    }
                })
        } else if !driver.is_empty() {
            format!("GPU ({})", driver)
        } else {
            continue;
        };

        let util_pct =
            read_trimmed_u64(&dev_dir.join("gpu_busy_percent")).map(|v| v.min(100) as u8);
        let vram_used = read_trimmed_u64(&dev_dir.join("mem_info_vram_used"));
        let vram_total = read_trimmed_u64(&dev_dir.join("mem_info_vram_total"));
        let temp_c = read_drm_temp_c(&dev_dir);

        let mut parts = Vec::new();
        if let (Some(u), Some(t)) = (vram_used, vram_total) {
            if t > 0 {
                parts.push(format!(
                    "VRAM: {}/{} MiB",
                    u / (1024 * 1024),
                    t / (1024 * 1024)
                ));
            }
        }
        if let Some(t) = temp_c {
            parts.push(format!("{}: {}°C", tr("Temp", "온도"), t));
        }
        if parts.is_empty() && !driver.is_empty() {
            parts.push(format!("{}: {}", tr("Driver", "드라이버"), driver));
        }

        out.push(GpuInfo {
            model,
            detail: parts.join(" │ "),
            util_pct,
        });
    }
    out
}

fn detect_net_ifaces() -> Vec<NetIfaceRow> {
    let mut out = Vec::new();
    if is_macos() {
        for iface in ["en0", "en1", "en2", "bridge0"] {
            if let Some(ip) = run_cmd("ipconfig", &["getifaddr", iface]) {
                let ip = ip.trim().to_string();
                if !ip.is_empty() {
                    out.push(NetIfaceRow {
                        name: iface.to_string(),
                        state: "UP".to_string(),
                        ip,
                    });
                }
            }
        }
    } else if let Some(txt) = run_cmd("ip", &["-br", "-4", "addr", "show", "scope", "global"]) {
        for line in txt.lines().take(3) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 2 {
                out.push(NetIfaceRow {
                    name: cols[0].to_string(),
                    state: cols[1].to_string(),
                    ip: cols.get(2).copied().unwrap_or("-").to_string(),
                });
            }
        }
    }
    out
}

/// `lsm-rs cpu` 및 `[c]` 키에서 공용으로 사용하는 CPU/가상화/취약점 상세 리포트 문자열 생성
pub fn build_cpu_detail_report() -> String {
    if is_macos() {
        let mut s = String::new();
        s.push_str(tr(
            "━━ macOS CPU Architecture, Hypervisor & Hardware Features ━━\n\n",
            "━━ macOS CPU 아키텍처, 가상화(Hypervisor) 및 하드웨어 특성 리포트 ━━\n\n",
        ));
        s.push_str(tr(
            "[1. CPU Model, Cores & Cache (sysctl)]\n",
            "[1. CPU 모델, 코어 및 캐시 정보 (sysctl)]\n",
        ));
        if let Some(out) = run_cmd(
            "sysctl",
            &[
                "hw.model",
                "machdep.cpu.brand_string",
                "hw.ncpu",
                "hw.physicalcpu",
                "hw.logicalcpu",
                "hw.l1icachesize",
                "hw.l1dcachesize",
                "hw.l2cachesize",
                "hw.l3cachesize",
            ],
        ) {
            for line in out.lines() {
                s.push_str(&format!("  {}\n", line));
            }
        }
        s.push_str(tr(
            "\n[2. Hardware Virtualization (Hypervisor.framework / VT-x)]\n",
            "\n[2. 하드웨어 가상화 (Hypervisor.framework / VT-x)]\n",
        ));
        let hv = run_cmd("sysctl", &["-n", "kern.hv_support"])
            .map(|v| v.trim().to_string())
            .unwrap_or_else(|| "0".to_string());
        s.push_str(&format!(
            "  kern.hv_support : {} {}\n",
            hv,
            tr("(1=supported)", "(1=가상화 지원)")
        ));
        if let Some(feats) = run_shell("sysctl -a 2>/dev/null | grep -E '^(machdep\\.cpu\\.features|machdep\\.cpu\\.leaf7_features|hw\\.optional\\.arm)' | head -n 30") {
            for line in feats.lines() {
                s.push_str(&format!("  {}\n", line));
            }
        }
        return s;
    }

    let mut s = String::new();
    s.push_str(tr(
        "━━ CPU Architecture, Virtualization (VT-x/AMD-V/KVM) & Features ━━\n\n",
        "━━ CPU 아키텍처, 가상화(VT-x/AMD-V/KVM) 및 명령어 특성 상세 리포트 ━━\n\n",
    ));
    s.push_str(tr(
        "[1. Architecture, Topology & Cache]\n",
        "[1. 기본 아키텍처, 토폴로지 및 캐시]\n",
    ));
    if let Some(lscpu) = run_shell("LC_ALL=C lscpu 2>/dev/null | grep -E '^(Architecture|CPU op-mode|Vendor ID|Model name|CPU\\(s\\)|Thread|Core|Socket|NUMA|Virtualization|L1|L2|L3)'") {
        for line in lscpu.lines() {
            s.push_str(&format!("  {}\n", line));
        }
    }

    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let flags_line = cpuinfo
        .lines()
        .find(|l| l.starts_with("flags"))
        .and_then(|l| l.split_once(':'))
        .map(|(_, v)| format!(" {} ", v))
        .unwrap_or_default();
    let has_flag = |f: &str| flags_line.contains(&format!(" {} ", f));

    s.push_str(tr(
        "\n[2. Hardware Virtualization & Hypervisor]\n",
        "\n[2. 하드웨어 가상화 및 하이퍼바이저]\n",
    ));
    s.push_str(&format!(
        "  • Intel VT-x (vmx) : {}\n",
        if has_flag("vmx") {
            tr("Supported", "지원")
        } else {
            tr("Not supported", "미지원")
        }
    ));
    s.push_str(&format!(
        "  • AMD-V (svm)      : {}\n",
        if has_flag("svm") {
            tr("Supported", "지원")
        } else {
            tr("Not supported", "미지원")
        }
    ));
    s.push_str(&format!(
        "  • /dev/kvm         : {}\n",
        if std::path::Path::new("/dev/kvm").exists() {
            tr("Active", "활성화됨")
        } else {
            tr("Inactive", "비활성")
        }
    ));

    s.push_str(tr(
        "\n[3. Compute / Security CPU Flags]\n",
        "\n[3. 연산/보안 CPU Flags]\n",
    ));
    for f in [
        "aes", "rdrand", "avx", "avx2", "fma", "avx512f", "nx", "smep", "smap",
    ] {
        s.push_str(&format!(
            "  • {:<10} : {}\n",
            f,
            if has_flag(f) { "✔" } else { "✖" }
        ));
    }

    s.push_str(tr(
        "\n[4. CPU Security Vulnerability Mitigations]\n",
        "\n[4. CPU 보안 취약점 커널 완화 현황]\n",
    ));
    if let Ok(entries) = std::fs::read_dir("/sys/devices/system/cpu/vulnerabilities") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let val = std::fs::read_to_string(e.path()).unwrap_or_default();
            s.push_str(&format!("  • {:<26} : {}\n", name, val.trim()));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::parse_lspci_gpu_line;

    #[test]
    fn test_parse_lspci_gpu_line() {
        assert_eq!(
            parse_lspci_gpu_line(
                "65:00.0 VGA compatible controller: Advanced Micro Devices, Inc. [AMD/ATI] Phoenix1 (rev c3)"
            ),
            Some("Advanced Micro Devices, Inc. [AMD/ATI] Phoenix1".to_string())
        );
        assert_eq!(
            parse_lspci_gpu_line("01:00.0 3D controller: NVIDIA Corporation AD107M [GeForce RTX 4060 Max-Q / Mobile] (rev a1)"),
            Some("NVIDIA Corporation AD107M [GeForce RTX 4060 Max-Q / Mobile]".to_string())
        );
        assert_eq!(
            parse_lspci_gpu_line(
                "00:14.0 SMBus: Advanced Micro Devices, Inc. [AMD] FCH SMBus Controller (rev 71)"
            ),
            None
        );
    }
}
