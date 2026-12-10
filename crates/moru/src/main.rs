#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    macos::run()
}

#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    eprintln!("Moru 데스크톱 앱은 macOS에서 실행할 수 있습니다.");
    std::process::ExitCode::FAILURE
}
