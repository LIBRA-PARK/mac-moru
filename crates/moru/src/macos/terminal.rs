//! 설치된 터미널 앱을 찾고, 그 앱에서 스크립트를 실행합니다.
//! 내장 터미널은 `terminal_pane`이 맡습니다.
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
enum Launch {
    /// `.command` 파일을 문서로 엽니다.
    Document,
    /// 앱을 새로 띄우며 실행할 명령을 인자로 넘깁니다.
    Arguments(&'static [&'static str]),
}

/// 외부 앱 대신 Moru 창 안에서 접속합니다.
pub(super) const BUILTIN: &str = "builtin";

const KNOWN: [(&str, &str, Launch); 6] = [
    ("com.apple.Terminal", "Terminal", Launch::Document),
    ("com.googlecode.iterm2", "iTerm", Launch::Document),
    (
        "com.mitchellh.ghostty",
        "Ghostty",
        Launch::Arguments(&["-e"]),
    ),
    ("net.kovidgoyal.kitty", "kitty", Launch::Arguments(&[])),
    ("org.alacritty", "Alacritty", Launch::Arguments(&["-e"])),
    (
        "com.github.wez.wezterm",
        "WezTerm",
        Launch::Arguments(&["start", "--"]),
    ),
];

/// 이 Mac에 설치된 터미널의 (번들 식별자, 이름).
pub(super) fn installed() -> Vec<(&'static str, &'static str)> {
    let workspace = NSWorkspace::sharedWorkspace();
    KNOWN
        .iter()
        .filter(|(id, ..)| {
            workspace
                .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))
                .is_some()
        })
        .map(|(id, name, _)| (*id, *name))
        .collect()
}

/// `open`에 넘길 인자. 알 수 없거나 빈 식별자는 `.command`의 기본 앱으로 엽니다.
fn open_arguments(bundle_id: &str, script: &str) -> Vec<String> {
    let owned = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    match KNOWN.iter().find(|(id, ..)| *id == bundle_id) {
        None => owned(&[script]),
        Some((id, _, Launch::Document)) => owned(&["-b", id, script]),
        Some((id, _, Launch::Arguments(before))) => {
            let mut args = owned(&["-n", "-b", id, "--args"]);
            args.extend(owned(before));
            args.push(script.to_owned());
            args
        }
    }
}

pub(super) fn write_script(contents: &str) -> io::Result<PathBuf> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!("moru-ssh-{stamp}.command"));
    // 사용자만 읽고 실행할 수 있게 새 파일로 만듭니다.
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&path)?
        .write_all(contents.as_bytes())?;
    Ok(path)
}

fn open(bundle_id: &str, script: &Path) -> io::Result<()> {
    let output = Command::new("/usr/bin/open")
        .args(open_arguments(bundle_id, &script.to_string_lossy()))
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

pub(super) fn run(bundle_id: &str, contents: &str) -> io::Result<()> {
    let path = write_script(contents)?;
    open(bundle_id, &path).inspect_err(|_| {
        // 실행되지 않은 스크립트는 스스로 지워지지 않습니다.
        let _ = fs::remove_file(&path);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_open_arguments_per_terminal() {
        let args = |id| open_arguments(id, "/t/a.command").join(" ");
        assert_eq!(args(""), "/t/a.command");
        assert_eq!(
            args("com.apple.Terminal"),
            "-b com.apple.Terminal /t/a.command"
        );
        assert_eq!(
            args("com.mitchellh.ghostty"),
            "-n -b com.mitchellh.ghostty --args -e /t/a.command"
        );
    }
}
