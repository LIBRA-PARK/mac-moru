//! ssh가 `SSH_ASKPASS`로 이 실행 파일을 부를 때의 동작. 창을 띄우지 않고 답만 출력합니다.
use super::ssh::{self, Prompt};
use super::ssh_store;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Command, ExitCode};

pub(super) fn run(id: &str, prompt: &str) -> ExitCode {
    match answer(id, prompt) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("Moru: {message}");
            ExitCode::FAILURE
        }
    }
}

fn answer(id: &str, prompt: &str) -> Result<(), String> {
    let kind = std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default();
    let batch = std::env::var_os(ssh::ASKPASS_BATCH).is_some();
    // "none"은 보안 키 터치 안내처럼 답이 필요 없는 알림입니다.
    if kind == "none" {
        if batch {
            return Ok(());
        }
        return terminal()
            .and_then(|mut tty| writeln!(tty, "{prompt}"))
            .map_err(|e| e.to_string());
    }
    let host = ssh_store::load()
        .into_iter()
        .find(|h| h.id == id)
        .ok_or("저장된 접속 정보를 찾을 수 없습니다.")?;
    let home = std::env::var("HOME").unwrap_or_default();
    let (user, address) = resolve(&host, &home)?;
    let class = if kind == "confirm" {
        Prompt::Ask { echo: true }
    } else {
        ssh::classify(prompt, &host, &home, &user, &address)
    };
    let reply = match class {
        Prompt::Secret => ssh_store::secret(id)?,
        Prompt::Ask { .. } if batch => {
            return Err("터미널로 먼저 접속해 확인해야 합니다.".to_owned())
        }
        Prompt::Ask { echo } => ask(prompt, echo).map_err(|e| e.to_string())?,
    };
    let mut out = io::stdout();
    out.write_all(&reply)
        .and_then(|()| out.write_all(b"\n"))
        .map_err(|e| e.to_string())
}

/// 별칭과 `~/.ssh/config`를 적용한 실제 사용자와 호스트 이름.
fn resolve(host: &ssh::Host, home: &str) -> Result<(String, String), String> {
    // `output`은 표준 오류도 모으므로 `ssh -G`의 경고가 터미널에 새지 않습니다.
    let output = Command::new("/usr/bin/ssh")
        .arg("-G")
        .args(ssh::arguments(host, home))
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout);
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(' '))
            .map(str::to_owned)
    };
    value("user")
        .zip(value("hostname"))
        .ok_or_else(|| "ssh 설정을 읽을 수 없습니다.".to_owned())
}

fn terminal() -> io::Result<File> {
    OpenOptions::new().read(true).write(true).open("/dev/tty")
}

fn ask(prompt: &str, echo: bool) -> io::Result<Vec<u8>> {
    let mut tty = terminal()?;
    write!(tty, "{prompt}")?;
    tty.flush()?;
    let set_echo = |flag: &str| -> io::Result<()> {
        Command::new("/bin/stty")
            .arg(flag)
            .stdin(tty.try_clone()?)
            .status()
            .map(drop)
    };
    if !echo {
        set_echo("-echo")?;
    }
    let mut line = String::new();
    let read = BufReader::new(&tty).read_line(&mut line);
    if !echo {
        set_echo("echo")?;
        writeln!(&tty)?;
    }
    read?;
    Ok(line.trim_end_matches(['\r', '\n']).as_bytes().to_vec())
}
