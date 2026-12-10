mod askpass;
mod file;
mod files_sidebar;
mod markdown;
mod menu;
mod pty;
mod search;
mod search_panel;
mod settings;
mod settings_window;
mod sftp;
mod slide;
mod ssh;
mod ssh_card;
mod ssh_editor;
mod ssh_store;
mod ssh_window;
mod strings;
mod terminal;
mod terminal_pane;
mod window;

use self::file::{Mode, OpenFile};
use self::files_sidebar::FilesSidebar;
use self::markdown::Navigation;
use self::search_panel::SearchPanel;
use self::settings_window::SettingsWindow;
use self::ssh_window::SshWindow;
use self::strings::{error_text, strings};
use self::terminal_pane::TerminalPane;
use self::window::ReaderWindow;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadOnly};
use objc2_app_kit::NSWorkspace;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSApplicationTerminateReply, NSControlTextEditingDelegate,
    NSModalResponseOK, NSOpenPanel, NSSplitView, NSSplitViewDelegate, NSTextFieldDelegate,
};
use objc2_foundation::{
    MainThreadMarker, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSString, NSURL,
};
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationType, WKWebView,
};
use std::cell::{OnceCell, RefCell};
use std::process::ExitCode;

#[derive(Default)]
struct State {
    window: OnceCell<ReaderWindow>,
    settings_window: OnceCell<SettingsWindow>,
    search_panel: OnceCell<Retained<SearchPanel>>,
    file: RefCell<Option<OpenFile>>,
    ssh_window: OnceCell<Retained<SshWindow>>,
    terminal: OnceCell<Retained<TerminalPane>>,
}

define_class!(
    // NSObject imposes no subclass invariants. AppKit calls this delegate on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_launch(&self, _: &NSNotification) {
            self.ui().window.makeKeyAndOrderFront(None);
            #[allow(deprecated)] // Also activates unbundled cargo runs on macOS 11–13.
            NSApplication::sharedApplication(self.mtm()).activateIgnoringOtherApps(true);
            let argument = std::env::args_os().nth(1)
                .filter(|path| !path.as_encoded_bytes().starts_with(b"-psn_"));
            if let Some(url) = argument.and_then(NSURL::from_file_path) {
                self.open(url);
            }
        }

        #[unsafe(method(application:openFile:))]
        fn open_from_finder(&self, _: &NSApplication, filename: &NSString) -> bool {
            self.open(NSURL::fileURLWithPath_isDirectory(filename, false))
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn quit_after_close(&self, _: &NSApplication) -> bool { true }

        // 내장 터미널의 세션은 앱과 함께 끝나므로 먼저 묻습니다.
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _: &NSApplication) -> NSApplicationTerminateReply {
            if !self.ivars().terminal.get().is_some_and(|t| t.is_running()) {
                return NSApplicationTerminateReply::TerminateNow;
            }
            let s = strings();
            let alert = NSAlert::new(self.mtm());
            alert.setMessageText(&NSString::from_str(s.terminal_quit_title));
            alert.setInformativeText(&NSString::from_str(s.terminal_quit_message));
            alert.addButtonWithTitle(&NSString::from_str(s.quit));
            alert.addButtonWithTitle(&NSString::from_str(s.cancel));
            if alert.runModal() == NSAlertFirstButtonReturn {
                NSApplicationTerminateReply::TerminateNow
            } else {
                // 창을 닫아서 온 경우에는 다시 보여 줍니다.
                self.ui().window.makeKeyAndOrderFront(None);
                NSApplicationTerminateReply::TerminateCancel
            }
        }

        // 유지하던 연결을 정리하고, 열어 보려고 내려받은 원격 파일을 남기지 않습니다.
        // 열려 있는 터미널 세션은 끊지 않습니다.
        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _: &NSNotification) {
            for host in ssh_store::load() {
                sftp::release(&host);
            }
            sftp::clear_cache();
        }
    }

    unsafe impl NSControlTextEditingDelegate for Delegate {
        // 설정의 셸 경로와 터미널 글꼴 입력란만 이 객체를 대리자로 씁니다.
        #[unsafe(method(controlTextDidChange:))]
        fn terminal_fields_changed(&self, _: &NSNotification) {
            if let Some(panel) = self.ivars().settings_window.get() {
                ssh_store::set_shell(&panel.shell.stringValue().to_string());
                ssh_store::set_font(&panel.terminal_font.stringValue().to_string());
            }
        }
    }

    unsafe impl NSTextFieldDelegate for Delegate {}

    unsafe impl NSSplitViewDelegate for Delegate {
        // 숨긴 사이드바의 구분선이 창 왼쪽 끝에 선으로 남지 않게 합니다.
        #[unsafe(method(splitView:shouldHideDividerAtIndex:))]
        fn hides_divider(&self, split: &NSSplitView, _: NSInteger) -> bool {
            split.arrangedSubviews().firstObject().is_some_and(|view| view.isHidden())
        }
    }

    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_navigation(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            decision: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // WebKit getters, called on the main thread inside its own delegate callback.
            let (clicked, url) = unsafe {
                (
                    action.navigationType() == WKNavigationType::LinkActivated,
                    action.request().URL(),
                )
            };
            let Some(url) = url else {
                decision.call((WKNavigationActionPolicy::Cancel,));
                return;
            };
            let target = url.absoluteString().unwrap_or_default().to_string();
            let (document, file) = self.ui().markdown_document();
            let policy = markdown::navigation(clicked, &target, &document, &file);
            let allow = policy == Navigation::Stay;
            decision.call((if allow {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
            match policy {
                Navigation::OpenInBrowser => {
                    NSWorkspace::sharedWorkspace().openURL(&url);
                }
                Navigation::OpenInMoru => {
                    // Following a link from a rendered page keeps linked markdown rendered.
                    if self.open(url) {
                        if let Some(file) = self.ivars().file.borrow().as_ref() {
                            if file.markdown.is_some() {
                                self.ui().display(file, Mode::Preview);
                            }
                        }
                    }
                }
                Navigation::Stay | Navigation::Block => {}
            }
        }
    }

    impl Delegate {
        #[unsafe(method(openDocument:))]
        fn choose_file(&self, _: Option<&AnyObject>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseFiles(true);
            panel.setCanChooseDirectories(false);
            panel.setAllowsMultipleSelection(false);
            if panel.runModal() == NSModalResponseOK {
                if let Some(url) = panel.URL() {
                    self.open(url);
                }
            }
        }

        #[unsafe(method(findFile:))]
        fn find_file(&self, _: Option<&AnyObject>) {
            self.ivars()
                .search_panel
                .get_or_init(|| SearchPanel::new(self))
                .show();
        }

        #[unsafe(method(showConnections:))]
        fn show_connections(&self, _: Option<&AnyObject>) {
            self.ivars()
                .ssh_window
                .get_or_init(|| {
                    let ui = self.ui();
                    let sidebar = FilesSidebar::new(
                        self.mtm(),
                        ui.window.clone(),
                        ui.sidebar.clone(),
                        ui.status_bar.clone(),
                        self.terminal().clone(),
                    );
                    SshWindow::new(self.mtm(), sidebar, self.terminal().clone())
                })
                .show();
        }

        #[unsafe(method(toggleTerminal:))]
        fn toggle_terminal(&self, _: Option<&AnyObject>) {
            if let Some(terminal) = self.ivars().terminal.get() {
                terminal.toggle();
            }
        }

        #[unsafe(method(toggleFileList:))]
        fn toggle_file_list(&self, _: Option<&AnyObject>) {
            // 접속 목록을 연 적이 없으면 파일 목록도 없습니다.
            if let Some(connections) = self.ivars().ssh_window.get() {
                connections.toggle_file_list();
            }
        }

        #[unsafe(method(changeTerminal:))]
        fn change_terminal(&self, _: Option<&AnyObject>) {
            if let Some(panel) = self.ivars().settings_window.get() {
                ssh_store::set_terminal(panel.terminal());
            }
        }

        #[unsafe(method(showSettings:))]
        fn show_settings(&self, _: Option<&AnyObject>) {
            self.ivars()
                .settings_window
                .get_or_init(|| SettingsWindow::new(self, self.ui().settings()))
                .show();
        }

        #[unsafe(method(changeSetting:))]
        fn change_setting(&self, _: Option<&AnyObject>) {
            let Some(panel) = self.ivars().settings_window.get() else { return };
            let ui = self.ui();
            let (old, new) = (ui.settings(), panel.read());
            settings::save(&new);
            settings::save_language(old.language, new.language);
            ui.set_settings(new);
            if new.theme != old.theme {
                settings::apply_theme(&NSApplication::sharedApplication(self.mtm()), new.theme);
            }
            if new.text_font_size != old.text_font_size {
                ui.set_text_font_size(new.text_font_size);
            }
            if new.allow_remote_images != old.allow_remote_images && ui.mode() == Mode::Preview {
                if let Some(file) = self.ivars().file.borrow().as_ref() {
                    ui.display(file, Mode::Preview);
                }
            }
            let next = settings::resolve_language(new.language, settings::system_language().as_deref());
            panel.set_restart_note_visible(next != strings::language());
        }

        #[unsafe(method(changeMode:))]
        fn change_mode(&self, _: Option<&AnyObject>) {
            if let Some(file) = self.ivars().file.borrow().as_ref() {
                self.ui().display(file, self.ui().mode());
            }
        }

        #[unsafe(method(previousPage:))]
        fn previous_page(&self, _: Option<&AnyObject>) {
            self.navigate(|file| file.page_number().checked_sub(1));
        }

        #[unsafe(method(nextPage:))]
        fn next_page(&self, _: Option<&AnyObject>) {
            self.navigate(|file| Some(file.page_number() + 1));
        }

        #[unsafe(method(goToPage:))]
        fn go_to_page(&self, _: Option<&AnyObject>) {
            self.navigate(|_| self.ui().page_input.stringValue().to_string().trim().parse().ok());
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State::default());
        // NSObject's designated initializer takes no arguments.
        unsafe { msg_send![super(this), init] }
    }

    fn ui(&self) -> &ReaderWindow {
        self.ivars().window.get_or_init(|| {
            let window = ReaderWindow::new(self);
            window.set_settings(settings::load());
            window
        })
    }

    fn terminal(&self) -> &Retained<TerminalPane> {
        self.ivars().terminal.get_or_init(|| {
            let ui = self.ui();
            let (slot, behind) = ui.terminal_parts();
            TerminalPane::new(self.mtm(), ui.window.clone(), slot, behind)
        })
    }

    fn open(&self, url: Retained<NSURL>) -> bool {
        let name = url.lastPathComponent().unwrap_or_default();
        match OpenFile::open(url) {
            Ok(file) => {
                let ui = self.ui();
                // 파일을 열면 터미널 대신 파일 보기를 보여 줍니다.
                if let Some(terminal) = self.ivars().terminal.get() {
                    terminal.hide();
                }
                ui.opened(&file, &name);
                *self.ivars().file.borrow_mut() = Some(file);
                ui.window.makeKeyAndOrderFront(None);
                true
            }
            Err(err) => {
                self.alert(
                    &(strings().cannot_open)(&name.to_string()),
                    &error_text(&err),
                );
                false
            }
        }
    }

    fn navigate(&self, number: impl FnOnce(&OpenFile) -> Option<u64>) {
        let ui = self.ui();
        let mut current = self.ivars().file.borrow_mut();
        let Some(file) = current.as_mut() else { return };
        let result = match number(file) {
            Some(n) if (1..=file.page_count()).contains(&n) => {
                file.go_to(n).map_err(|e| error_text(&e))
            }
            _ => Err((strings().page_range)(file.page_count())),
        };
        match result {
            Ok(()) => ui.display(file, ui.mode()),
            Err(message) => {
                ui.set_page_number(file.page_number());
                drop(current);
                self.alert(strings().cannot_open_page, &message);
            }
        }
    }

    fn alert(&self, title: &str, message: &str) {
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(message));
        alert.addButtonWithTitle(&NSString::from_str(strings().ok));
        alert.runModal();
    }
}

pub(super) fn run() -> ExitCode {
    // ssh가 비밀번호를 물으려고 부른 실행이면 창 없이 답하고 끝냅니다.
    // 잘린 경로는 UTF-8이 아닐 수 있습니다.
    if let (Ok(id), Some(prompt)) = (std::env::var(ssh::ASKPASS_ID), std::env::args_os().nth(1)) {
        return autoreleasepool(|_| askpass::run(&id, &prompt.to_string_lossy()));
    }
    let mtm = MainThreadMarker::new().expect("AppKit requires the main thread");
    autoreleasepool(|_| {
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        let stored = settings::load();
        strings::set_language(settings::resolve_language(
            stored.language,
            settings::current_localization().as_deref(),
        ));
        settings::apply_theme(&app, stored.theme);
        let delegate = Delegate::new(mtm);
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        menu::install(&app, &delegate);
        app.run();
    });
    ExitCode::SUCCESS
}
