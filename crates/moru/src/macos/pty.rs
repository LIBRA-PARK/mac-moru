//! 가상 터미널(PTY)에서 프로그램을 실행하고 입출력을 스레드로 주고받습니다.
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender};
use std::sync::Arc;

pub(super) const EXEC_ARG: &str = "--moru-pty-exec";

pub(super) enum Output {
    Data(Vec<u8>),
    /// 프로그램이 끝났습니다.
    Closed,
}

pub(super) struct Pty {
    master: OwnedFd,
    pid: libc::pid_t,
    input: Sender<Vec<u8>>,
    output: Receiver<Output>,
    /// 거둔 프로세스 번호는 다시 쓰일 수 있으므로 신호를 보내지 않습니다.
    exited: Arc<AtomicBool>,
}

impl Pty {
    /// 새 Moru 프로세스가 제어 터미널을 설정한 뒤 program으로 자신을 교체합니다.
    pub fn command(executable: &Path, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(executable);
        command.arg(EXEC_ARG).arg(program);
        command
    }

    pub fn spawn(mut command: Command, columns: u16, rows: u16) -> io::Result<Self> {
        let (master, slave) = open(columns, rows)?;
        let mut reader = File::from(master.try_clone()?);
        let mut writer = File::from(master.try_clone()?);
        let mut child = command
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave))
            .stderr(Stdio::piped())
            .spawn()?;
        drop(command);

        let mut status = child.stderr.take().expect("piped stderr");
        if let Err(error) = read_exec_status(&mut status) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }

        let pid = child.id() as libc::pid_t;
        let exited = Arc::new(AtomicBool::new(false));
        // 화면이 따라가지 못하면 읽기를 멈춰 출력이 메모리에 쌓이지 않게 합니다.
        let (output_sender, output) = sync_channel(64);
        let done = exited.clone();
        std::thread::spawn(move || {
            let mut buffer = [0; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        if output_sender
                            .send(Output::Data(buffer[..n].to_vec()))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            // 받는 쪽이 사라졌으면 남은 읽기 핸들을 닫아 자식이 막히지 않게 합니다.
            drop(reader);
            let _ = child.wait();
            done.store(true, Ordering::SeqCst);
            let _ = output_sender.send(Output::Closed);
        });

        let (input, pending) = channel::<Vec<u8>>();
        // 자식이 입력을 읽지 않아도 화면이 멈추지 않도록 따로 씁니다.
        std::thread::spawn(move || {
            for bytes in pending {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
            }
        });

        Ok(Self {
            master,
            pid,
            input,
            output,
            exited,
        })
    }

    pub fn write(&self, bytes: Vec<u8>) {
        // 프로그램이 끝난 뒤의 입력은 버립니다.
        let _ = self.input.send(bytes);
    }

    pub fn resize(&self, columns: u16, rows: u16) {
        let size = window_size(columns, rows);
        // master는 열려 있고 size는 호출 동안 유효합니다.
        unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &size) };
    }

    pub fn try_read(&self) -> Option<Output> {
        self.output.try_recv().ok()
    }
}

impl Drop for Pty {
    /// 터미널 창을 닫은 것처럼 프로세스 그룹에 SIGHUP을 보냅니다.
    fn drop(&mut self) {
        if !self.exited.load(Ordering::SeqCst) {
            // setsid로 만든 그룹의 번호는 자식의 pid입니다.
            unsafe { libc::kill(-self.pid, libc::SIGHUP) };
        }
    }
}

/// 준비 바이트 뒤에 exec 성공이면 EOF, 실패면 errno가 옵니다.
fn read_exec_status(pipe: &mut impl Read) -> io::Result<()> {
    let mut status = Vec::new();
    pipe.take(6).read_to_end(&mut status)?;
    match status.as_slice() {
        [0] => Ok(()),
        [0, a, b, c, d] => Err(io::Error::from_raw_os_error(i32::from_ne_bytes([
            *a, *b, *c, *d,
        ]))),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "PTY 실행 상태를 읽을 수 없습니다",
        )),
    }
}

fn window_size(columns: u16, rows: u16) -> libc::winsize {
    libc::winsize {
        ws_row: rows,
        ws_col: columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// (master, slave). 다른 하위 프로세스가 물려받지 않게 합니다.
fn open(columns: u16, rows: u16) -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut master, mut slave) = (-1, -1);
    let mut size = window_size(columns, rows);
    // 포인터는 모두 지역 변수를 가리키며 이름과 termios는 받지 않습니다.
    let status = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    // openpty가 성공하면 두 fd는 이 함수의 소유입니다.
    let pair = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    for fd in [master, slave] {
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(pair)
}
