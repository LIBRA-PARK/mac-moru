#![cfg(target_os = "macos")]

#[path = "../src/macos/pty.rs"]
mod pty;

use pty::{Output, Pty};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// 끝날 때까지 읽은 출력.
fn collect(pty: &Pty) -> String {
    let started = Instant::now();
    let mut bytes = Vec::new();
    while started.elapsed() < Duration::from_secs(10) {
        match pty.try_read() {
            Some(Output::Data(data)) => bytes.extend(data),
            Some(Output::Closed) => return String::from_utf8_lossy(&bytes).into_owned(),
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    panic!("프로그램이 끝나지 않았습니다: {bytes:?}");
}

fn shell(script: &str) -> Command {
    let mut command = Pty::command(Path::new(env!("CARGO_BIN_EXE_moru")), "/bin/sh");
    command.args(["-c", script]);
    command
}

#[test]
fn runs_on_a_controlling_terminal_with_the_given_size() {
    let pty = Pty::spawn(shell("stty size < /dev/tty"), 100, 30).unwrap();
    assert_eq!(collect(&pty).trim(), "30 100");
}

#[test]
fn passes_input_and_new_size() {
    let pty = Pty::spawn(shell("read -r line; stty size; echo \"got $line\""), 80, 24).unwrap();
    pty.resize(90, 20);
    pty.write("한글\r".as_bytes().to_vec());
    let output = collect(&pty);
    assert!(output.contains("20 90"), "{output}");
    assert!(output.contains("got 한글"), "{output}");
}

#[test]
fn launches_from_a_multithreaded_parent_without_fork() {
    extern "C" fn reject_fork_in_child() {
        unsafe { libc::_exit(125) }
    }
    // 이 테스트 프로세스에서 fork 경로를 다시 쓰면 셸 실행 전에 즉시 실패합니다.
    assert_eq!(
        unsafe { libc::pthread_atfork(None, None, Some(reject_fork_in_child)) },
        0
    );
    let mut command = shell(r#"printf '%s\n' "$PWD" "$TERM_PROGRAM" "$1" >&2"#);
    command
        .current_dir("/")
        .env("TERM_PROGRAM", "Moru")
        .args(["sh", "한 글"]);
    let pty = Pty::spawn(command, 80, 24).unwrap();
    assert_eq!(
        collect(&pty).lines().collect::<Vec<_>>(),
        ["/", "Moru", "한 글"]
    );
}

#[test]
fn reports_shell_exec_errors_to_the_caller() {
    let command = Pty::command(Path::new(env!("CARGO_BIN_EXE_moru")), "/no-such-moru-shell");
    let error = Pty::spawn(command, 80, 24).err().expect("셸 실행 실패");
    assert_eq!(error.raw_os_error(), Some(libc::ENOENT));
}
