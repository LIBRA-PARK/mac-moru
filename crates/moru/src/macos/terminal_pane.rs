//! 메인 창 오른쪽의 내장 터미널. SSH 접속에만 쓰며 화면은 xterm.js가 그립니다.
use super::pty::{Output, Pty};
use super::ssh::{self, Host};
use super::strings::{self, strings, Language};
use super::{ssh_store, terminal};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSView, NSWindow};
use objc2_foundation::{
    ns_string, NSData, NSDataBase64EncodingOptions, NSObject, NSObjectProtocol, NSRect, NSString,
    NSTimer,
};
use objc2_web_kit::{
    WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKWebView,
    WKWebViewConfiguration,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::io;

/// 한 번에 화면으로 넘기는 최대 바이트 수.
const CHUNK: usize = 256 * 1024;

struct Views {
    window: Retained<NSWindow>,
    /// 터미널이 들어가는 칸. 숨기면 파일 보기가 보입니다.
    slot: Retained<NSView>,
    /// 터미널을 보이는 동안 숨길 화면. 숨겨야 그 안의 단축키가 Return 등을 가로채지 않습니다.
    behind: [Retained<NSView>; 1],
    web: Retained<WKWebView>,
}

struct Session {
    pty: Pty,
    host_id: String,
    running: bool,
    /// 화면이 준비되기 전의 출력을 모아 둡니다.
    pending: Vec<u8>,
    ready: bool,
}

pub(super) struct State {
    views: OnceCell<Views>,
    session: RefCell<Option<Session>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
    /// 터미널을 열기 전 `behind`의 숨김 상태.
    behind_hidden: Cell<[bool; 1]>,
}

define_class!(
    // NSObject에는 하위 클래스가 지켜야 할 조건이 없고, AppKit과 WebKit은 메인 스레드에서 호출합니다.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    pub(super) struct TerminalPane;

    unsafe impl NSObjectProtocol for TerminalPane {}

    unsafe impl WKScriptMessageHandler for TerminalPane {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn received(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            // 메인 스레드의 WebKit 콜백 안에서 읽습니다.
            let body = unsafe { message.body() };
            if let Ok(text) = body.downcast::<NSString>() {
                self.receive(&text.to_string());
            }
        }
    }

    impl TerminalPane {
        #[unsafe(method(pollTerminal:))]
        fn poll_terminal(&self, _: &NSTimer) {
            self.poll();
        }
    }
);

impl TerminalPane {
    pub fn new(
        mtm: MainThreadMarker,
        window: Retained<NSWindow>,
        slot: Retained<NSView>,
        behind: [Retained<NSView>; 1],
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State {
            views: OnceCell::new(),
            session: RefCell::default(),
            timer: RefCell::default(),
            behind_hidden: Cell::default(),
        });
        // NSObject의 지정 초기화 메서드는 인자가 없습니다.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        // 앱에 담긴 페이지만 읽으며, 페이지의 CSP가 외부 요청을 막습니다.
        let web = unsafe {
            let configuration = WKWebViewConfiguration::new(mtm);
            configuration
                .userContentController()
                .addScriptMessageHandler_name(ProtocolObject::from_ref(&*this), ns_string!("moru"));
            WKWebView::initWithFrame_configuration(
                WKWebView::alloc(mtm),
                NSRect::ZERO,
                &configuration,
            )
        };
        web.setTranslatesAutoresizingMaskIntoConstraints(false);
        // WebKit would replace the terminal page with a dropped file; the window opens it instead.
        web.unregisterDraggedTypes();
        slot.addSubview(&web);
        for constraint in [
            web.leadingAnchor()
                .constraintEqualToAnchor(&slot.leadingAnchor()),
            web.trailingAnchor()
                .constraintEqualToAnchor(&slot.trailingAnchor()),
            web.topAnchor().constraintEqualToAnchor(&slot.topAnchor()),
            web.bottomAnchor()
                .constraintEqualToAnchor(&slot.bottomAnchor()),
        ] {
            constraint.setActive(true);
        }
        let _ = this.ivars().views.set(Views {
            window,
            slot,
            behind,
            web,
        });
        this
    }

    fn views(&self) -> &Views {
        self.ivars().views.get().expect("new에서 만듭니다")
    }

    /// `host`에 접속하는 터미널을 엽니다. 다른 세션을 닫지 않기로 하면 `false`입니다.
    pub fn start(&self, host: &Host) -> io::Result<bool> {
        let running = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .filter(|session| session.running)
            .map(|session| session.host_id == host.id);
        match running {
            // 같은 서버의 세션이 있으면 그대로 보여 줍니다.
            Some(true) => {
                self.show();
                return Ok(true);
            }
            Some(false) if !self.confirm_replace() => return Ok(false),
            _ => {}
        }
        let pty = launch(host)?;
        *self.ivars().session.borrow_mut() = Some(Session {
            pty,
            host_id: host.id.clone(),
            running: true,
            pending: Vec::new(),
            ready: false,
        });
        // 앞선 세션의 화면이 남지 않도록 새로 읽습니다.
        unsafe {
            self.views()
                .web
                .loadHTMLString_baseURL(&NSString::from_str(&page(&ssh_store::font())), None)
        };
        self.start_polling();
        self.show();
        Ok(true)
    }

    pub fn is_visible(&self) -> bool {
        !self.views().slot.isHidden()
    }

    pub fn has_session(&self) -> bool {
        self.ivars().session.borrow().is_some()
    }

    pub fn is_running(&self) -> bool {
        self.ivars()
            .session
            .borrow()
            .as_ref()
            .is_some_and(|session| session.running)
    }

    pub fn show(&self) {
        if !self.has_session() {
            return;
        }
        let views = self.views();
        if !self.is_visible() {
            let hidden = [views.behind[0].isHidden()];
            self.ivars().behind_hidden.set(hidden);
            for view in &views.behind {
                view.setHidden(true);
            }
            views.slot.setHidden(false);
        }
        views.window.makeKeyAndOrderFront(None);
        views.window.makeFirstResponder(Some(&views.web));
        self.evaluate("window.moruFocus && moruFocus()");
    }

    pub fn hide(&self) {
        if !self.is_visible() {
            return;
        }
        let views = self.views();
        views.slot.setHidden(true);
        for (view, hidden) in views.behind.iter().zip(self.ivars().behind_hidden.get()) {
            view.setHidden(hidden);
        }
        views.window.makeFirstResponder(None);
    }

    pub fn toggle(&self) {
        if self.is_visible() {
            self.hide();
        } else {
            self.show();
        }
    }

    /// `host_id`의 세션이면 닫고 파일 보기로 돌아갑니다.
    pub fn close(&self, host_id: &str) {
        let matches = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .is_some_and(|session| session.host_id == host_id);
        if matches {
            self.hide();
            *self.ivars().session.borrow_mut() = None;
            self.stop_polling();
        }
    }

    fn confirm_replace(&self) -> bool {
        let s = strings();
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str(s.terminal_replace_title));
        alert.setInformativeText(&NSString::from_str(s.terminal_replace_message));
        alert.addButtonWithTitle(&NSString::from_str(s.ssh_connect));
        alert.addButtonWithTitle(&NSString::from_str(s.cancel));
        alert.runModal() == NSAlertFirstButtonReturn
    }

    /// 페이지가 보낸 메시지. 첫 글자가 종류입니다.
    fn receive(&self, message: &str) {
        let mut session = self.ivars().session.borrow_mut();
        let Some(session) = session.as_mut() else {
            return;
        };
        let Some(kind) = message.chars().next() else {
            return;
        };
        let rest = &message[kind.len_utf8()..];
        match kind {
            'i' => session.pty.write(rest.as_bytes().to_vec()),
            's' => {
                if let Some((columns, rows)) = size(rest) {
                    session.pty.resize(columns, rows);
                }
            }
            'r' => {
                session.ready = true;
                self.flush(session);
            }
            _ => {}
        }
    }

    fn poll(&self) {
        let mut session = self.ivars().session.borrow_mut();
        let Some(session) = session.as_mut() else {
            return;
        };
        while session.pending.len() < CHUNK {
            match session.pty.try_read() {
                Some(Output::Data(data)) => session.pending.extend(data),
                Some(Output::Closed) => {
                    session.running = false;
                    let ended = format!("\r\n\x1b[2m{}\x1b[0m\r\n", strings().terminal_ended);
                    session.pending.extend(ended.into_bytes());
                    break;
                }
                None => break,
            }
        }
        if session.ready {
            self.flush(session);
        }
        if !session.running {
            self.stop_polling();
        }
    }

    fn flush(&self, session: &mut Session) {
        if session.pending.is_empty() {
            return;
        }
        let data = NSData::with_bytes(&std::mem::take(&mut session.pending));
        let encoded = data.base64EncodedStringWithOptions(NSDataBase64EncodingOptions::empty());
        // base64에는 따옴표나 역슬래시가 없습니다.
        self.evaluate(&format!("moruWrite('{encoded}')"));
    }

    fn evaluate(&self, script: &str) {
        // 결과와 오류는 쓰지 않습니다.
        unsafe {
            self.views()
                .web
                .evaluateJavaScript_completionHandler(&NSString::from_str(script), None)
        };
    }

    fn start_polling(&self) {
        let mut timer = self.ivars().timer.borrow_mut();
        if timer.is_none() {
            // 대상인 이 객체는 pollTerminal:을 구현합니다.
            *timer = Some(unsafe {
                NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                    1.0 / 60.0,
                    self as &AnyObject,
                    sel!(pollTerminal:),
                    None,
                    true,
                )
            });
        }
    }

    fn stop_polling(&self) {
        if let Some(timer) = self.ivars().timer.borrow_mut().take() {
            timer.invalidate();
        }
    }
}

/// 사용자의 셸을 로그인 셸로 띄워 접속 스크립트를 실행합니다. 셸의 환경 설정이 적용됩니다.
fn launch(host: &Host) -> io::Result<Pty> {
    let home = std::env::var("HOME").unwrap_or_default();
    let exe = std::env::current_exe()?;
    let script = ssh::script(host, &home, &exe.to_string_lossy(), strings().ssh_failed);
    let path = terminal::write_script(&script)?;
    let mut command = Pty::command(&exe, ssh_store::login_shell());
    command
        .args(["-l", "-i", "-c"])
        .arg(format!(
            "exec /bin/sh {}",
            ssh::quote(&path.to_string_lossy())
        ))
        .current_dir(&home)
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        .env("TERM_PROGRAM", "Moru");
    // Finder에서 연 앱에는 로캘이 없어 한글이 깨질 수 있습니다.
    if std::env::var_os("LANG").is_none() && std::env::var_os("LC_ALL").is_none() {
        let locale = match strings::language() {
            Language::Korean => "ko_KR.UTF-8",
            Language::English => "en_US.UTF-8",
        };
        command.env("LANG", locale);
    }
    Pty::spawn(command, 80, 24).inspect_err(|_| {
        // 실행되지 않은 스크립트는 스스로 지워지지 않습니다.
        let _ = std::fs::remove_file(&path);
    })
}

/// `열,행` 형식의 크기.
fn size(text: &str) -> Option<(u16, u16)> {
    let (columns, rows) = text.split_once(',')?;
    let positive = |s: &str| s.parse().ok().filter(|n| *n > 0);
    Some((positive(columns)?, positive(rows)?))
}

/// xterm.js를 담은 한 장짜리 페이지. `font`는 먼저 쓸 글꼴 이름이며 비어 있을 수 있습니다.
fn page(font: &str) -> String {
    // 스크립트의 문자열을 벗어날 수 있는 글자는 글꼴 이름에서 뺍니다.
    let font: String = font
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_.".contains(*c))
        .collect();
    let font = match font.trim() {
        "" => String::new(),
        name => format!("'{name}',"),
    };
    include_str!("../../assets/terminal.html")
        .replace("/*USER_FONT*/", &font)
        .replace(
            "/*XTERM_CSS*/",
            include_str!("../../assets/xterm/xterm.css"),
        )
        .replace("/*XTERM_JS*/", include_str!("../../assets/xterm/xterm.js"))
        .replace(
            "/*FIT_JS*/",
            include_str!("../../assets/xterm/addon-fit.js"),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_positive_sizes() {
        assert_eq!(size("80,24"), Some((80, 24)));
        assert_eq!(size("0,24"), None);
        assert_eq!(size("80"), None);
    }

    #[test]
    fn fills_every_placeholder_in_the_page() {
        let page = page("");
        assert!(!page.contains("/*XTERM_") && !page.contains("/*FIT_JS*/"));
        assert!(!page.contains("/*USER_FONT*/"));
    }

    #[test]
    fn keeps_a_font_name_inside_its_string() {
        assert!(page("D2Coding Nerd-Font").contains("'D2Coding Nerd-Font',"));
        assert!(page("a');alert(1)//</script>").contains("'aalert1script',"));
    }
}
