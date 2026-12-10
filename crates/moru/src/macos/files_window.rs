//! 원격 파일 목록 창. sftp는 별도 스레드에서 실행하고 타이머로 결과를 받습니다.
use super::sftp::{self, Change, Entry, Kind, Listing};
use super::ssh::Host;
use super::ssh_editor::symbol_button;
use super::strings::strings;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationDelegate, NSBackingStoreType,
    NSButton, NSColor, NSControlSize, NSControlTextEditingDelegate, NSEventModifierFlags, NSFont,
    NSImage, NSImageView, NSLayoutAttribute, NSLayoutConstraintOrientation, NSLineBreakMode,
    NSModalResponseOK, NSOpenPanel, NSProgressIndicator, NSProgressIndicatorStyle, NSSavePanel,
    NSScrollView, NSStackView, NSTableCellView, NSTableColumn, NSTableView, NSTableViewDataSource,
    NSTableViewDelegate, NSTableViewStyle, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    ns_string, NSArray, NSByteCountFormatter, NSByteCountFormatterCountStyle, NSIndexSet,
    NSInteger, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSTimer,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::io;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ROW_HEIGHT: f64 = 42.0;
/// 이보다 큰 파일은 열기 전에 확인합니다.
const LARGE_FILE: u64 = 100 * 1024 * 1024;
/// 터미널에서 비밀번호 등을 입력할 시간을 감안한 접속 대기 시간.
const CONNECT_WAIT: Duration = Duration::from_secs(180);

/// 작업 스레드가 보내는 결과.
enum Event {
    Listed(io::Result<Listing>),
    Fetched(io::Result<String>),
    Changed(io::Result<()>),
    /// 터미널 접속이 성공했고 SFTP 목록을 읽었습니다.
    Connected(Host, Listing),
    /// 접속이 확인되지 않았거나 SFTP를 지원하지 않습니다.
    GaveUp,
}

struct Views {
    window: Retained<NSWindow>,
    path: Retained<NSTextField>,
    table: Retained<NSTableView>,
    status: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    /// 작업 중에는 끄는 버튼.
    always: Vec<Retained<NSButton>>,
    /// 항목을 골라야 하는 버튼.
    on_selection: Vec<Retained<NSButton>>,
}

pub(super) struct State {
    views: OnceCell<Views>,
    host: RefCell<Option<Host>>,
    path: RefCell<String>,
    entries: RefCell<Vec<Entry>>,
    sender: Sender<(u64, Event)>,
    receiver: Receiver<(u64, Event)>,
    /// 서버를 바꾸면 늘려서 이전 작업의 결과를 버립니다.
    generation: Cell<u64>,
    busy: Cell<bool>,
    /// 결과를 기다리는 스레드 수. 0이면 타이머를 멈춥니다.
    pending: Cell<usize>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

define_class!(
    // NSObject에는 하위 클래스가 지켜야 할 조건이 없고, AppKit은 메인 스레드에서 호출합니다.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    pub(super) struct FilesWindow;

    unsafe impl NSObjectProtocol for FilesWindow {}

    unsafe impl NSTableViewDataSource for FilesWindow {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _: &NSTableView) -> NSInteger {
            self.ivars().entries.borrow().len() as NSInteger
        }
    }

    unsafe impl NSControlTextEditingDelegate for FilesWindow {}

    unsafe impl NSTableViewDelegate for FilesWindow {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn row_view(
            &self,
            _: &NSTableView,
            _: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            self.make_row(row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _: &NSNotification) {
            self.update_buttons();
        }
    }

    impl FilesWindow {
        #[unsafe(method(poll:))]
        fn poll(&self, _: &NSTimer) {
            self.receive();
        }

        #[unsafe(method(openEntry:))]
        fn open_entry(&self, _: Option<&AnyObject>) {
            self.open_selected();
        }

        #[unsafe(method(goUp:))]
        fn go_up(&self, _: Option<&AnyObject>) {
            let path = sftp::parent(&self.ivars().path.borrow());
            self.load(path);
        }

        #[unsafe(method(refreshFiles:))]
        fn refresh(&self, _: Option<&AnyObject>) {
            let path = self.ivars().path.borrow().clone();
            self.load(path);
        }

        #[unsafe(method(uploadFiles:))]
        fn upload(&self, _: Option<&AnyObject>) {
            self.choose_upload();
        }

        #[unsafe(method(newFolder:))]
        fn new_folder(&self, _: Option<&AnyObject>) {
            let s = strings();
            if let Some(name) = self.ask_name(s.files_new_folder, "") {
                let path = sftp::join(&self.ivars().path.borrow(), &name);
                self.change(vec![Change::MakeFolder(path)]);
            }
        }

        #[unsafe(method(downloadEntry:))]
        fn download(&self, _: Option<&AnyObject>) {
            self.choose_download();
        }

        #[unsafe(method(renameEntry:))]
        fn rename(&self, _: Option<&AnyObject>) {
            let Some(entry) = self.selected() else { return };
            let s = strings();
            if let Some(name) = self.ask_name(s.files_rename, &entry.name) {
                let folder = self.ivars().path.borrow().clone();
                self.change(vec![Change::Rename {
                    from: sftp::join(&folder, &entry.name),
                    to: sftp::join(&folder, &name),
                }]);
            }
        }

        #[unsafe(method(deleteEntry:))]
        fn delete(&self, _: Option<&AnyObject>) {
            let Some(entry) = self.selected() else { return };
            let s = strings();
            let message = if entry.kind == Kind::Folder {
                s.files_delete_folder
            } else {
                s.files_delete_file
            };
            if !self.confirm(&(s.files_delete_title)(&entry.name), message, s.delete) {
                return;
            }
            let path = sftp::join(&self.ivars().path.borrow(), &entry.name);
            self.change(vec![if entry.kind == Kind::Folder {
                Change::RemoveFolder(path)
            } else {
                Change::RemoveFile(path)
            }]);
        }
    }
);

impl FilesWindow {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let (sender, receiver) = channel();
        let this = Self::alloc(mtm).set_ivars(State {
            views: OnceCell::new(),
            host: RefCell::default(),
            path: RefCell::default(),
            entries: RefCell::default(),
            sender,
            receiver,
            generation: Cell::new(0),
            busy: Cell::new(false),
            pending: Cell::new(0),
            timer: RefCell::default(),
        });
        // NSObject의 지정 초기화 메서드는 인자가 없습니다.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let views = this.build();
        let _ = this.ivars().views.set(views);
        this
    }

    /// 창을 열고 접속 직후의 폴더를 읽습니다. 터미널 연결이 없으면 직접 접속합니다.
    pub fn browse(&self, host: Host) {
        self.switch_to(host);
        self.load(String::new());
    }

    /// 터미널 접속이 성공하고 SFTP를 쓸 수 있으면 목록 창을 엽니다.
    pub fn watch(&self, host: Host) {
        self.spawn(move || {
            let started = Instant::now();
            while started.elapsed() < CONNECT_WAIT {
                std::thread::sleep(Duration::from_secs(1));
                if sftp::is_connected(&host) {
                    return match sftp::list(&host, "") {
                        Ok(listing) => Event::Connected(host, listing),
                        Err(_) => Event::GaveUp,
                    };
                }
            }
            Event::GaveUp
        });
    }

    fn views(&self) -> &Views {
        self.ivars().views.get().expect("new에서 만듭니다")
    }

    fn switch_to(&self, host: Host) {
        let state = self.ivars();
        state.generation.set(state.generation.get() + 1);
        let views = self.views();
        views
            .window
            .setTitle(&NSString::from_str(&(strings().files_title)(host.title())));
        *state.host.borrow_mut() = Some(host);
        state.path.borrow_mut().clear();
        views.path.setStringValue(ns_string!(""));
        self.show_entries(Vec::new());
        self.set_busy(None);
        views.window.makeKeyAndOrderFront(None);
        views.window.makeFirstResponder(Some(&views.table));
    }

    fn spawn(&self, job: impl FnOnce() -> Event + Send + 'static) {
        let state = self.ivars();
        let (sender, generation) = (state.sender.clone(), state.generation.get());
        std::thread::spawn(move || {
            // 받는 쪽은 앱이 끝날 때만 사라집니다.
            let _ = sender.send((generation, job()));
        });
        state.pending.set(state.pending.get() + 1);
        if state.timer.borrow().is_none() {
            // 대상인 이 객체는 poll:을 구현합니다.
            let timer = unsafe {
                NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                    0.15,
                    self,
                    sel!(poll:),
                    None,
                    true,
                )
            };
            *state.timer.borrow_mut() = Some(timer);
        }
    }

    fn receive(&self) {
        let state = self.ivars();
        while let Ok((generation, event)) = state.receiver.try_recv() {
            state.pending.set(state.pending.get().saturating_sub(1));
            // 접속 알림은 서버를 바꾼 것과 무관합니다.
            if let Event::Connected(host, listing) = event {
                self.switch_to(host);
                self.show_listing(listing);
            } else if generation == state.generation.get() {
                self.handle(event);
            }
        }
        if state.pending.get() == 0 {
            if let Some(timer) = state.timer.borrow_mut().take() {
                timer.invalidate();
            }
        }
    }

    fn handle(&self, event: Event) {
        let s = strings();
        match event {
            Event::Listed(Ok(listing)) => {
                self.set_busy(None);
                self.show_listing(listing);
            }
            Event::Listed(Err(error)) => {
                self.set_busy(None);
                self.alert(s.files_cannot_list, &format!("{error}\n\n{}", s.files_hint));
            }
            Event::Fetched(result) => {
                self.set_busy(None);
                match result {
                    Ok(path) => self.open_locally(&path),
                    Err(error) => self.alert(s.files_failed, &error.to_string()),
                }
            }
            Event::Changed(result) => {
                self.set_busy(None);
                if let Err(error) = result {
                    self.alert(s.files_failed, &error.to_string());
                }
                // 일부만 성공했을 수 있으므로 항상 다시 읽습니다.
                let path = self.ivars().path.borrow().clone();
                self.load(path);
            }
            Event::Connected(..) | Event::GaveUp => {}
        }
    }

    /// 한 번에 한 작업만 합니다.
    fn start(&self, status: &str, job: impl FnOnce(Host) -> Event + Send + 'static) {
        if self.ivars().busy.get() {
            return;
        }
        let Some(host) = self.ivars().host.borrow().clone() else {
            return;
        };
        self.set_busy(Some(status));
        self.spawn(move || job(host));
    }

    fn load(&self, path: String) {
        self.start(strings().files_loading, move |host| {
            Event::Listed(sftp::list(&host, &path))
        });
    }

    fn change(&self, changes: Vec<Change>) {
        self.start(strings().files_working, move |host| {
            Event::Changed(sftp::apply(&host, &changes))
        });
    }

    fn set_busy(&self, status: Option<&str>) {
        let views = self.views();
        self.ivars().busy.set(status.is_some());
        views
            .status
            .setStringValue(&NSString::from_str(status.unwrap_or_default()));
        // 애니메이션 시작과 중지는 인자를 쓰지 않습니다.
        unsafe {
            if status.is_some() {
                views.spinner.startAnimation(None);
            } else {
                views.spinner.stopAnimation(None);
            }
        }
        self.update_buttons();
    }

    fn update_buttons(&self) {
        let Some(views) = self.ivars().views.get() else {
            return;
        };
        let idle = !self.ivars().busy.get();
        for button in &views.always {
            button.setEnabled(idle);
        }
        let selected = views.table.selectedRow() >= 0;
        for button in &views.on_selection {
            button.setEnabled(idle && selected);
        }
    }

    fn show_listing(&self, listing: Listing) {
        let views = self.views();
        let changed = *self.ivars().path.borrow() != listing.path;
        // 같은 폴더를 다시 읽으면 고른 항목을 유지합니다.
        let keep = self.selected().filter(|_| !changed).map(|e| e.name);
        let index = keep.and_then(|name| listing.entries.iter().position(|e| e.name == name));
        views
            .path
            .setStringValue(&NSString::from_str(&listing.path));
        *self.ivars().path.borrow_mut() = listing.path;
        let empty = listing.entries.is_empty();
        self.show_entries(listing.entries);
        if empty {
            views
                .status
                .setStringValue(&NSString::from_str(strings().files_empty));
        } else {
            let index = index.unwrap_or(0);
            views.table.selectRowIndexes_byExtendingSelection(
                &NSIndexSet::indexSetWithIndex(index),
                false,
            );
            views.table.scrollRowToVisible(index as NSInteger);
        }
    }

    fn show_entries(&self, entries: Vec<Entry>) {
        *self.ivars().entries.borrow_mut() = entries;
        self.views().table.reloadData();
        self.update_buttons();
    }

    fn selected(&self) -> Option<Entry> {
        let row = usize::try_from(self.views().table.selectedRow()).ok()?;
        self.ivars().entries.borrow().get(row).cloned()
    }

    fn open_selected(&self) {
        let Some(entry) = self.selected() else { return };
        let remote = sftp::join(&self.ivars().path.borrow(), &entry.name);
        let s = strings();
        match entry.kind {
            Kind::Folder => self.load(remote),
            Kind::Other => self.alert(s.files_failed, s.files_special),
            Kind::File | Kind::Link => {
                if entry.size > LARGE_FILE
                    && !self.confirm(
                        &(s.files_large_title)(&entry.name),
                        &byte_text(entry.size),
                        s.files_open,
                    )
                {
                    return;
                }
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                let link = entry.kind == Kind::Link;
                self.start(s.files_fetching, move |host| {
                    // 폴더를 가리키는 링크는 폴더처럼 엽니다.
                    if link {
                        if let Ok(listing) = sftp::list(&host, &remote) {
                            return Event::Listed(Ok(listing));
                        }
                    }
                    Event::Fetched(sftp::cache_path(&entry.name, stamp).and_then(|local| {
                        sftp::apply(
                            &host,
                            &[Change::Download {
                                remote,
                                local: local.clone(),
                            }],
                        )
                        .map(|()| local)
                    }))
                });
            }
        }
    }

    /// 내려받은 파일을 Moru의 파일 보기로 엽니다.
    fn open_locally(&self, path: &str) {
        let app = NSApplication::sharedApplication(self.mtm());
        if let Some(delegate) = app.delegate() {
            delegate.application_openFile(&app, &NSString::from_str(path));
        }
    }

    fn choose_upload(&self) {
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(true);
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let folder = self.ivars().path.borrow().clone();
        let s = strings();
        let mut changes = Vec::new();
        let mut replaced = Vec::new();
        for url in panel.URLs().iter() {
            let Some(local) = url.path().map(|p| p.to_string()) else {
                continue;
            };
            let Some(name) = Path::new(&local).file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let name = composed(name);
            let name = name.as_str();
            match self.kind_of(name) {
                // 폴더 이름으로 올리면 그 안에 들어가므로 막습니다.
                Some(Kind::Folder) => return self.alert(s.files_failed, &(s.files_exists)(name)),
                Some(_) => replaced.push(name.to_owned()),
                None => {}
            }
            changes.push(Change::Upload {
                remote: sftp::join(&folder, name),
                local,
            });
        }
        if !replaced.is_empty()
            && !self.confirm(s.files_replace_title, &replaced.join(", "), s.files_replace)
        {
            return;
        }
        if !changes.is_empty() {
            self.change(changes);
        }
    }

    fn choose_download(&self) {
        let Some(entry) = self.selected() else { return };
        let panel = NSSavePanel::savePanel(self.mtm());
        panel.setNameFieldStringValue(&NSString::from_str(&entry.name));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let Some(local) = panel.URL().and_then(|url| url.path()) else {
            return;
        };
        let local = local.to_string();
        // 있는 폴더로 내려받으면 그 안에 섞이므로 막습니다.
        if Path::new(&local).is_dir() {
            let s = strings();
            return self.alert(s.files_failed, &(s.files_exists)(&local));
        }
        let remote = sftp::join(&self.ivars().path.borrow(), &entry.name);
        self.start(strings().files_fetching, move |host| {
            Event::Changed(sftp::apply(&host, &[Change::Download { remote, local }]))
        });
    }

    fn kind_of(&self, name: &str) -> Option<Kind> {
        self.ivars()
            .entries
            .borrow()
            .iter()
            .find(|e| composed(&e.name) == composed(name))
            .map(|e| e.kind)
    }

    /// 이름을 입력받습니다. 서버의 덮어쓰기를 막기 위해 이미 있는 이름은 거절합니다.
    fn ask_name(&self, title: &str, current: &str) -> Option<String> {
        if self.ivars().busy.get() {
            return None;
        }
        let s = strings();
        let field = NSTextField::textFieldWithString(&NSString::from_str(current), self.mtm());
        field.setFrameSize(NSSize::new(280.0, 24.0));
        let alert = self.alert_box(title, "");
        alert.addButtonWithTitle(&NSString::from_str(s.ok));
        alert.addButtonWithTitle(&NSString::from_str(s.cancel));
        alert.setAccessoryView(Some(&field));
        alert.window().setInitialFirstResponder(Some(&field));
        if alert.runModal() != NSAlertFirstButtonReturn {
            return None;
        }
        let name = composed(&field.stringValue().to_string());
        if name == current {
            return None;
        }
        if !sftp::valid_name(&name) {
            self.alert(s.files_failed, s.files_bad_name);
            return None;
        }
        if self.kind_of(&name).is_some() {
            self.alert(s.files_failed, &(s.files_exists)(&name));
            return None;
        }
        Some(name)
    }

    fn alert_box(&self, title: &str, message: &str) -> Retained<NSAlert> {
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(message));
        alert
    }

    fn alert(&self, title: &str, message: &str) {
        let alert = self.alert_box(title, message);
        alert.addButtonWithTitle(&NSString::from_str(strings().ok));
        alert.runModal();
    }

    fn confirm(&self, title: &str, message: &str, action: &str) -> bool {
        let alert = self.alert_box(title, message);
        alert.addButtonWithTitle(&NSString::from_str(action));
        alert.addButtonWithTitle(&NSString::from_str(strings().cancel));
        alert.runModal() == NSAlertFirstButtonReturn
    }

    fn make_row(&self, row: NSInteger) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let entries = self.ivars().entries.borrow();
        let entry = entries.get(usize::try_from(row).ok()?)?;
        let label = |text: &str, size: f64, color: &NSColor| {
            let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
            label.setFont(Some(&NSFont::systemFontOfSize(size)));
            label.setTextColor(Some(color));
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
            label.setContentCompressionResistancePriority_forOrientation(
                250.0,
                NSLayoutConstraintOrientation::Horizontal,
            );
            label
        };
        let (symbol, tint) = match entry.kind {
            Kind::Folder => ("folder.fill", NSColor::controlAccentColor()),
            Kind::Link => ("arrowshape.turn.up.right", NSColor::secondaryLabelColor()),
            Kind::File | Kind::Other => ("doc", NSColor::secondaryLabelColor()),
        };
        let icon = NSImageView::new(mtm);
        icon.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(symbol),
                None,
            )
            .as_deref(),
        );
        icon.setContentTintColor(Some(&tint));
        let name = label(&entry.name, 13.0, &NSColor::labelColor());
        let meta = if entry.kind == Kind::File {
            format!("{} · {}", byte_text(entry.size), entry.modified)
        } else {
            entry.modified.clone()
        };
        let meta = label(&meta, 11.0, &NSColor::secondaryLabelColor());
        let permissions = label(&entry.permissions, 10.0, &NSColor::tertiaryLabelColor());
        permissions.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(10.0, 0.0)));
        let text =
            NSStackView::stackViewWithViews(&NSArray::<NSView>::from_slice(&[&name, &meta]), mtm);
        text.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        text.setAlignment(NSLayoutAttribute::Leading);
        text.setSpacing(1.0);

        // NSTableCellView는 선택된 줄의 글자색을 알아서 바꿉니다.
        let cell = NSTableCellView::new(mtm);
        for view in [&icon as &NSView, &text, &permissions] {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            cell.addSubview(view);
            view.centerYAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor())
                .setActive(true);
        }
        for constraint in [
            icon.leadingAnchor()
                .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
            icon.widthAnchor().constraintEqualToConstant(22.0),
            text.leadingAnchor()
                .constraintEqualToAnchor_constant(&icon.trailingAnchor(), 8.0),
            permissions
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -2.0),
        ] {
            constraint.setActive(true);
        }
        text.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&permissions.leadingAnchor(), -10.0)
            .setActive(true);
        Some(Retained::into_super(cell))
    }

    fn build(&self) -> Views {
        let mtm = self.mtm();
        let s = strings();
        // 창은 이 객체가 닫은 뒤에도 계속 보관합니다.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(620.0, 480.0)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setContentMinSize(NSSize::new(480.0, 320.0));
        window.center();

        let command = NSEventModifierFlags::Command;
        let icon = |symbol: &str, hint: &str, action: Sel, key: &str| {
            let button = symbol_button(self, mtm, symbol, hint, action);
            button.setBordered(false);
            button.setKeyEquivalent(&NSString::from_str(key));
            button.setKeyEquivalentModifierMask(command);
            button
                .widthAnchor()
                .constraintEqualToConstant(28.0)
                .setActive(true);
            button
        };
        // U+F700은 위쪽 화살표, U+0008은 Delete(⌫) 키입니다.
        let up = icon("arrow.up", s.files_up, sel!(goUp:), "\u{f700}");
        let refresh = icon("arrow.clockwise", s.files_refresh, sel!(refreshFiles:), "r");
        let upload = icon(
            "square.and.arrow.up",
            s.files_upload,
            sel!(uploadFiles:),
            "u",
        );
        let folder = icon(
            "folder.badge.plus",
            s.files_new_folder,
            sel!(newFolder:),
            "n",
        );
        let download = icon(
            "square.and.arrow.down",
            s.files_download,
            sel!(downloadEntry:),
            "s",
        );
        let rename = icon("pencil", s.files_rename, sel!(renameEntry:), "e");
        let delete = icon("trash", s.files_delete, sel!(deleteEntry:), "\u{8}");
        // 대상인 이 객체는 openEntry:를 구현합니다.
        let open = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(s.files_open),
                Some(self),
                Some(sel!(openEntry:)),
                mtm,
            )
        };
        open.setKeyEquivalent(ns_string!("\r"));
        open.setControlSize(NSControlSize::Large);

        let path = NSTextField::labelWithString(&NSString::new(), mtm);
        path.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
        path.setSelectable(true);
        path.setContentCompressionResistancePriority_forOrientation(
            250.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        let spacer = || {
            let spacer = NSView::new(mtm);
            spacer.setContentHuggingPriority_forOrientation(
                1.0,
                NSLayoutConstraintOrientation::Horizontal,
            );
            spacer
        };
        let row = |views: &[&NSView]| {
            let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
            stack.setSpacing(6.0);
            stack
        };
        let header = row(&[&up, &path, &spacer(), &refresh]);

        let table = NSTableView::new(mtm);
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("file"));
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setRowHeight(ROW_HEIGHT);
        table.setStyle(NSTableViewStyle::Inset);
        // 데이터 소스, 대리자, 대상은 이 객체이고 선택자는 위에서 구현했습니다.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(self));
            table.setDoubleAction(Some(sel!(openEntry:)));
        }
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setDocumentView(Some(&table));

        let spinner = NSProgressIndicator::new(mtm);
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setDisplayedWhenStopped(false);
        let status = NSTextField::labelWithString(&NSString::new(), mtm);
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let footer = row(&[
            &upload,
            &folder,
            &spacer(),
            &spinner,
            &status,
            &spacer(),
            &download,
            &rename,
            &delete,
            &open,
        ]);

        let root = window.contentView().expect("NSWindow content view");
        for (view, inset) in [(&header as &NSView, 10.0), (&scroll, 0.0), (&footer, 12.0)] {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            root.addSubview(view);
            view.leadingAnchor()
                .constraintEqualToAnchor_constant(&root.leadingAnchor(), inset)
                .setActive(true);
            view.trailingAnchor()
                .constraintEqualToAnchor_constant(&root.trailingAnchor(), -inset)
                .setActive(true);
        }
        for constraint in [
            header
                .topAnchor()
                .constraintEqualToAnchor_constant(&root.topAnchor(), 10.0),
            scroll
                .topAnchor()
                .constraintEqualToAnchor_constant(&header.bottomAnchor(), 8.0),
            footer
                .topAnchor()
                .constraintEqualToAnchor_constant(&scroll.bottomAnchor(), 10.0),
            footer
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&root.bottomAnchor(), -10.0),
        ] {
            constraint.setActive(true);
        }

        Views {
            window,
            path,
            table,
            status,
            spinner,
            always: vec![up, refresh, upload, folder],
            on_selection: vec![download, rename, delete, open],
        }
    }
}

/// macOS가 자모를 분리해 돌려준 이름(NFD)을 조합형(NFC)으로 바꿉니다.
/// 그대로 올리면 다른 운영체제의 서버에서 한글 이름이 깨져 보입니다.
fn composed(name: &str) -> String {
    NSString::from_str(name)
        .precomposedStringWithCanonicalMapping()
        .to_string()
}

fn byte_text(size: u64) -> String {
    NSByteCountFormatter::stringFromByteCount_countStyle(
        i64::try_from(size).unwrap_or(i64::MAX),
        NSByteCountFormatterCountStyle::File,
    )
    .to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn composes_decomposed_hangul() {
        assert_eq!(super::composed("\u{1112}\u{1161}\u{11ab}.txt"), "한.txt");
    }
}
