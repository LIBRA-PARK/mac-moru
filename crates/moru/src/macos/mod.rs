mod askpass;
mod drop;
mod file;
mod files_sidebar;
mod info;
mod line_ruler;
mod markdown;
mod menu;
mod pane;
mod pty;
mod pty_exec;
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
mod structured;
mod tab_bar;
mod tabs;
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
use dispatch2::{run_on_main, MainThreadBound};
use moru_reader::Encoding;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2::{define_class, msg_send, sel, ClassType, DefinedClass, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSApplication,
    NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationTerminateReply,
    NSControlTextEditingDelegate, NSGestureRecognizer, NSModalResponseOK, NSOpenPanel, NSSplitView,
    NSSplitViewDelegate, NSTextFieldDelegate, NSView, NSWindow,
};
use objc2_app_kit::{
    NSBeep, NSControlStateValueOff, NSControlStateValueOn, NSDocumentController, NSDragOperation,
    NSDraggingInfo, NSMenuItem, NSMenuItemValidation, NSPasteboard, NSPasteboardNameFind,
    NSPasteboardTypeString, NSWindowDelegate, NSWorkspace, NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSString,
    NSTimer, NSURL,
};
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationType, WKWebView,
};
use pane::Pane;
use settings::Settings;
use std::cell::{Cell, OnceCell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct State {
    /// Every viewer window, one per tab; the key window's is the current one.
    windows: RefCell<Vec<Rc<ReaderWindow>>>,
    /// Shared by every pane, so a settings change reaches all of them.
    settings: Rc<Cell<Settings>>,
    line_numbers: Rc<Cell<bool>>,
    settings_window: OnceCell<SettingsWindow>,
    search_panel: OnceCell<Retained<SearchPanel>>,
    ssh_window: OnceCell<Retained<SshWindow>>,
    terminal: OnceCell<Retained<TerminalPane>>,
    /// 끌고 있는 탭: 꺼낸 칸과 그 칸에서의 위치.
    tab_drag: RefCell<Option<TabDrag>>,
    /// 끌기를 시작한 탭 뷰. 끌기가 끝난 뒤 그 뷰의 메서드 안에서 풀리지 않도록 다음 끌기까지 둡니다.
    dragged_item: RefCell<Option<Retained<NSView>>>,
}

#[derive(Clone)]
struct TabDrag {
    source: Rc<Pane>,
    index: usize,
}

define_class!(
    // NSObject imposes no subclass invariants. AppKit calls this delegate on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSMenuItemValidation for Delegate {
        // Every menu item that targets the delegate is enabled; encoding items also show a check
        // on the one in use and need an open file.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> Bool {
            let action = item.action();
            let toggle = |name| {
                item.setState(if settings::view_flag(name) {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
                Bool::YES
            };
            if action == Some(sel!(toggleLineNumbers:)) {
                return toggle(settings::LINE_NUMBERS);
            }
            if action == Some(sel!(toggleWrap:)) {
                return toggle(settings::WRAP_LINES);
            }
            if action == Some(sel!(goToLine:)) {
                let pane = self.pane();
                let current = pane.file.borrow();
                return Bool::new(current.as_ref().is_some_and(|f| f.encoding.is_some()));
            }
            if action.is_some_and(menu::needs_open_file) {
                return Bool::new(self.open_url().is_some());
            }
            if action == Some(sel!(splitPane:)) {
                return Bool::new(!self.ui().is_split());
            }
            if action == Some(sel!(closePane:)) {
                return Bool::new(self.ui().is_split());
            }
            if action == Some(sel!(nextTab:)) || action == Some(sel!(previousTab:)) {
                return Bool::new(self.pane().tab_count() > 1);
            }
            if action != Some(sel!(chooseEncoding:)) {
                return Bool::YES;
            }
            let pane = self.pane();
            let current = pane.file.borrow();
            let Some(file) = current.as_ref() else {
                item.setState(NSControlStateValueOff);
                return Bool::NO;
            };
            let chosen = file.chosen_encoding().map_or(0, encoding_tag);
            item.setState(if item.tag() == chosen {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            Bool::YES
        }
    }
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
            // Repeats for the app's lifetime; this delegate implements checkFileOnDisk:.
            unsafe {
                NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                    1.0,
                    self,
                    sel!(checkFileOnDisk:),
                    None,
                    true,
                )
            };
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

    unsafe impl NSWindowDelegate for Delegate {
        // Forgets a closed window; closing its panes first stops any playing media.
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, notification: &NSNotification) {
            let Some(closing) = notification.object().and_then(|o| o.downcast::<NSWindow>().ok())
            else {
                return;
            };
            let Some(ui) = self.window_for(&closing) else { return };
            for pane in ui.panes() {
                pane.closed();
            }
            self.ivars().windows.borrow_mut().retain(|w| !Rc::ptr_eq(w, &ui));
        }

        // Focus follows the first responder, so clicking into a pane makes it current.
        #[unsafe(method(windowDidUpdate:))]
        fn window_did_update(&self, notification: &NSNotification) {
            let Some(window) = notification.object().and_then(|o| o.downcast::<NSWindow>().ok())
            else {
                return;
            };
            let Some(ui) = self.window_for(&window) else { return };
            let responder = window.firstResponder();
            let Some(view) = responder.and_then(|r| r.downcast::<NSView>().ok()) else {
                return;
            };
            if let Some(pane) = ui.pane_holding(&view).filter(|p| !p.is_focused()) {
                ui.focus(&pane);
            }
        }
    }

    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_navigation(
            &self,
            web: &WKWebView,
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
            let Some(pane) = self.pane_showing(web) else {
                decision.call((WKNavigationActionPolicy::Cancel,));
                return;
            };
            let (document, file) = pane.markdown_document();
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
                    if self.open_in(&pane, url) {
                        if let Some(file) = pane.file.borrow().as_ref() {
                            if file.rendered.is_some() {
                                pane.display(file, Mode::Preview);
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
                .get_or_init(|| SettingsWindow::new(self, self.ivars().settings.get()))
                .show();
        }

        #[unsafe(method(changeSetting:))]
        fn change_setting(&self, _: Option<&AnyObject>) {
            let Some(panel) = self.ivars().settings_window.get() else { return };
            let (old, new) = (self.ivars().settings.get(), panel.read());
            settings::save(&new);
            settings::save_language(old.language, new.language);
            self.ivars().settings.set(new);
            if new.theme != old.theme {
                settings::apply_theme(&NSApplication::sharedApplication(self.mtm()), new.theme);
            }
            for ui in self.windows() {
                if new.text_font_size != old.text_font_size {
                    ui.set_text_font_size(new.text_font_size);
                }
                if new.allow_remote_images == old.allow_remote_images {
                    continue;
                }
                for pane in ui.panes().into_iter().filter(|p| p.mode() == Mode::Preview) {
                    if let Some(file) = pane.file.borrow().as_ref() {
                        pane.display(file, Mode::Preview);
                    }
                }
            }
            let next = settings::resolve_language(new.language, settings::system_language().as_deref());
            panel.set_restart_note_visible(next != strings::language());
        }

        #[unsafe(method(changeMode:))]
        fn change_mode(&self, sender: Option<&AnyObject>) {
            let pane = self.pane_for(sender);
            let current = pane.file.borrow();
            if let Some(file) = current.as_ref() {
                pane.display(file, pane.chosen_mode());
            }
        }

        #[unsafe(method(previousPage:))]
        fn previous_page(&self, sender: Option<&AnyObject>) {
            let pane = self.pane_for(sender);
            self.navigate(&pane, |file| file.page_number().checked_sub(1));
        }

        #[unsafe(method(nextPage:))]
        fn next_page(&self, sender: Option<&AnyObject>) {
            let pane = self.pane_for(sender);
            self.navigate(&pane, |file| Some(file.page_number() + 1));
        }

        #[unsafe(method(showInfo:))]
        fn show_info(&self, _: Option<&AnyObject>) {
            let pane = self.pane();
            let current = pane.file.borrow();
            let Some(file) = current.as_ref() else { return };
            let (name, text) = info::describe(file);
            let path = file.url.to_file_path().unwrap_or_default();
            drop(current);
            let s = strings();
            let mtm = self.mtm();
            let alert = NSAlert::new(mtm);
            alert.setMessageText(&NSString::from_str(&name));
            alert.setInformativeText(&NSString::from_str(&format!("{text}\n{}", info::hashing_line())));
            alert.addButtonWithTitle(&NSString::from_str(s.ok));
            let copy = alert.addButtonWithTitle(&NSString::from_str(s.copy_hash));
            copy.setEnabled(false);
            // The window shows at once; the hash fills in when the file has been read.
            let stop = Arc::new(AtomicBool::new(false));
            let done = Arc::new(Mutex::new(None));
            let views = MainThreadBound::new((alert.clone(), copy), mtm);
            let (stop_hashing, hashed) = (stop.clone(), done.clone());
            std::thread::spawn(move || {
                let finished = info::hash_finished(&info::sha256(&path, &stop_hashing));
                // Always back on the main thread, which owns the views and drops them.
                run_on_main(move |mtm| {
                    let (alert, copy) = views.get(mtm);
                    if let Some((line, hash)) = finished {
                        alert.setInformativeText(&NSString::from_str(&format!("{text}\n{line}")));
                        copy.setEnabled(hash.is_some());
                        *hashed.lock().unwrap() = hash;
                        alert.layout();
                    }
                });
            });
            let response = alert.runModal();
            stop.store(true, Ordering::Relaxed);
            let hash = done.lock().unwrap().clone();
            if let Some(hash) = hash.filter(|_| response == NSAlertSecondButtonReturn) {
                let board = NSPasteboard::generalPasteboard();
                board.clearContents();
                board.setString_forType(&NSString::from_str(&hash), unsafe { NSPasteboardTypeString });
            }
        }

        #[unsafe(method(revealInFinder:))]
        fn reveal_in_finder(&self, _: Option<&AnyObject>) {
            if let Some(url) = self.open_url() {
                NSWorkspace::sharedWorkspace()
                    .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
            }
        }

        #[unsafe(method(copyPath:))]
        fn copy_path(&self, _: Option<&AnyObject>) {
            if let Some(path) = self.open_url().and_then(|url| url.path()) {
                let board = NSPasteboard::generalPasteboard();
                board.clearContents();
                board.setString_forType(&path, unsafe { NSPasteboardTypeString });
            }
        }

        #[unsafe(method(openWithApp:))]
        fn open_with_app(&self, _: Option<&AnyObject>) {
            let Some(url) = self.open_url() else { return };
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseFiles(true);
            panel.setCanChooseDirectories(false);
            panel.setAllowsMultipleSelection(false);
            panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str("/Applications"))));
            if panel.runModal() != NSModalResponseOK {
                return;
            }
            let Some(app) = panel.URL().filter(|app| menu::is_app_bundle(app)) else {
                NSBeep();
                return;
            };
            NSWorkspace::sharedWorkspace().openURLs_withApplicationAtURL_configuration_completionHandler(
                &NSArray::from_retained_slice(&[url]),
                &app,
                &NSWorkspaceOpenConfiguration::configuration(),
                None,
            );
        }

        #[unsafe(method(chooseEncoding:))]
        fn choose_encoding(&self, sender: &NSMenuItem) {
            let pane = self.pane();
            let mut current = pane.file.borrow_mut();
            let Some(file) = current.as_mut() else { return };
            let tag = sender.tag();
            file.choose_encoding(ENCODINGS.get((tag as usize).wrapping_sub(1)).copied());
            // A deliberate choice is meant to be read, so leave the preview and hex for text.
            pane.display(file, Mode::Text);
        }

        #[unsafe(method(closeDocument:))]
        fn close_document_action(&self, _: Option<&AnyObject>) {
            self.close_document();
        }

        #[unsafe(method(toggleLineNumbers:))]
        fn toggle_line_numbers(&self, _: Option<&AnyObject>) {
            let on = !settings::view_flag(settings::LINE_NUMBERS);
            settings::set_view_flag(settings::LINE_NUMBERS, on);
            self.ivars().line_numbers.set(on);
            for ui in self.windows() {
                ui.set_line_numbers(on);
            }
        }

        #[unsafe(method(toggleWrap:))]
        fn toggle_wrap(&self, _: Option<&AnyObject>) {
            let on = !settings::view_flag(settings::WRAP_LINES);
            settings::set_view_flag(settings::WRAP_LINES, on);
            for ui in self.windows() {
                ui.set_wrap(on);
            }
        }

        #[unsafe(method(goToLine:))]
        fn go_to_line(&self, _: Option<&AnyObject>) {
            let pane = self.pane();
            let first = match pane.file.borrow().as_ref() {
                Some(file) if file.encoding.is_some() => file.first_line,
                _ => return,
            };
            let Some(line) = self.ask_line(first) else { return };
            let mut current = pane.file.borrow_mut();
            let Some(file) = current.as_mut() else { return };
            match file.go_to_line(line) {
                Ok(Some(at)) => {
                    self.hide_terminal();
                    pane.display(file, Mode::Text);
                    pane.select_line(file, at);
                }
                Ok(None) => NSBeep(),
                Err(error) => {
                    drop(current);
                    self.alert(strings().cannot_open_page, &error_text(&error));
                }
            }
        }

        #[unsafe(method(showFind:))]
        fn show_find(&self, _: Option<&AnyObject>) {
            if self.switch_off_preview() {
                self.pane().show_find_bar();
            }
        }

        #[unsafe(method(findNext:))]
        fn find_next(&self, _: Option<&AnyObject>) {
            self.find_step(true);
        }

        #[unsafe(method(findPrevious:))]
        fn find_previous(&self, _: Option<&AnyObject>) {
            self.find_step(false);
        }

        #[unsafe(method(checkFileOnDisk:))]
        fn check_file_on_disk(&self, _: Option<&AnyObject>) {
            self.reload_if_changed();
        }

        #[unsafe(method(goToPage:))]
        fn go_to_page(&self, sender: Option<&AnyObject>) {
            let pane = self.pane_for(sender);
            let number = pane.page_input.stringValue().to_string().trim().parse().ok();
            self.navigate(&pane, |_| number);
        }

        #[unsafe(method(focusPane:))]
        fn focus_pane(&self, sender: &NSGestureRecognizer) {
            self.pane_for(sender.view().as_deref().map(|v| v as &AnyObject));
        }

        #[unsafe(method(showShortcuts:))]
        fn show_shortcuts_action(&self, _: Option<&AnyObject>) {
            self.show_shortcuts();
        }

        #[unsafe(method(nextTab:))]
        fn next_tab(&self, _: Option<&AnyObject>) {
            self.hide_terminal();
            self.pane().step_tab(true);
        }

        #[unsafe(method(previousTab:))]
        fn previous_tab(&self, _: Option<&AnyObject>) {
            self.hide_terminal();
            self.pane().step_tab(false);
        }

        #[unsafe(method(splitPane:))]
        fn split_pane(&self, _: Option<&AnyObject>) {
            let ui = self.ui();
            if !ui.is_split() {
                self.hide_terminal();
                ui.add_pane(self);
            }
        }

        #[unsafe(method(closePane:))]
        fn close_pane(&self, _: Option<&AnyObject>) {
            let ui = self.ui();
            ui.remove_pane(&ui.focused());
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let state = State {
            settings: Rc::new(Cell::new(settings::load())),
            line_numbers: Rc::new(Cell::new(settings::view_flag(settings::LINE_NUMBERS))),
            ..State::default()
        };
        let this = Self::alloc(mtm).set_ivars(state);
        // NSObject's designated initializer takes no arguments.
        unsafe { msg_send![super(this), init] }
    }

    fn windows(&self) -> Vec<Rc<ReaderWindow>> {
        self.ivars().windows.borrow().clone()
    }

    fn window_for(&self, window: &NSWindow) -> Option<Rc<ReaderWindow>> {
        self.windows()
            .into_iter()
            .find(|ui| std::ptr::eq(&*ui.window, window))
    }

    /// The key (or main) viewer window, else any viewer window, else a new one.
    fn ui(&self) -> Rc<ReaderWindow> {
        let app = NSApplication::sharedApplication(self.mtm());
        [app.keyWindow(), app.mainWindow()]
            .into_iter()
            .flatten()
            .find_map(|window| self.window_for(&window))
            .or_else(|| self.windows().into_iter().next())
            .unwrap_or_else(|| self.new_window())
    }

    fn new_window(&self) -> Rc<ReaderWindow> {
        let state = self.ivars();
        let ui = Rc::new(ReaderWindow::new(
            self,
            state.settings.clone(),
            state.line_numbers.clone(),
        ));
        state.windows.borrow_mut().push(ui.clone());
        ui
    }

    /// The focused pane of the current window, where menu commands and opened files go.
    fn pane(&self) -> Rc<Pane> {
        self.ui().focused()
    }

    /// The pane holding the control that sent an action, focused; else the current pane.
    fn pane_for(&self, sender: Option<&AnyObject>) -> Rc<Pane> {
        let view = sender.and_then(|s| s.downcast_ref::<NSView>());
        let found = view.and_then(|view| {
            let window = view.window()?;
            let ui = self.window_for(&window)?;
            let pane = ui.pane_holding(view)?;
            ui.focus(&pane);
            Some(pane)
        });
        found.unwrap_or_else(|| self.pane())
    }

    /// The URL of the file open in the focused pane.
    fn open_url(&self) -> Option<Retained<NSURL>> {
        self.pane()
            .file
            .borrow()
            .as_ref()
            .map(|file| file.url.clone())
    }

    fn pane_showing(&self, web: &WKWebView) -> Option<Rc<Pane>> {
        self.windows()
            .iter()
            .flat_map(|ui| ui.panes())
            .find(|pane| pane.shows(web))
    }

    fn terminal(&self) -> &Retained<TerminalPane> {
        self.ivars().terminal.get_or_init(|| {
            let ui = self.ui();
            let (slot, behind) = ui.terminal_parts();
            TerminalPane::new(self.mtm(), ui.window.clone(), slot, behind)
        })
    }

    /// Opens a file dropped on the pane whose root is `target`.
    fn open_dropped(&self, info: &ProtocolObject<dyn NSDraggingInfo>, target: &NSView) -> bool {
        let Some(url) = dropped_file(info) else {
            return false;
        };
        let ui = target
            .window()
            .and_then(|window| self.window_for(&window))
            .unwrap_or_else(|| self.ui());
        // The file opens as a new tab in the pane it was dropped on.
        let pane = ui.pane_holding(target).unwrap_or_else(|| ui.focused());
        ui.focus(&pane);
        self.open_in(&pane, url)
    }

    /// 탭 끌기를 시작합니다.
    pub(super) fn start_tab_drag(&self, item: &NSView, index: usize) {
        let Some(source) = self.pane_holding_view(item) else {
            return;
        };
        *self.ivars().dragged_item.borrow_mut() = Some(item.retain());
        *self.ivars().tab_drag.borrow_mut() = Some(TabDrag { source, index });
    }

    /// 탭 끌기가 끝났습니다(놓았든 취소했든).
    pub(super) fn end_tab_drag(&self) {
        self.ivars().tab_drag.borrow_mut().take();
        for pane in self.windows().iter().flat_map(|ui| ui.panes()) {
            pane.show_drop_hint(None);
        }
    }

    pub(super) fn is_dragging_tab(&self) -> bool {
        self.ivars().tab_drag.borrow().is_some()
    }

    /// 탭 막대의 `at` 자리에 끌어 온 탭을 놓습니다.
    pub(super) fn drop_tab_in_bar(&self, strip: &NSView, at: usize) -> bool {
        let drag = self.ivars().tab_drag.borrow().clone();
        let (Some(drag), Some(target)) = (drag, self.pane_holding_view(strip)) else {
            return false;
        };
        self.move_tab(&drag.source, drag.index, &target, Some(at));
        true
    }

    /// 칸의 보기 영역 위에서 끄는 동안: 탭이면 놓일 곳을 보이고, 파일이면 열 수 있는지 봅니다.
    pub(super) fn drag_over(
        &self,
        info: &ProtocolObject<dyn NSDraggingInfo>,
        target: &NSView,
    ) -> NSDragOperation {
        if !self.is_dragging_tab() {
            return if dropped_file(info).is_some() {
                NSDragOperation::Copy
            } else {
                NSDragOperation::None
            };
        }
        let pane = self.pane_holding_view(target);
        let drop = pane.as_ref().and_then(|pane| self.content_drop_on(pane));
        for other in self.windows().iter().flat_map(|ui| ui.panes()) {
            let here = pane.as_ref().is_some_and(|pane| Rc::ptr_eq(pane, &other));
            other.show_drop_hint(drop.filter(|_| here));
        }
        if drop.is_some() {
            NSDragOperation::Move
        } else {
            NSDragOperation::None
        }
    }

    pub(super) fn drag_exited(&self, target: &NSView) {
        if let Some(pane) = self.pane_holding_view(target) {
            pane.show_drop_hint(None);
        }
    }

    /// 칸의 보기 영역에 놓았습니다: 탭이면 화면을 나누거나 그 칸으로 옮기고, 파일이면 엽니다.
    pub(super) fn perform_drop(
        &self,
        info: &ProtocolObject<dyn NSDraggingInfo>,
        target: &NSView,
    ) -> bool {
        let drag = self.ivars().tab_drag.borrow().clone();
        let Some(drag) = drag else {
            return self.open_dropped(info, target);
        };
        let Some(pane) = self.pane_holding_view(target) else {
            return false;
        };
        pane.show_drop_hint(None);
        match self.content_drop_on(&pane) {
            Some(tabs::ContentDrop::Split) => {
                let Some(ui) = self.window_for(pane.window()) else {
                    return false;
                };
                self.hide_terminal();
                let right = ui.add_pane(self);
                self.move_tab(&drag.source, drag.index, &right, None);
                true
            }
            Some(tabs::ContentDrop::Move) => {
                self.move_tab(&drag.source, drag.index, &pane, None);
                true
            }
            None => false,
        }
    }

    /// 끌고 있는 탭을 `target` 칸의 보기 영역에 놓으면 할 일.
    fn content_drop_on(&self, target: &Rc<Pane>) -> Option<tabs::ContentDrop> {
        let drag = self.ivars().tab_drag.borrow().clone()?;
        let ui = self.window_for(target.window())?;
        tabs::content_drop(
            Rc::ptr_eq(&drag.source, target),
            ui.is_split(),
            drag.source.tab_count(),
        )
    }

    /// `source`의 `index` 탭을 `target`의 `at` 자리(없으면 지금 탭 오른쪽)로 옮깁니다.
    /// 나눈 화면에서 탭을 모두 내보낸 칸은 닫습니다.
    fn move_tab(&self, source: &Rc<Pane>, index: usize, target: &Rc<Pane>, at: Option<usize>) {
        self.hide_terminal();
        if Rc::ptr_eq(source, target) {
            if let Some(at) = at {
                source.move_tab(index, at);
            }
            return;
        }
        let Some(tab) = source.take_tab(index) else {
            return;
        };
        target.put_tab(tab, at);
        if let Some(ui) = self.window_for(target.window()) {
            ui.focus(target);
        }
        if let Some(ui) = self.window_for(source.window()) {
            if source.tab_count() == 0 && ui.is_split() {
                ui.remove_pane(source);
            }
        }
    }

    /// `view`를 담은 칸. 포커스는 바꾸지 않습니다.
    fn pane_holding_view(&self, view: &NSView) -> Option<Rc<Pane>> {
        let window = view.window()?;
        self.window_for(&window)?.pane_holding(view)
    }

    /// 탭 막대에서 누른 탭을 보입니다.
    pub(super) fn select_tab(&self, item: &NSView, index: usize) {
        let pane = self.pane_for(Some(item));
        self.hide_terminal();
        pane.activate(index);
    }

    /// 탭 막대에서 닫기를 누른 탭을 닫습니다.
    pub(super) fn close_tab(&self, item: &NSView, index: usize) {
        let pane = self.pane_for(Some(item));
        pane.close_tab(index);
    }

    fn open(&self, url: Retained<NSURL>) -> bool {
        self.open_in(&self.pane(), url)
    }

    /// 파일을 `pane`의 새 탭으로 엽니다. 이미 연 파일이면 그 탭으로 갑니다.
    fn open_in(&self, pane: &Pane, url: Retained<NSURL>) -> bool {
        if let Some(index) = pane.tab_for(&url) {
            self.hide_terminal();
            pane.activate(index);
            pane.window().makeKeyAndOrderFront(None);
            return true;
        }
        let name = url.lastPathComponent().unwrap_or_default();
        match OpenFile::open(url) {
            Ok(file) => {
                // 파일을 열면 터미널 대신 파일 보기를 보여 줍니다.
                if let Some(terminal) = self.ivars().terminal.get() {
                    terminal.hide();
                }
                if file
                    .url
                    .to_file_path()
                    .is_some_and(|p| file::belongs_in_recents(&p))
                {
                    NSDocumentController::sharedDocumentController(self.mtm())
                        .noteNewRecentDocumentURL(&file.url);
                }
                pane.add_tab(file);
                pane.window().makeKeyAndOrderFront(None);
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

    /// ⌘W: closes the focused pane's current tab; an empty split pane closes next, and then
    /// the window.
    fn close_document(&self) {
        let ui = self.ui();
        let pane = ui.focused();
        if let Some(index) = pane.active_tab() {
            self.hide_terminal();
            pane.close_tab(index);
        } else if ui.is_split() {
            ui.remove_pane(&pane);
        } else {
            ui.window.performClose(None);
        }
    }

    /// Find works on the file view, so the terminal makes way for it.
    fn hide_terminal(&self) {
        if let Some(terminal) = self.ivars().terminal.get().filter(|t| t.is_visible()) {
            terminal.hide();
        }
    }

    /// Leaves the terminal and the preview for text (or hex) so find has something visible to
    /// search. False with no file.
    fn switch_off_preview(&self) -> bool {
        let pane = self.pane();
        let current = pane.file.borrow();
        let Some(file) = current.as_ref() else {
            return false;
        };
        self.hide_terminal();
        if pane.mode() == Mode::Preview {
            pane.display(file, Mode::Text);
        }
        true
    }

    /// Moves to the next or previous match of the find bar's text anywhere in the file.
    /// Asks for a 1-based line number; `None` when cancelled or not a number.
    fn ask_line(&self, first: u64) -> Option<u64> {
        let s = strings();
        let field =
            objc2_app_kit::NSTextField::textFieldWithString(&NSString::from_str(""), self.mtm());
        field.setFrameSize(objc2_foundation::NSSize::new(200.0, 24.0));
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str(s.go_to_line.trim_end_matches('…')));
        alert.setInformativeText(&NSString::from_str(&(s.go_to_line_info)(first)));
        alert.addButtonWithTitle(&NSString::from_str(s.ok));
        alert.addButtonWithTitle(&NSString::from_str(s.cancel));
        alert.setAccessoryView(Some(&field));
        alert.window().setInitialFirstResponder(Some(&field));
        if alert.runModal() != NSAlertFirstButtonReturn {
            return None;
        }
        field
            .stringValue()
            .to_string()
            .trim()
            .parse()
            .ok()
            .filter(|&n| n > 0)
    }

    fn find_step(&self, forward: bool) {
        let query = unsafe {
            NSPasteboard::pasteboardWithName(NSPasteboardNameFind)
                .stringForType(NSPasteboardTypeString)
        }
        .map(|s| s.to_string())
        .unwrap_or_default();
        if query.is_empty() {
            if self.switch_off_preview() {
                self.pane().show_find_bar();
            }
            return;
        }
        let ui = self.pane();
        let mut current = ui.file.borrow_mut();
        let Some(file) = current.as_mut() else { return };
        // The find bar ignores case by default, so ⌘G does too.
        match file.find(&query, forward, true) {
            Ok(Some(at)) => {
                self.hide_terminal();
                let mode = match ui.mode() {
                    Mode::Preview => Mode::Text,
                    mode => mode,
                };
                ui.display(file, mode);
                if ui.mode() == Mode::Text {
                    ui.select_match(file, at, &query);
                }
            }
            Ok(None) => NSBeep(),
            Err(err) => {
                drop(current);
                self.alert(strings().cannot_open_page, &error_text(&err));
            }
        }
    }

    /// Rereads the open file when it changed on disk, keeping the view and the page.
    fn reload_if_changed(&self) {
        for pane in self.windows().iter().flat_map(|ui| ui.panes()) {
            Self::reload_pane(&pane);
        }
    }

    fn reload_pane(pane: &Pane) {
        let mut current = pane.file.borrow_mut();
        let Some(old) = current.as_ref().filter(|file| file.changed_on_disk()) else {
            return;
        };
        // A file that can no longer be read keeps its last contents on screen.
        let Ok(mut file) = OpenFile::open(old.url.clone()) else {
            return;
        };
        file.choose_encoding(old.chosen_encoding());
        let page = old.page_number().min(file.page_count());
        if page > 1 && file.go_to(page).is_err() {
            return;
        }
        pane.reloaded(&file);
        *current = Some(file);
    }

    fn navigate(&self, ui: &Pane, number: impl FnOnce(&OpenFile) -> Option<u64>) {
        let mut current = ui.file.borrow_mut();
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

    /// Lists the menu bar's shortcuts in a scrolling panel, shortcut first, then the command.
    fn show_shortcuts(&self) {
        let mtm = self.mtm();
        let list = menu::shortcut_list(&NSApplication::sharedApplication(mtm));
        let scroll = objc2_app_kit::NSTextView::scrollableTextView(mtm);
        scroll.setFrameSize(objc2_foundation::NSSize::new(380.0, 420.0));
        scroll.setBorderType(objc2_app_kit::NSBorderType::NoBorder);
        if let Some(text) = scroll
            .documentView()
            .and_then(|view| view.downcast::<objc2_app_kit::NSTextView>().ok())
        {
            text.setEditable(false);
            text.setDrawsBackground(false);
            let style = objc2_app_kit::NSMutableParagraphStyle::new();
            // One stop past the longest shortcut, so the command names line up.
            style.setTabStops(Some(&NSArray::new()));
            style.setDefaultTabInterval(64.0);
            style.setLineSpacing(3.0);
            text.setDefaultParagraphStyle(Some(&style));
            text.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(13.0)));
            text.setString(&NSString::from_str(&list));
        }
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(strings().keyboard_shortcuts));
        alert.addButtonWithTitle(&NSString::from_str(strings().ok));
        alert.setAccessoryView(Some(&scroll));
        alert.runModal();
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
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new(pty::EXEC_ARG)) {
        return pty_exec::run(args);
    }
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

/// Encodings offered in View > Text Encoding, after "Automatic".
pub(super) const ENCODINGS: [Encoding; 4] = [
    Encoding::Utf8,
    Encoding::Utf16Le,
    Encoding::Utf16Be,
    Encoding::Cp949,
];

fn encoding_tag(encoding: Encoding) -> isize {
    ENCODINGS
        .iter()
        .position(|&e| e == encoding)
        .map_or(0, |i| i as isize + 1)
}

/// The first non-folder file URL on a drag's pasteboard.
pub(super) fn dropped_file(info: &ProtocolObject<dyn NSDraggingInfo>) -> Option<Retained<NSURL>> {
    // NSURL is a pasteboard-readable class; no reading options are needed for file URLs.
    let items = unsafe {
        info.draggingPasteboard()
            .readObjectsForClasses_options(&NSArray::from_slice(&[NSURL::class()]), None)
    }?;
    let urls: Vec<Retained<NSURL>> = items
        .iter()
        .filter_map(|item| item.downcast::<NSURL>().ok())
        .filter(|url| url.isFileURL())
        .collect();
    // Asks the disk, so a symlinked folder without a trailing slash still counts as a folder.
    let folders: Vec<bool> = urls
        .iter()
        .map(|url| url.to_file_path().is_none_or(|path| path.is_dir()))
        .collect();
    file::first_openable(&folders).map(|i| urls[i].clone())
}
