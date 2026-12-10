//! ⇧⌘K로 여는 SSH 접속 목록 창. 추가와 편집은 이 창에 붙는 시트에서 합니다.
use super::files_sidebar::FilesSidebar;
use super::ssh::{self, Host, SecretChange};
use super::ssh_card;
use super::ssh_editor::{symbol_button, Editor};
use super::strings::strings;
use super::terminal_pane::TerminalPane;
use super::{sftp, ssh_store, terminal};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSBackingStoreType, NSButton, NSColor, NSControl,
    NSControlSize, NSControlTextEditingDelegate, NSEventModifierFlags, NSImageSymbolConfiguration,
    NSModalResponseOK, NSOpenPanel, NSScrollView, NSSearchField, NSSearchFieldDelegate, NSShadow,
    NSStackView, NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate,
    NSTableViewSelectionHighlightStyle, NSTableViewStyle, NSTextField, NSTextFieldDelegate,
    NSTextView, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    ns_string, NSArray, NSEdgeInsets, NSIndexSet, NSInteger, NSNotification, NSObject,
    NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};
use std::cell::{OnceCell, RefCell};
use std::time::{SystemTime, UNIX_EPOCH};

const WIDTH: f64 = 480.0;
/// 떠 있는 추가 버튼의 지름.
const FAB: f64 = 46.0;

struct Views {
    window: Retained<NSWindow>,
    search: Retained<NSSearchField>,
    table: Retained<NSTableView>,
    empty: Retained<NSTextField>,
}

#[derive(Default)]
pub(super) struct State {
    views: OnceCell<Views>,
    /// 지금 표에 보이는 항목.
    rows: RefCell<Vec<Host>>,
    /// 펼친 카드의 항목 식별자. 한 번에 하나만 펼칩니다.
    expanded: RefCell<Option<String>>,
    files: OnceCell<Retained<FilesSidebar>>,
    terminal: OnceCell<Retained<TerminalPane>>,
    /// 열려 있는 편집 시트.
    editor: RefCell<Option<Editor>>,
}

define_class!(
    // NSObject에는 하위 클래스가 지켜야 할 조건이 없고, AppKit은 메인 스레드에서 호출합니다.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    pub(super) struct SshWindow;

    unsafe impl NSObjectProtocol for SshWindow {}

    unsafe impl NSTableViewDataSource for SshWindow {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _: &NSTableView) -> NSInteger {
            self.ivars().rows.borrow().len() as NSInteger
        }
    }

    unsafe impl NSTableViewDelegate for SshWindow {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn row_view(
            &self,
            _: &NSTableView,
            _: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            self.make_row(row)
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn row_height(&self, _: &NSTableView, row: NSInteger) -> f64 {
            self.height_of(row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _: &NSNotification) {
            self.highlight_selection();
        }
    }

    unsafe impl NSControlTextEditingDelegate for SshWindow {
        #[unsafe(method(controlTextDidChange:))]
        fn query_changed(&self, _: &NSNotification) {
            self.reload(None);
        }

        // 검색창에 포커스를 둔 채 방향키로 고르고 펼치며 Return으로 접속합니다.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _: &NSControl, text: &NSTextView, command: Sel) -> bool {
            self.handle_key(text, command)
        }
    }

    unsafe impl NSTextFieldDelegate for SshWindow {}
    unsafe impl NSSearchFieldDelegate for SshWindow {}

    impl SshWindow {
        #[unsafe(method(connectHost:))]
        fn connect(&self, _: Option<&AnyObject>) {
            self.connect_selected();
        }

        // 카드 안의 버튼은 먼저 그 카드를 고른 뒤 동작합니다.
        #[unsafe(method(toggleCard:))]
        fn toggle_card(&self, sender: &NSView) {
            if self.select_card(sender) {
                let expand = !self.is_expanded();
                self.set_expanded(expand);
            }
        }

        #[unsafe(method(connectCard:))]
        fn connect_card(&self, sender: &NSView) {
            if self.select_card(sender) {
                self.connect_selected();
            }
        }

        #[unsafe(method(filesCard:))]
        fn files_card(&self, sender: &NSView) {
            if self.select_card(sender) {
                self.browse_selected();
            }
        }

        #[unsafe(method(editCard:))]
        fn edit_card(&self, sender: &NSView) {
            if self.select_card(sender) {
                self.edit_selected();
            }
        }

        #[unsafe(method(deleteCard:))]
        fn delete_card(&self, sender: &NSView) {
            if self.select_card(sender) {
                self.delete_selected();
            }
        }

        #[unsafe(method(browseHost:))]
        fn browse(&self, _: Option<&AnyObject>) {
            self.browse_selected();
        }

        #[unsafe(method(addHost:))]
        fn add(&self, _: Option<&AnyObject>) {
            self.open_editor(None);
        }

        #[unsafe(method(editHost:))]
        fn edit(&self, _: Option<&AnyObject>) {
            self.edit_selected();
        }

        #[unsafe(method(changeAuth:))]
        fn change_auth(&self, _: Option<&AnyObject>) {
            if let Some(editor) = self.ivars().editor.borrow().as_ref() {
                editor.refresh();
            }
        }

        #[unsafe(method(chooseKey:))]
        fn choose_key(&self, _: Option<&AnyObject>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseFiles(true);
            panel.setCanChooseDirectories(false);
            // 키는 보통 숨김 폴더인 ~/.ssh에 있습니다.
            panel.setShowsHiddenFiles(true);
            if panel.runModal() == NSModalResponseOK {
                if let Some(path) = panel.URL().and_then(|url| url.path()) {
                    if let Some(editor) = self.ivars().editor.borrow().as_ref() {
                        editor.set_key_path(&path);
                    }
                }
            }
        }

        #[unsafe(method(saveHost:))]
        fn save(&self, _: Option<&AnyObject>) {
            self.save_editor();
        }

        #[unsafe(method(cancelHost:))]
        fn cancel(&self, _: Option<&AnyObject>) {
            self.close_editor();
        }

        #[unsafe(method(deleteHost:))]
        fn delete(&self, _: Option<&AnyObject>) {
            self.delete_selected();
        }
    }
);

impl SshWindow {
    pub fn new(
        mtm: MainThreadMarker,
        files: Retained<FilesSidebar>,
        terminal: Retained<TerminalPane>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State::default());
        // NSObject의 지정 초기화 메서드는 인자가 없습니다.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let views = this.build();
        let _ = this.ivars().views.set(views);
        let _ = this.ivars().files.set(files);
        let _ = this.ivars().terminal.set(terminal);
        this
    }

    pub fn show(&self) {
        let views = self.views();
        views.search.setStringValue(ns_string!(""));
        // 창을 새로 열 때는 모두 접습니다.
        self.ivars().expanded.take();
        self.reload(None);
        views.window.makeKeyAndOrderFront(None);
        views.window.makeFirstResponder(Some(&views.search));
    }

    fn handle_key(&self, text: &NSTextView, command: Sel) -> bool {
        // →는 커서가 검색어 끝에 있을 때만 카드를 펼치고, 그 밖에는 커서를 옮깁니다.
        let at_end = text.selectedRange().location == text.string().length();
        if command == sel!(moveDown:) {
            self.move_selection(1);
        } else if command == sel!(moveUp:) {
            self.move_selection(-1);
        } else if command == sel!(moveRight:) && at_end && !self.is_expanded() {
            self.set_expanded(true);
        } else if command == sel!(moveLeft:) && self.is_expanded() {
            self.set_expanded(false);
        } else if command == sel!(insertNewline:) {
            self.connect_selected();
        } else {
            return false;
        }
        true
    }

    fn is_expanded(&self) -> bool {
        self.selected()
            .is_some_and(|h| self.ivars().expanded.borrow().as_ref() == Some(&h.id))
    }

    /// 고른 카드를 펼치거나 접습니다.
    fn set_expanded(&self, expanded: bool) {
        let Some(host) = self.selected() else { return };
        *self.ivars().expanded.borrow_mut() = expanded.then(|| host.id.clone());
        self.reload(Some(&host.id));
    }

    fn height_of(&self, row: NSInteger) -> f64 {
        let rows = self.ivars().rows.borrow();
        let host = usize::try_from(row).ok().and_then(|row| rows.get(row));
        if host.is_some_and(|h| self.ivars().expanded.borrow().as_ref() == Some(&h.id)) {
            ssh_card::EXPANDED_HEIGHT
        } else {
            ssh_card::COLLAPSED_HEIGHT
        }
    }

    fn select_card(&self, sender: &NSView) -> bool {
        let row = usize::try_from(self.views().table.rowForView(sender));
        row.map(|row| self.select(row)).is_ok()
    }

    fn highlight_selection(&self) {
        // 표를 만드는 중에 오는 알림은 무시합니다.
        let Some(views) = self.ivars().views.get() else {
            return;
        };
        let selected = views.table.selectedRow();
        for row in 0..views.table.numberOfRows() {
            if let Some(card) = views.table.viewAtColumn_row_makeIfNecessary(0, row, false) {
                ssh_card::highlight(&card, row == selected);
            }
        }
    }

    pub fn toggle_file_list(&self) {
        self.files().toggle();
    }

    fn files(&self) -> &FilesSidebar {
        self.ivars().files.get().expect("new에서 넣습니다")
    }

    fn terminal(&self) -> &TerminalPane {
        self.ivars().terminal.get().expect("new에서 넣습니다")
    }

    /// 바뀌거나 지운 접속 정보의 연결은 다시 쓰지 않습니다.
    fn release(&self, host: &Host) {
        sftp::release(host);
        self.files().forget(&host.id);
    }

    /// 터미널을 열지 않고 파일 목록만 봅니다.
    fn browse_selected(&self) {
        if let Some(host) = self.selected() {
            self.views().window.orderOut(None);
            self.files().browse(host);
        }
    }

    fn edit_selected(&self) {
        if let Some(host) = self.selected() {
            self.open_editor(Some(host));
        }
    }

    fn delete_selected(&self) {
        let Some(host) = self.selected() else { return };
        let s = strings();
        let alert = self.alert_box(&(s.ssh_delete_title)(host.title()), s.ssh_delete_message);
        alert.addButtonWithTitle(&NSString::from_str(s.delete));
        alert.addButtonWithTitle(&NSString::from_str(s.cancel));
        if alert.runModal() != NSAlertFirstButtonReturn {
            return;
        }
        if let Err(message) = ssh_store::delete_secret(&host.id) {
            self.alert(s.ssh_keychain_error, &message);
            return;
        }
        self.release(&host);
        let mut hosts = ssh_store::load();
        hosts.retain(|h| h.id != host.id);
        ssh_store::save(&hosts);
        self.reload(None);
    }

    fn views(&self) -> &Views {
        self.ivars().views.get().expect("new에서 만듭니다")
    }

    fn build(&self) -> Views {
        let mtm = self.mtm();
        let s = strings();
        // 창은 이 객체가 닫은 뒤에도 계속 보관합니다.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH, 420.0)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(&NSString::from_str(s.ssh_title));
        window.setContentMinSize(NSSize::new(WIDTH, 420.0));
        window.center();

        let search = NSSearchField::new(mtm);
        search.setPlaceholderString(Some(&NSString::from_str(s.ssh_search)));
        search.setControlSize(NSControlSize::Large);
        // 대리자인 이 객체는 창보다 오래 삽니다.
        unsafe { search.setDelegate(Some(ProtocolObject::from_ref(self))) };

        let table = NSTableView::new(mtm);
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("host"));
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Plain);
        table.setIntercellSpacing(NSSize::new(0.0, 8.0));
        // 선택은 카드 테두리로 보여 줍니다.
        table.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::None);
        // 카드를 눌러도 검색창에 포커스가 남아 키보드를 계속 쓸 수 있습니다.
        table.setRefusesFirstResponder(true);
        table.setBackgroundColor(&NSColor::clearColor());
        // 데이터 소스, 대리자, 대상은 이 객체이고 선택자는 위에서 구현했습니다.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(self));
            table.setDoubleAction(Some(sel!(connectHost:)));
        }
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&table));
        // 마지막 카드가 떠 있는 추가 버튼에 가리지 않게 아래를 비웁니다.
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setContentInsets(NSEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: FAB + 30.0,
            right: 0.0,
        });
        let empty = NSTextField::labelWithString(&NSString::new(), mtm);
        empty.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let add = self.floating_button("plus", s.ssh_add, sel!(addHost:), "n");
        // 카드가 접혀 있어도 단축키가 동작하도록 보이지 않는 버튼을 둡니다.
        let shortcut = |name: &str, action: Sel, key: &str, modifiers: NSEventModifierFlags| {
            // 제목은 보이지 않지만 접근성 이름이 됩니다.
            let button = self.button(name, action);
            button.setTransparent(true);
            button.setKeyEquivalent(&NSString::from_str(key));
            button.setKeyEquivalentModifierMask(modifiers);
            button
                .widthAnchor()
                .constraintEqualToConstant(0.0)
                .setActive(true);
            button
        };
        let command = NSEventModifierFlags::Command;
        let edit = shortcut(s.ssh_edit, sel!(editHost:), "e", command);
        // U+0008은 Delete(⌫) 키입니다.
        let delete = shortcut(s.ssh_delete_hint, sel!(deleteHost:), "\u{8}", command);
        let connect = shortcut(
            s.ssh_connect,
            sel!(connectHost:),
            "\r",
            NSEventModifierFlags::empty(),
        );
        let browse = shortcut(s.ssh_files, sel!(browseHost:), "\r", command);
        let buttons = NSStackView::stackViewWithViews(
            &NSArray::<NSView>::from_slice(&[&edit, &delete, &browse, &connect]),
            mtm,
        );
        buttons.setSpacing(0.0);

        let root = window.contentView().expect("NSWindow content view");
        for view in [&search as &NSView, &scroll, &buttons, &empty, &add] {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            root.addSubview(view);
        }
        for (view, inset) in [
            (&search as &NSView, 14.0),
            (&scroll, 14.0),
            (&buttons, 14.0),
        ] {
            view.leadingAnchor()
                .constraintEqualToAnchor_constant(&root.leadingAnchor(), inset)
                .setActive(true);
            view.trailingAnchor()
                .constraintEqualToAnchor_constant(&root.trailingAnchor(), -inset)
                .setActive(true);
        }
        for constraint in [
            search
                .topAnchor()
                .constraintEqualToAnchor_constant(&root.topAnchor(), 14.0),
            scroll
                .topAnchor()
                .constraintEqualToAnchor_constant(&search.bottomAnchor(), 10.0),
            scroll
                .bottomAnchor()
                .constraintEqualToAnchor(&root.bottomAnchor()),
            buttons
                .bottomAnchor()
                .constraintEqualToAnchor(&root.bottomAnchor()),
            add.trailingAnchor()
                .constraintEqualToAnchor_constant(&root.trailingAnchor(), -18.0),
            add.bottomAnchor()
                .constraintEqualToAnchor_constant(&root.bottomAnchor(), -18.0),
        ] {
            constraint.setActive(true);
        }
        empty
            .centerXAnchor()
            .constraintEqualToAnchor(&scroll.centerXAnchor())
            .setActive(true);
        empty
            .centerYAnchor()
            .constraintEqualToAnchor(&scroll.centerYAnchor())
            .setActive(true);

        Views {
            window,
            search,
            table,
            empty,
        }
    }

    /// 목록 위에 떠 있는 둥근 추가 버튼.
    fn floating_button(
        &self,
        symbol: &str,
        hint: &str,
        action: Sel,
        key: &str,
    ) -> Retained<NSView> {
        let mtm = self.mtm();
        let holder = NSView::new(mtm);
        let surface = ssh_card::filled(mtm, FAB / 2.0);
        surface.setFillColor(&NSColor::controlAccentColor());
        let button = symbol_button(self, mtm, symbol, hint, action);
        button.setBordered(false);
        button.setContentTintColor(Some(&NSColor::whiteColor()));
        button.setSymbolConfiguration(Some(
            &NSImageSymbolConfiguration::configurationWithPointSize_weight(18.0, 0.3),
        ));
        button.setKeyEquivalent(&NSString::from_str(key));
        button.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        for view in [&surface as &NSView, &button] {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            holder.addSubview(view);
            for constraint in [
                view.leadingAnchor()
                    .constraintEqualToAnchor(&holder.leadingAnchor()),
                view.trailingAnchor()
                    .constraintEqualToAnchor(&holder.trailingAnchor()),
                view.topAnchor()
                    .constraintEqualToAnchor(&holder.topAnchor()),
                view.bottomAnchor()
                    .constraintEqualToAnchor(&holder.bottomAnchor()),
            ] {
                constraint.setActive(true);
            }
        }
        for constraint in [
            holder.widthAnchor().constraintEqualToConstant(FAB),
            holder.heightAnchor().constraintEqualToConstant(FAB),
        ] {
            constraint.setActive(true);
        }
        // 그림자로 목록 위에 떠 있음을 나타냅니다.
        let shadow = NSShadow::new();
        shadow.setShadowOffset(NSSize::new(0.0, -3.0));
        shadow.setShadowBlurRadius(8.0);
        shadow.setShadowColor(Some(&NSColor::blackColor().colorWithAlphaComponent(0.35)));
        holder.setWantsLayer(true);
        holder.setShadow(Some(&shadow));
        holder
    }

    fn make_row(&self, row: NSInteger) -> Option<Retained<NSView>> {
        let rows = self.ivars().rows.borrow();
        let host = rows.get(usize::try_from(row).ok()?)?;
        let expanded = self.ivars().expanded.borrow().as_ref() == Some(&host.id);
        let selected = self.views().table.selectedRow() == row;
        Some(ssh_card::make(self, self.mtm(), host, expanded, selected))
    }

    fn button(&self, title: &str, action: Sel) -> Retained<NSButton> {
        // 모든 호출부는 이 객체가 구현한 인자 하나짜리 동작을 넘깁니다.
        unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(self),
                Some(action),
                self.mtm(),
            )
        }
    }

    /// 검색어에 맞춰 표를 다시 채우고 `select` 항목(없으면 첫 줄)을 고릅니다.
    fn reload(&self, select: Option<&str>) {
        let views = self.views();
        let query = views.search.stringValue().to_string();
        let rows = ssh::search(&ssh_store::load(), &query);
        let index = select
            .and_then(|id| rows.iter().position(|h| h.id == id))
            .unwrap_or(0);
        let empty = rows.is_empty();
        *self.ivars().rows.borrow_mut() = rows;
        let message = if query.trim().is_empty() {
            strings().ssh_empty
        } else {
            strings().ssh_no_match
        };
        views.empty.setStringValue(&NSString::from_str(message));
        views.empty.setHidden(!empty);
        views.table.reloadData();
        if !empty {
            self.select(index);
            self.highlight_selection();
        }
    }

    fn select(&self, index: usize) {
        let table = &self.views().table;
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(index), false);
        table.scrollRowToVisible(index as NSInteger);
    }

    fn move_selection(&self, step: isize) {
        let count = self.ivars().rows.borrow().len() as isize;
        if count > 0 {
            let next = (self.views().table.selectedRow() + step).clamp(0, count - 1);
            self.select(next as usize);
        }
    }

    fn selected(&self) -> Option<Host> {
        let row = usize::try_from(self.views().table.selectedRow()).ok()?;
        self.ivars().rows.borrow().get(row).cloned()
    }

    fn connect_selected(&self) {
        let Some(host) = self.selected() else { return };
        let s = strings();
        let chosen = ssh_store::terminal();
        let result = if chosen == terminal::BUILTIN {
            self.terminal().start(&host)
        } else {
            let home = std::env::var("HOME").unwrap_or_default();
            std::env::current_exe().and_then(|exe| {
                let script = ssh::script(&host, &home, &exe.to_string_lossy(), s.ssh_failed);
                terminal::run(&chosen, &script).map(|()| true)
            })
        };
        match result {
            Ok(true) => {
                let mut hosts = ssh_store::load();
                if let Some(saved) = hosts.iter_mut().find(|h| h.id == host.id) {
                    saved.last_used = now().as_secs();
                }
                ssh_store::save(&hosts);
                self.views().window.orderOut(None);
                // 접속에 성공하고 SFTP를 지원하면 파일 목록을 엽니다.
                self.files().watch(host);
            }
            // 진행 중인 세션을 두기로 했습니다.
            Ok(false) => {}
            Err(error) => self.alert(s.ssh_cannot_launch, &error.to_string()),
        }
    }

    fn open_editor(&self, existing: Option<Host>) {
        if self.ivars().editor.borrow().is_some() {
            return;
        }
        let editor = Editor::new(self, self.mtm(), existing);
        let sheet = editor.window.clone();
        *self.ivars().editor.borrow_mut() = Some(editor);
        self.views()
            .window
            .beginSheet_completionHandler(&sheet, None);
    }

    fn close_editor(&self) {
        // 시트를 닫는 동안 다시 불려도 빌린 값이 남지 않도록 먼저 꺼냅니다.
        let editor = self.ivars().editor.borrow_mut().take();
        if let Some(editor) = editor {
            self.views().window.endSheet(&editor.window);
            editor.window.orderOut(None);
        }
    }

    /// 저장에 실패하면 시트를 연 채 이유를 보여 줍니다.
    fn save_editor(&self) {
        let (saved, previous) = {
            let editor = self.ivars().editor.borrow();
            let Some(editor) = editor.as_ref() else {
                return;
            };
            match store(editor) {
                Ok(id) => (id, editor.existing.clone()),
                Err(message) => {
                    editor.show_error(&message);
                    return;
                }
            }
        };
        self.close_editor();
        if let Some(previous) = previous {
            self.release(&previous);
        }
        self.views().search.setStringValue(ns_string!(""));
        self.reload(Some(&saved));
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
}

/// 편집한 값을 키체인과 설정에 저장하고 항목의 식별자를 돌려줍니다.
fn store(editor: &Editor) -> Result<String, String> {
    let mut host = editor.read()?;
    let secret = editor.secret();
    let change = ssh::secret_change(
        editor.existing.as_ref(),
        !host.key_path.is_empty(),
        !secret.is_empty(),
        editor.forget(),
    );
    let keychain = |message| format!("{}: {message}", strings().ssh_keychain_error);
    match change {
        SecretChange::Keep => {}
        SecretChange::Set => {
            ssh_store::set_secret(&host.id, &secret).map_err(keychain)?;
            host.has_secret = true;
        }
        SecretChange::Delete => {
            ssh_store::delete_secret(&host.id).map_err(keychain)?;
            host.has_secret = false;
        }
    }
    let mut hosts = ssh_store::load();
    match hosts.iter_mut().find(|h| h.id == host.id) {
        Some(saved) => *saved = host.clone(),
        None => hosts.push(host.clone()),
    }
    ssh_store::save(&hosts);
    Ok(host.id)
}

pub(super) fn now() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}
