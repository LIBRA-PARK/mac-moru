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
    pub cancel: &'static str,
    pub save: &'static str,
    pub delete: &'static str,
    pub cut: &'static str,
    pub paste: &'static str,
    pub undo: &'static str,
    pub ssh_menu: &'static str,
    pub ssh_title: &'static str,
    pub ssh_search: &'static str,
    pub ssh_name: &'static str,
    pub ssh_add: &'static str,
    pub ssh_edit: &'static str,
    pub ssh_connect: &'static str,
    pub ssh_add_title: &'static str,
    pub ssh_edit_title: &'static str,
    pub ssh_host: &'static str,
    pub ssh_port: &'static str,
    pub ssh_user: &'static str,
    pub ssh_key: &'static str,
    pub ssh_choose_key: &'static str,
    pub ssh_optional: &'static str,
    pub ssh_secret_keep: &'static str,
    pub ssh_forget_secret: &'static str,
    pub ssh_delete_message: &'static str,
    pub ssh_invalid_address: &'static str,
    pub ssh_invalid_user: &'static str,
    pub ssh_invalid_port: &'static str,
    pub ssh_invalid_text: &'static str,
    pub ssh_keychain_error: &'static str,
    pub ssh_cannot_launch: &'static str,
    pub ssh_failed: &'static str,
    pub terminal: &'static str,
    pub terminal_default: &'static str,
    pub ssh_delete_hint: &'static str,
    pub ssh_empty: &'static str,
    pub ssh_no_match: &'static str,
    pub ssh_server: &'static str,
    pub ssh_auth: &'static str,
    pub ssh_password: &'static str,
    pub ssh_passphrase: &'static str,
    pub ssh_keychain_note: &'static str,
    pub ssh_key_required: &'static str,
    pub ssh_expand: &'static str,
    pub ssh_collapse: &'static str,
    pub ssh_saved: &'static str,
    pub ssh_not_saved: &'static str,
    pub ssh_files: &'static str,
    pub ssh_files_hint: &'static str,
    pub files_up: &'static str,
    pub files_refresh: &'static str,
    pub files_upload: &'static str,
    pub files_new_folder: &'static str,
    pub files_download: &'static str,
    pub files_rename: &'static str,
    pub files_delete: &'static str,
    pub files_open: &'static str,
    pub files_loading: &'static str,
    pub files_working: &'static str,
    pub files_fetching: &'static str,
    pub files_empty: &'static str,
    pub files_cannot_list: &'static str,
    pub files_hint: &'static str,
    pub files_failed: &'static str,
    pub files_special: &'static str,
    pub files_bad_name: &'static str,
    pub files_delete_file: &'static str,
    pub files_delete_folder: &'static str,
    pub files_replace_title: &'static str,
    pub files_replace: &'static str,
    pub files_title: fn(&str) -> String,
    pub files_delete_title: fn(&str) -> String,
    pub files_large_title: fn(&str) -> String,
    pub files_exists: fn(&str) -> String,
    pub ssh_delete_title: fn(&str) -> String,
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
    cancel: "취소",
    save: "저장",
    delete: "삭제",
    cut: "오려두기",
    paste: "붙여넣기",
    undo: "실행 취소",
    ssh_menu: "SSH 접속…",
    ssh_title: "SSH 접속",
    ssh_search: "이름이나 주소로 검색",
    ssh_name: "이름",
    ssh_add: "추가 (⌘N)",
    ssh_edit: "편집 (⌘E)",
    ssh_connect: "접속",
    ssh_add_title: "새 접속 추가",
    ssh_edit_title: "접속 편집",
    ssh_host: "호스트",
    ssh_port: "포트",
    ssh_user: "사용자",
    ssh_key: "키 파일",
    ssh_choose_key: "키 파일 선택",
    ssh_optional: "선택 사항",
    ssh_secret_keep: "저장됨 (바꿀 때만 입력)",
    ssh_forget_secret: "저장한 비밀번호 삭제",
    ssh_delete_message: "저장한 비밀번호도 함께 삭제합니다. 키 파일은 남습니다.",
    ssh_invalid_address: "호스트를 확인하세요. 공백과 @ 없이, -로 시작하지 않아야 합니다.",
    ssh_invalid_user: "사용자 이름에는 공백을 넣을 수 없고 -로 시작할 수 없습니다.",
    ssh_invalid_port: "포트는 1에서 65535 사이의 숫자입니다.",
    ssh_invalid_text: "이름과 키 경로에는 탭이나 줄바꿈을 넣을 수 없습니다.",
    ssh_keychain_error: "키체인을 사용할 수 없습니다",
    ssh_cannot_launch: "터미널을 열 수 없습니다",
    ssh_failed: "접속하지 못했습니다. Return을 누르면 닫습니다.",
    terminal: "터미널",
    terminal_default: "시스템 기본값",
    ssh_delete_hint: "삭제 (⌘⌫)",
    ssh_empty: "저장한 접속이 없습니다. ⌘N으로 추가하세요.",
    ssh_no_match: "검색 결과가 없습니다.",
    ssh_server: "서버",
    ssh_auth: "인증",
    ssh_password: "비밀번호",
    ssh_passphrase: "키 암호",
    ssh_keychain_note: "macOS 키체인에 저장합니다.",
    ssh_key_required: "키 파일을 선택하세요.",
    ssh_expand: "펼치기 (→)",
    ssh_collapse: "접기 (←)",
    ssh_saved: "저장됨",
    ssh_not_saved: "저장 안 함",
    ssh_files: "파일",
    ssh_files_hint: "터미널 없이 파일 보기 (⌘↩)",
    files_up: "상위 폴더 (⌘↑)",
    files_refresh: "새로 고침 (⌘R)",
    files_upload: "올리기 (⌘U)",
    files_new_folder: "새 폴더 (⌘N)",
    files_download: "내려받기 (⌘S)",
    files_rename: "이름 바꾸기 (⌘E)",
    files_delete: "삭제 (⌘⌫)",
    files_open: "열기",
    files_loading: "불러오는 중…",
    files_working: "처리 중…",
    files_fetching: "내려받는 중…",
    files_empty: "빈 폴더",
    files_cannot_list: "파일 목록을 읽을 수 없습니다",
    files_hint: "터미널로 먼저 접속하면 같은 연결로 파일을 볼 수 있습니다. SFTP를 지원하지 않는 서버일 수도 있습니다.",
    files_failed: "작업을 마치지 못했습니다",
    files_special: "이 항목은 열 수 없습니다.",
    files_bad_name: "이름에는 /나 제어 문자를 쓸 수 없고, . 이나 .. 일 수 없습니다.",
    files_delete_file: "서버에서 영구히 삭제하며 되돌릴 수 없습니다.",
    files_delete_folder: "서버에서 영구히 삭제합니다. 비어 있는 폴더만 삭제할 수 있습니다.",
    files_replace_title: "서버의 파일을 덮어쓸까요?",
    files_replace: "덮어쓰기",
    files_title: |name| format!("파일 — {name}"),
    files_delete_title: |name| format!("‘{name}’을(를) 삭제할까요?"),
    files_large_title: |name| format!("‘{name}’ 파일이 큽니다. 열까요?"),
    files_exists: |name| format!("‘{name}’은(는) 이미 있습니다."),
    ssh_delete_title: |name| format!("‘{name}’ 접속을 삭제할까요?"),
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
    cancel: "Cancel",
    save: "Save",
    delete: "Delete",
    cut: "Cut",
    paste: "Paste",
    undo: "Undo",
    ssh_menu: "SSH Connections…",
    ssh_title: "SSH Connections",
    ssh_search: "Search by name or address",
    ssh_name: "Name",
    ssh_add: "Add (⌘N)",
    ssh_edit: "Edit (⌘E)",
    ssh_connect: "Connect",
    ssh_add_title: "New Connection",
    ssh_edit_title: "Edit Connection",
    ssh_host: "Host",
    ssh_port: "Port",
    ssh_user: "User",
    ssh_key: "Key file",
    ssh_choose_key: "Choose key file",
    ssh_optional: "Optional",
    ssh_secret_keep: "Saved (type to replace)",
    ssh_forget_secret: "Remove saved password",
    ssh_delete_message: "The saved password is removed too. Key files are kept.",
    ssh_invalid_address: "Check the host: no spaces or @, and it can’t start with -.",
    ssh_invalid_user: "The user name can’t contain spaces or start with -.",
    ssh_invalid_port: "The port must be a number from 1 to 65535.",
    ssh_invalid_text: "Name and key path can’t contain tabs or line breaks.",
    ssh_keychain_error: "Can’t use the Keychain",
    ssh_cannot_launch: "Can’t open the terminal",
    ssh_failed: "Connection failed. Press Return to close.",
    terminal: "Terminal app",
    terminal_default: "System default",
    ssh_delete_hint: "Delete (⌘⌫)",
    ssh_empty: "No saved connections. Press ⌘N to add one.",
    ssh_no_match: "No matches.",
    ssh_server: "Server",
    ssh_auth: "Sign-in",
    ssh_password: "Password",
    ssh_passphrase: "Passphrase",
    ssh_keychain_note: "Stored in the macOS Keychain.",
    ssh_key_required: "Choose a key file.",
    ssh_expand: "Expand (→)",
    ssh_collapse: "Collapse (←)",
    ssh_saved: "Saved",
    ssh_not_saved: "Not saved",
    ssh_files: "Files",
    ssh_files_hint: "Browse files without a terminal (⌘↩)",
    files_up: "Parent folder (⌘↑)",
    files_refresh: "Refresh (⌘R)",
    files_upload: "Upload (⌘U)",
    files_new_folder: "New folder (⌘N)",
    files_download: "Download (⌘S)",
    files_rename: "Rename (⌘E)",
    files_delete: "Delete (⌘⌫)",
    files_open: "Open",
    files_loading: "Loading…",
    files_working: "Working…",
    files_fetching: "Downloading…",
    files_empty: "Empty folder",
    files_cannot_list: "Can’t list files",
    files_hint:
        "Connect in the terminal first to share that connection. The server may not support SFTP.",
    files_failed: "Couldn’t finish",
    files_special: "This item can’t be opened.",
    files_bad_name: "A name can’t contain / or control characters, or be . or ..",
    files_delete_file: "It is permanently deleted from the server.",
    files_delete_folder:
        "It is permanently deleted from the server. Only empty folders can be deleted.",
    files_replace_title: "Replace files on the server?",
    files_replace: "Replace",
    files_title: |name| format!("Files — {name}"),
    files_delete_title: |name| format!("Delete “{name}”?"),
    files_large_title: |name| format!("“{name}” is large. Open it?"),
    files_exists: |name| format!("“{name}” already exists."),
    ssh_delete_title: |name| format!("Delete “{name}”?"),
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
