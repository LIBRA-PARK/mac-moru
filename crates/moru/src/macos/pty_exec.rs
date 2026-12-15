//! 새 프로세스에서 제어 터미널을 설정하고 같은 PID로 셸을 실행합니다.
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsFd;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};

pub(super) fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    // 복제한 fd는 close-on-exec이므로 부모는 셸이 실행되면 EOF를 받습니다.
    let Ok(fd) = io::stderr().as_fd().try_clone_to_owned() else {
        return ExitCode::FAILURE;
    };
    let mut status = File::from(fd);
    if status.write_all(&[0]).is_err() {
        return ExitCode::FAILURE;
    }
    let error = match shell_command(args) {
        Ok(mut command) => command.exec(),
        Err(error) => error,
    };
    let errno = error.raw_os_error().unwrap_or(libc::EINVAL);
    let _ = status.write_all(&errno.to_ne_bytes());
    ExitCode::FAILURE
}

fn shell_command(mut args: impl Iterator<Item = OsString>) -> io::Result<Command> {
    let program = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    // stdin과 stdout은 PTY slave입니다. 새 세션의 제어 터미널로 연결합니다.
    if unsafe { libc::setsid() } < 0 || unsafe { libc::ioctl(0, libc::TIOCSCTTY.into(), 0) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let stderr = io::stdout().as_fd().try_clone_to_owned()?;
    let mut command = Command::new(program);
    command.args(args).stderr(stderr);
    Ok(command)
}
