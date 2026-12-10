//! `/usr/bin/sftp` 배치 모드로 원격 파일을 다룹니다. AppKit에 의존하지 않습니다.
use super::ssh::{self, Host};
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Folder,
    File,
    Link,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Entry {
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    /// sftp가 보여 준 그대로의 수정 시각(예: `Jan  2  2020`).
    pub modified: String,
    pub permissions: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Listing {
    /// 서버가 알려 준 현재 폴더의 절대 경로.
    pub path: String,
    pub entries: Vec<Entry>,
}

/// `ls -lan`의 한 줄. `권한 링크수 사용자 그룹 크기 월 일 시각 이름`.
fn parse_entry(line: &str) -> Option<Entry> {
    let mut rest = line;
    let mut fields = [""; 8];
    for field in &mut fields {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace)?;
        (*field, rest) = rest.split_at(end);
    }
    // 이름 앞의 공백은 이름의 일부이므로 구분 공백 하나만 뺍니다.
    let name = rest.strip_prefix(' ')?;
    let [permissions, _, _, _, size, month, day, time] = fields;
    let kind = match permissions.chars().next()? {
        'd' => Kind::Folder,
        '-' => Kind::File,
        'l' => Kind::Link,
        'b' | 'c' | 'p' | 's' => Kind::Other,
        _ => return None,
    };
    if name == "." || name == ".." || name.is_empty() || name.contains('/') {
        return None;
    }
    Some(Entry {
        name: name.to_owned(),
        kind,
        size: size.parse().ok()?,
        modified: format!("{month} {day:>2} {time:>5}"),
        permissions: permissions.to_owned(),
    })
}

/// 배치 출력에서 현재 경로와 목록을 읽습니다. 폴더를 먼저, 이름 순으로 정렬합니다.
fn parse_listing(output: &str) -> Option<Listing> {
    let path = output
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("Remote working directory: "))?
        .to_owned();
    let mut entries: Vec<_> = output
        .lines()
        .filter(|line| !line.starts_with("sftp> "))
        .filter_map(parse_entry)
        .collect();
    entries.sort_by_key(|e| (e.kind != Kind::Folder, e.name.to_lowercase()));
    Some(Listing { path, entries })
}

/// sftp 명령의 인자 하나. 따옴표 안의 와일드카드는 글자 그대로 처리됩니다.
pub(super) fn quote(text: &str) -> io::Result<String> {
    if text.contains(['\n', '\r']) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "줄바꿈이 있는 이름은 다룰 수 없습니다.",
        ));
    }
    Ok(format!(
        "\"{}\"",
        text.replace('\\', r"\\").replace('"', "\\\"")
    ))
}

pub(super) fn join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

pub(super) fn parent(path: &str) -> String {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some((head, _)) if !head.is_empty() => head.to_owned(),
        _ => "/".to_owned(),
    }
}

/// 새 이름으로 쓸 수 있는지. 경로 구분자나 상위 폴더 표기는 받지 않습니다.
pub(super) fn valid_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains('/') && !name.chars().any(char::is_control)
}

fn arguments(host: &Host, home: &str) -> Vec<String> {
    let option = |text: String| ["-o".to_owned(), text];
    // `-b`가 켜는 BatchMode보다 먼저 지정해야 저장한 비밀번호를 쓸 수 있습니다.
    // 저장한 값이 없으면 어디에서도 입력을 기다리지 않고 바로 실패합니다.
    let batch = if host.has_secret { "no" } else { "yes" };
    let mut args: Vec<String> = option(format!("BatchMode={batch}")).into();
    args.extend(["-q", "-b", "-"].map(str::to_owned));
    // 터미널이 열어 둔 연결이 있으면 함께 쓰고, 없으면 직접 접속합니다.
    args.extend(option("ControlMaster=no".to_owned()));
    args.extend(option(format!("ControlPath={}", ssh::control_path(home))));
    args.extend(option("ConnectTimeout=10".to_owned()));
    args.extend(option("ServerAliveInterval=15".to_owned()));
    args.extend(option("NumberOfPasswordPrompts=1".to_owned()));
    if let Some(port) = host.port {
        args.extend(["-P".to_owned(), port.to_string()]);
    }
    if !host.user.is_empty() {
        args.extend(option(format!("User={}", host.user)));
    }
    if !host.key_path.is_empty() {
        args.extend(["-i".to_owned(), ssh::expand_home(&host.key_path, home)]);
        args.extend(option("IdentitiesOnly=yes".to_owned()));
    }
    // IPv6 주소의 `:`가 원격 경로 구분자로 읽히지 않게 합니다.
    let destination = if host.address.contains(':') {
        format!("[{}]", host.address)
    } else {
        host.address.clone()
    };
    args.extend(["--".to_owned(), destination]);
    args
}

/// sftp는 오류 메시지에서 일부 바이트를 `\ooo`(8진수)로 바꿉니다. 한글 경로를 되돌립니다.
fn error_message(stderr: &[u8]) -> String {
    let mut bytes = Vec::with_capacity(stderr.len());
    let mut rest = stderr;
    while let Some((&first, tail)) = rest.split_first() {
        let escaped = (first == b'\\')
            .then(|| tail.get(..3))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        match escaped {
            Some(byte) => {
                bytes.push(byte);
                rest = &tail[3..];
            }
            None => {
                bytes.push(first);
                rest = tail;
            }
        }
    }
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// 저장한 비밀번호가 있으면 askpass로 전달합니다.
fn use_saved_secret(command: &mut Command, host: &Host) -> io::Result<()> {
    if host.has_secret {
        command
            .env("SSH_ASKPASS", std::env::current_exe()?)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env(ssh::ASKPASS_ID, &host.id)
            // 화면이 없으므로 저장한 값 말고는 답하지 않습니다.
            .env(ssh::ASKPASS_BATCH, "1");
    }
    Ok(())
}

/// 명령을 차례로 실행합니다. 하나라도 실패하면 sftp가 멈추고 오류 메시지를 돌려줍니다.
fn run(host: &Host, commands: &[String]) -> io::Result<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut command = Command::new("/usr/bin/sftp");
    command
        .args(arguments(host, &home))
        // 날짜 형식을 고정하고 한글 이름이 이스케이프되지 않게 합니다.
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    use_saved_secret(&mut command, host)?;
    let mut child = command.spawn()?;
    child
        .stdin
        .take()
        .expect("stdin은 파이프입니다")
        .write_all(format!("{}\n", commands.join("\n")).as_bytes())?;
    let output = child.wait_with_output()?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(io::Error::other(error_message(&output.stderr)))
}

/// `path`의 목록. 비어 있으면 접속 직후의 폴더입니다.
pub(super) fn list(host: &Host, path: &str) -> io::Result<Listing> {
    let mut commands = Vec::new();
    if !path.is_empty() {
        commands.push(format!("cd {}", quote(path)?));
    }
    commands.extend(["pwd".to_owned(), "ls -lan".to_owned()]);
    parse_listing(&run(host, &commands)?)
        .ok_or_else(|| io::Error::other("sftp 목록을 읽을 수 없습니다."))
}

pub(super) enum Change {
    Download {
        remote: String,
        local: String,
    },
    Upload {
        local: String,
        remote: String,
    },
    Rename {
        from: String,
        to: String,
    },
    RemoveFile(String),
    /// 비어 있는 폴더만 지웁니다.
    RemoveFolder(String),
    MakeFolder(String),
}

fn command_for(change: &Change) -> io::Result<String> {
    Ok(match change {
        // -R은 폴더도 통째로 내려받습니다.
        Change::Download { remote, local } => {
            format!("get -R {} {}", quote(remote)?, quote(local)?)
        }
        Change::Upload { local, remote } => format!("put {} {}", quote(local)?, quote(remote)?),
        Change::Rename { from, to } => format!("rename {} {}", quote(from)?, quote(to)?),
        Change::RemoveFile(path) => format!("rm {}", quote(path)?),
        Change::RemoveFolder(path) => format!("rmdir {}", quote(path)?),
        Change::MakeFolder(path) => format!("mkdir {}", quote(path)?),
    })
}

pub(super) fn apply(host: &Host, changes: &[Change]) -> io::Result<()> {
    let commands = changes
        .iter()
        .map(command_for)
        .collect::<io::Result<Vec<_>>>()?;
    run(host, &commands).map(drop)
}

/// 공유 연결에 `-O` 제어 명령을 보냅니다.
fn control(host: &Host, action: &str) -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    Command::new("/usr/bin/ssh")
        .args(["-O", action, "-o"])
        .arg(format!("ControlPath={}", ssh::control_path(&home)))
        .args(ssh::arguments(host, &home))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// 인증을 마친 공유 연결이 살아 있는지.
pub(super) fn is_connected(host: &Host) -> bool {
    control(host, "check")
}

/// 유지할 연결이 없으면 백그라운드에 만듭니다. 실패해도 sftp가 직접 접속하며 이유를 알려 줍니다.
pub(super) fn keep_connected(host: &Host) {
    if is_connected(host) {
        return;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let batch = if host.has_secret { "no" } else { "yes" };
    let mut command = Command::new("/usr/bin/ssh");
    command
        .args(["-f", "-N", "-o", "ConnectTimeout=10", "-o"])
        .arg(format!("BatchMode={batch}"))
        .args(ssh::shared_options(&home))
        .args(ssh::arguments(host, &home))
        // 백그라운드 연결이 파이프를 붙잡지 않도록 모두 버립니다.
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if use_saved_secret(&mut command, host).is_ok() {
        let _ = command.status();
    }
}

/// 연결을 즉시 끊습니다. 이 연결을 쓰는 터미널 세션도 끝납니다.
pub(super) fn disconnect(host: &Host) {
    control(host, "exit");
}

/// 새 사용만 막습니다. 열려 있는 터미널 세션은 끝날 때까지 이어집니다.
pub(super) fn release(host: &Host) {
    control(host, "stop");
}

/// 원격 파일을 열어 볼 때 내려받아 두는 임시 폴더.
pub(super) fn cache_folder() -> std::path::PathBuf {
    std::env::temp_dir().join("moru-sftp")
}

pub(super) fn clear_cache() {
    // 없으면 지울 것도 없습니다.
    let _ = std::fs::remove_dir_all(cache_folder());
}

/// 사용자만 읽을 수 있는 새 폴더에 `name`을 둘 경로를 만듭니다.
pub(super) fn cache_path(name: &str, stamp: u128) -> io::Result<String> {
    use std::os::unix::fs::DirBuilderExt;
    let folder = cache_folder().join(stamp.to_string());
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder)?;
    Ok(Path::new(&folder).join(name).to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: &str = "sftp> cd \"/data\"
sftp> pwd
Remote working directory: /data
sftp> ls -lan
drwxr-xr-x    ? 501      0             256 Dec 10 21:20 .
drwxr-xr-x    ? 501      0             384 Dec 10 21:20 ..
-rw-r--r--    ? 501      0               2 Dec 10 21:20 a*b[1].txt
lrwxr-xr-x    ? 501      0              13 Dec 10 21:20 link
-rw-r--r--    1 501      0               0 Jan  2  2020  앞 공백.md
drwxr-xr-x    ? 501      0              64 Dec 10 21:20 하위 폴더
";

    #[test]
    fn reads_the_listing_with_folders_first() {
        let listing = parse_listing(OUTPUT).unwrap();
        assert_eq!(listing.path, "/data");
        let names: Vec<_> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["하위 폴더", " 앞 공백.md", "a*b[1].txt", "link"]);
        let spaced = &listing.entries[1];
        assert_eq!((spaced.kind, spaced.size), (Kind::File, 0));
        assert_eq!(spaced.modified, "Jan  2  2020");
        assert_eq!(listing.entries[3].kind, Kind::Link);
    }

    #[test]
    fn quotes_and_joins_paths() {
        assert_eq!(quote(r#"/a "b"\c"#).unwrap(), r#""/a \"b\"\\c""#);
        assert!(quote("a\nrm x").is_err());
        assert_eq!(join("/", "a"), "/a");
        assert_eq!(join("/a", "b"), "/a/b");
        assert_eq!(parent("/a/b"), "/a");
        assert_eq!(parent("/a"), "/");
        assert_eq!(parent("/"), "/");
        assert!(valid_name("메모 1.txt"));
        for bad in ["", ".", "..", "a/b", "a\tb"] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn restores_escaped_bytes_in_errors() {
        // "새"(EC 83 88)의 첫 바이트는 그대로, 나머지는 8진수로 옵니다.
        assert_eq!(
            error_message(b"rmdir \"\xec\\203\\210\": Failure\n"),
            "rmdir \"새\": Failure"
        );
        assert_eq!(error_message(b"a\\b \\9"), "a\\b \\9");
    }

    #[test]
    fn allows_the_saved_password_in_batch_mode() {
        let host = Host {
            id: "1".into(),
            address: "::1".into(),
            port: Some(22),
            ..Host::default()
        };
        let args = arguments(&host, "/Users/me").join(" ");
        assert!(args.starts_with("-o BatchMode=yes -q -b -"), "{args}");
        let saved = Host {
            has_secret: true,
            ..host.clone()
        };
        assert!(arguments(&saved, "/Users/me")
            .join(" ")
            .starts_with("-o BatchMode=no"));
        assert!(args.ends_with("-- [::1]"), "{args}");
        assert!(args.contains("ControlMaster=no"));
    }
}
