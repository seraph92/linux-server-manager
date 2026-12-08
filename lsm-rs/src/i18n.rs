// 다국어(영문 기본 / 한국어 전환) 및 영구 설정(~/.config/lsm-rs/config) 관리 모듈
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};

/// 지원 언어 (기본값: 영문 En)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En = 0,
    Ko = 1,
}

impl Default for Lang {
    fn default() -> Self {
        Lang::En
    }
}

impl Lang {
    pub fn from_str_code(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "en" | "english" => Some(Lang::En),
            "ko" | "kr" | "korean" => Some(Lang::Ko),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ko => "ko",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Lang::En => "English (Default)",
            Lang::Ko => "한국어 (Korean)",
        }
    }
}

static CURRENT_LANG: AtomicU8 = AtomicU8::new(0);

/// 현재 활성 언어 반환 (기본값: English)
pub fn current_lang() -> Lang {
    match CURRENT_LANG.load(Ordering::Relaxed) {
        1 => Lang::Ko,
        _ => Lang::En,
    }
}

/// 런타임 활성 언어 변경
pub fn set_current_lang(lang: Lang) {
    CURRENT_LANG.store(lang as u8, Ordering::Relaxed);
}

/// 현재 언어가 한국어인지 여부
pub fn is_ko() -> bool {
    current_lang() == Lang::Ko
}

/// 현재 언어에 따라 영문/한글 정적 문자열 선택
pub fn tr(en: &'static str, ko: &'static str) -> &'static str {
    if is_ko() {
        ko
    } else {
        en
    }
}

/// 설정 파일 경로 반환 (`~/.config/lsm-rs/config`)
pub fn config_file_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/lsm-rs/config"))
}

/// 설정 파일에서 언어 로드 (파일 없거나 잘못된 경우 기본값 En)
pub fn load_lang_from_config() -> Lang {
    let Some(path) = config_file_path() else {
        return Lang::En;
    };
    parse_lang_config_str(&std::fs::read_to_string(path).unwrap_or_default())
}

/// 설정 문자열 파싱
pub fn parse_lang_config_str(content: &str) -> Lang {
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == "lang" {
                if let Some(l) = Lang::from_str_code(v) {
                    return l;
                }
            }
        }
    }
    Lang::En
}

/// 현재 언어 설정을 `~/.config/lsm-rs/config`에 영구 저장
pub fn save_lang_to_config(lang: Lang) -> std::io::Result<()> {
    let Some(path) = config_file_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, format!("lang={}\n", lang.code()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lang_defaults_and_parsing() {
        assert_eq!(Lang::default(), Lang::En);
        assert_eq!(parse_lang_config_str(""), Lang::En);
        assert_eq!(parse_lang_config_str("lang=ko\n"), Lang::Ko);
        assert_eq!(parse_lang_config_str("lang=en\n"), Lang::En);
    }

    #[test]
    fn test_runtime_tr_switch() {
        let prev = current_lang();
        set_current_lang(Lang::En);
        assert_eq!(tr("Overview", "요약"), "Overview");
        set_current_lang(Lang::Ko);
        assert_eq!(tr("Overview", "요약"), "요약");
        set_current_lang(prev);
    }
}
