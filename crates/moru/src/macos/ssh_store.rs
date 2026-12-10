//! 접속 정보는 사용자 기본값에, 비밀번호와 키 암호는 macOS 키체인에 보관합니다.
use super::ssh::{self, Host};
use objc2_foundation::{NSString, NSUserDefaults};
use security_framework::passwords;

const HOSTS: &str = "sshHosts";
const TERMINAL: &str = "sshTerminal";
const SERVICE: &str = "app.moru.viewer.ssh";
/// 키체인에 항목이 없을 때의 오류 코드(errSecItemNotFound).
const NOT_FOUND: i32 = -25300;

fn text(key: &str) -> Option<String> {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(key))
        .map(|s| s.to_string())
}

fn set_text(key: &str, value: &str) {
    let defaults = NSUserDefaults::standardUserDefaults();
    // NSString은 NSUserDefaults가 요구하는 property list 객체입니다.
    unsafe {
        defaults.setObject_forKey(Some(&NSString::from_str(value)), &NSString::from_str(key))
    };
}

pub(super) fn load() -> Vec<Host> {
    ssh::decode(&text(HOSTS).unwrap_or_default())
}

pub(super) fn save(hosts: &[Host]) {
    set_text(HOSTS, &ssh::encode(hosts));
}

/// 선택한 터미널의 번들 식별자. 비어 있으면 시스템 기본값입니다.
pub(super) fn terminal() -> String {
    text(TERMINAL).unwrap_or_default()
}

pub(super) fn set_terminal(bundle_id: &str) {
    set_text(TERMINAL, bundle_id);
}

pub(super) fn secret(id: &str) -> Result<Vec<u8>, String> {
    passwords::get_generic_password(SERVICE, id).map_err(|e| e.to_string())
}

pub(super) fn set_secret(id: &str, secret: &str) -> Result<(), String> {
    passwords::set_generic_password(SERVICE, id, secret.as_bytes()).map_err(|e| e.to_string())
}

pub(super) fn delete_secret(id: &str) -> Result<(), String> {
    match passwords::delete_generic_password(SERVICE, id) {
        Err(e) if e.code() != NOT_FOUND => Err(e.to_string()),
        _ => Ok(()),
    }
}
