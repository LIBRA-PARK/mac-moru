//! Every piece of UI text the app shows, in each supported language.
use std::io;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Language {
    Korean,
    English,
}

pub(super) struct Strings {
    pub quit: &'static str,
    pub file_menu: &'static str,
    pub edit_menu: &'static str,
    pub open_file: &'static str,
    pub close_window: &'static str,
    pub copy: &'static str,
    pub select_all: &'static str,
    pub settings_menu: &'static str,
    pub mode_preview: &'static str,
    pub mode_text: &'static str,
    pub mode_hex: &'static str,
    pub previous: &'static str,
    pub next: &'static str,
    pub page_hint: &'static str,
    pub choose_file: &'static str,
    pub empty_file: &'static str,
    pub markdown: &'static str,
    pub hex_page: &'static str,
    pub cannot_open_page: &'static str,
    pub ok: &'static str,
    pub local_path_required: &'static str,
    pub page_starts_at_one: &'static str,
    pub regular_file_required: &'static str,
    pub page_out_of_range: &'static str,
    pub general: &'static str,
    pub language: &'static str,
    pub theme: &'static str,
    pub markdown_start: &'static str,
    pub font_size: &'static str,
    pub remote_images: &'static str,
    pub follow_system: &'static str,
    pub theme_system: &'static str,
    pub light: &'static str,
    pub dark: &'static str,
    pub restart_note: &'static str,
    pub binary: &'static str,
    pub cut: &'static str,
    pub paste: &'static str,
    pub undo: &'static str,
    pub terminal: &'static str,
    pub terminal_default: &'static str,
    pub bytes: fn(u64) -> String,
    pub cannot_open: fn(&str) -> String,
    pub page_range: fn(u64) -> String,
}

pub(super) static KOREAN: Strings = Strings {
    quit: "Moru 종료",
    file_menu: "파일",
    edit_menu: "편집",
    open_file: "파일 열기…",
    close_window: "창 닫기",
    copy: "복사",
    select_all: "모두 선택",
    settings_menu: "설정…",
    mode_preview: "미리보기",
    mode_text: "텍스트",
    mode_hex: "16진수",
    previous: "이전",
    next: "다음",
    page_hint: "페이지 번호를 입력한 뒤 Return을 누르세요.",
    choose_file: "읽을 파일을 선택하세요",
    empty_file: "빈 파일",
    markdown: "마크다운",
    hex_page: "이 페이지는 16진수로 표시합니다",
    cannot_open_page: "페이지를 열 수 없습니다",
    ok: "확인",
    local_path_required: "로컬 파일 경로가 필요합니다.",
    page_starts_at_one: "페이지 번호는 1부터 시작합니다.",
    regular_file_required: "일반 파일을 선택하세요.",
    page_out_of_range: "페이지 범위를 벗어났습니다.",
    general: "일반",
    language: "언어",
    theme: "테마",
    markdown_start: "마크다운 파일 처음 보기",
    font_size: "글꼴 크기",
    remote_images: "원격 이미지 불러오기 (https)",
    follow_system: "시스템 설정 따르기",
    theme_system: "시스템",
    light: "라이트",
    dark: "다크",
    restart_note: "Moru를 다시 실행하면 적용됩니다.",
    binary: "바이너리",
    cut: "오려두기",
    paste: "붙여넣기",
    undo: "실행 취소",
    terminal: "터미널",
    terminal_default: "시스템 기본값",
    bytes: |n| format!("{}바이트", grouped(n)),
    cannot_open: |name| format!("‘{name}’ 파일을 열 수 없습니다"),
    page_range: |n| format!("1에서 {n} 사이의 페이지 번호를 입력하세요."),
};

pub(super) static ENGLISH: Strings = Strings {
    quit: "Quit Moru",
    file_menu: "File",
    edit_menu: "Edit",
    open_file: "Open…",
    close_window: "Close Window",
    copy: "Copy",
    select_all: "Select All",
    settings_menu: "Settings…",
    mode_preview: "Preview",
    mode_text: "Text",
    mode_hex: "Hex",
    previous: "Previous",
    next: "Next",
    page_hint: "Enter a page number and press Return.",
    choose_file: "Choose a file to read",
    empty_file: "Empty file",
    markdown: "Markdown",
    hex_page: "This page is shown in hex",
    cannot_open_page: "Can’t open the page",
    ok: "OK",
    local_path_required: "A local file path is required.",
    page_starts_at_one: "Page numbers start at 1.",
    regular_file_required: "Choose a regular file.",
    page_out_of_range: "The page is out of range.",
    general: "General",
    language: "Language",
    theme: "Appearance",
    markdown_start: "Open Markdown files in",
    font_size: "Font size",
    remote_images: "Load remote images (https)",
    follow_system: "Use system setting",
    theme_system: "System",
    light: "Light",
    dark: "Dark",
    restart_note: "Restart Moru to apply.",
    binary: "Binary",
    cut: "Cut",
    paste: "Paste",
    undo: "Undo",
    terminal: "Terminal app",
    terminal_default: "System default",
    bytes: |n| format!("{} bytes", grouped(n)),
    cannot_open: |name| format!("Can’t open “{name}”"),
    page_range: |n| format!("Enter a page number from 1 to {n}."),
};

static LANGUAGE: OnceLock<Language> = OnceLock::new();

/// Fixes the UI language for this run; later calls are ignored.
pub(super) fn set_language(language: Language) {
    let _ = LANGUAGE.set(language);
}

pub(super) fn language() -> Language {
    LANGUAGE.get().copied().unwrap_or(Language::Korean)
}

pub(super) fn strings() -> &'static Strings {
    match language() {
        Language::Korean => &KOREAN,
        Language::English => &ENGLISH,
    }
}

/// Error text for an alert, translating messages written in Korean by `moru-reader`.
pub(super) fn error_text(err: &io::Error) -> String {
    error_text_in(err, strings())
}

fn error_text_in(err: &io::Error, s: &Strings) -> String {
    let text = err.to_string();
    let k = &KOREAN;
    let pairs = [
        (k.regular_file_required, s.regular_file_required),
        (k.page_out_of_range, s.page_out_of_range),
        (k.local_path_required, s.local_path_required),
        (k.page_starts_at_one, s.page_starts_at_one),
    ];
    pairs
        .iter()
        .find(|(korean, _)| *korean == text)
        .map_or(text, |(_, translated)| (*translated).to_owned())
}

/// Thousands separators, which read the same in Korean and English.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_values_in_each_language() {
        assert_eq!((KOREAN.bytes)(5), "5바이트");
        assert_eq!((ENGLISH.bytes)(5), "5 bytes");
        assert_eq!((KOREAN.bytes)(25_893), "25,893바이트");
        assert_eq!((ENGLISH.bytes)(1_234_567), "1,234,567 bytes");
        assert!((ENGLISH.cannot_open)("a.md").contains("a.md"));
    }

    #[test]
    fn translates_reader_errors() {
        let err = std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "페이지 범위를 벗어났습니다.",
        );
        assert_eq!(error_text_in(&err, &KOREAN), "페이지 범위를 벗어났습니다.");
        assert!(!error_text_in(&err, &ENGLISH)
            .chars()
            .any(|c| ('가'..='힣').contains(&c)));
        let other = std::io::Error::other("disk");
        assert_eq!(error_text_in(&other, &ENGLISH), "disk");
    }
}
