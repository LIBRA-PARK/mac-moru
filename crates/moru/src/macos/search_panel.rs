//! 파일 찾기 패널. 파일 이름은 Spotlight 색인으로, 경로는 파일 시스템에서 바로 찾습니다.
use super::search::{self, Hit, Input};
use super::strings::strings;
use super::Delegate;
use dispatch2::{run_on_main, MainThreadBound};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBox, NSBoxType, NSColor, NSControl, NSControlTextEditingDelegate,
    NSEvent, NSEventModifierFlags, NSFocusRingType, NSFont, NSImage, NSImageSymbolConfiguration,
    NSImageView, NSLayoutAttribute, NSLayoutConstraint, NSLayoutConstraintOrientation,
    NSLineBreakMode, NSPanel, NSScreen, NSScrollView, NSStackView, NSTableColumn, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle, NSTextField, NSTextFieldDelegate,
    NSTextView, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindowButton, NSWindowDelegate, NSWindowStyleMask,
    NSWindowTitleVisibility, NSWorkspace,
};
use objc2_foundation::{
    ns_string, NSArray, NSEdgeInsets, NSIndexSet, NSInteger, NSMetadataItem, NSMetadataItemPathKey,
    NSMetadataQuery, NSMetadataQueryDidFinishGatheringNotification,
    NSMetadataQueryGatheringProgressNotification, NSMetadataQueryLocalComputerScope,
    NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSPoint, NSPredicate,
    NSRange, NSRect, NSSize, NSString, NSURL,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};

/// 순위를 매길 Spotlight 결과의 상한. 짧은 검색어가 디스크 전체를 훑지 않게 합니다.
const MAX_CANDIDATES: usize = 20_000;
const ROW_HEIGHT: f64 = 28.0;
const ICON_SIZE: f64 = 16.0;
const PANEL_WIDTH: f64 = 680.0;
/// 검색창 한 줄의 높이. 입력이 없으면 패널이 이 높이로 접힙니다.
const HEADER_HEIGHT: f64 = 48.0;
/// 한 번에 보여 줄 결과 줄 수. 더 많으면 스크롤합니다.
const VISIBLE_ROWS: usize = 9;
/// Inset 스타일 표가 위아래에 두는 여백.
const LIST_PADDING: f64 = 10.0;
const STATUS_HEIGHT: f64 = 30.0;

/// 패널의 뷰. 생성 직후 한 번 채웁니다.
struct Views {
    panel: Retained<NSPanel>,
    field: Retained<NSTextField>,
    separator: Retained<NSBox>,
    scroll: Retained<NSScrollView>,
    list_height: Retained<NSLayoutConstraint>,
    table: Retained<NSTableView>,
    status: Retained<NSTextField>,
}

pub(super) struct SearchState {
    delegate: Weak<Delegate>,
    views: OnceCell<Views>,
    hits: RefCell<Vec<Hit>>,
    /// 진행 중인 Spotlight 검색과 그 검색어(접은 형태).
    query: RefCell<Option<(Retained<NSMetadataQuery>, String)>>,
    gathering: Cell<bool>,
    /// 이번 실행에서 보호 폴더 접근 권한을 이미 요청했는지.
    asked_access: Cell<bool>,
}

define_class!(
    // NSObject imposes no subclass invariants. AppKit calls every method on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = SearchState]
    pub(super) struct SearchPanel;

    unsafe impl NSObjectProtocol for SearchPanel {}

    unsafe impl NSControlTextEditingDelegate for SearchPanel {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _: &NSNotification) {
            self.search();
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _: &NSControl, _: &NSTextView, command: Sel) -> bool {
            // `return` 대신 값으로 끝내야 합니다. 이 메서드 본문은 Objective-C BOOL을 돌려주는 함수로 감싸집니다.
            let handled = [
                sel!(moveDown:),
                sel!(moveUp:),
                sel!(insertNewline:),
                sel!(insertTab:),
                sel!(cancelOperation:),
            ]
            .contains(&command);
            if command == sel!(moveDown:) {
                self.move_selection(1);
            } else if command == sel!(moveUp:) {
                self.move_selection(-1);
            } else if command == sel!(insertNewline:) {
                let reveal = NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Command);
                self.activate(self.selected(), reveal);
            } else if command == sel!(insertTab:) {
                self.complete_selected();
            } else if command == sel!(cancelOperation:) {
                self.views().panel.orderOut(None);
                self.stop_query();
            }
            handled
        }
    }

    unsafe impl NSTextFieldDelegate for SearchPanel {}

    unsafe impl NSWindowDelegate for SearchPanel {
        /// Spotlight처럼 다른 곳을 누르면 닫힙니다.
        #[unsafe(method(windowDidResignKey:))]
        fn resigned_key(&self, _: &NSNotification) {
            self.views().panel.orderOut(None);
            self.stop_query();
        }
    }

    unsafe impl NSTableViewDataSource for SearchPanel {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _: &NSTableView) -> NSInteger {
            self.ivars().hits.borrow().len() as NSInteger
        }
    }

    unsafe impl NSTableViewDelegate for SearchPanel {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn row_view(
            &self,
            _: &NSTableView,
            _: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            // `?`는 쓸 수 없습니다. 본문이 Objective-C 반환값으로 감싸집니다.
            let hits = self.ivars().hits.borrow();
            let hit = usize::try_from(row).ok().and_then(|row| hits.get(row));
            hit.map(|hit| row_view(self.mtm(), hit))
        }
    }

    impl SearchPanel {
        /// Spotlight가 결과를 모으는 중이거나 다 모았을 때 보내는 알림.
        #[unsafe(method(queryChanged:))]
        fn query_changed(&self, notification: &NSNotification) {
            // 이 알림은 NSMetadataQuery가 보냅니다.
            let finished =
                *notification.name() == *unsafe { NSMetadataQueryDidFinishGatheringNotification };
            let current = self.ivars().query.borrow();
            let Some((query, text)) = current.as_ref() else { return };
            let sender = notification.object();
            let from_current = sender.as_deref().is_some_and(|sender| {
                std::ptr::eq(sender, query.as_ref() as &AnyObject)
            });
            if !from_current {
                return;
            }
            if finished {
                // 열려 있는 동안 계속 갱신할 필요는 없습니다.
                query.stopQuery();
                self.ivars().gathering.set(false);
            }
            let hits = spotlight_hits(query, text);
            drop(current);
            // 모으는 도중의 빈 결과로 목록을 접었다 펴지 않습니다.
            if finished || !hits.is_empty() {
                self.show_hits(hits);
            }
        }

        /// 결과를 두 번 클릭했을 때.
        #[unsafe(method(openClicked:))]
        fn open_clicked(&self, _: Option<&AnyObject>) {
            let row = self.views().table.clickedRow();
            self.activate(usize::try_from(row).ok(), false);
        }
    }
);

impl SearchPanel {
    pub fn new(delegate: &Delegate) -> Retained<Self> {
        let mtm = delegate.mtm();
        let state = SearchState {
            delegate: Weak::from(delegate),
            views: OnceCell::new(),
            hits: RefCell::default(),
            query: RefCell::default(),
            gathering: Cell::new(false),
            asked_access: Cell::new(false),
        };
        // NSObject's designated initializer takes no arguments.
        let this: Retained<Self> =
            unsafe { msg_send![super(Self::alloc(mtm).set_ivars(state)), init] };
        let views = this.build(mtm);
        let _ = this.ivars().views.set(views);
        this
    }

    fn build(&self, mtm: MainThreadMarker) -> Views {
        let s = strings();
        // The panel is retained by this object for the app's lifetime and reused after close.
        let panel = unsafe {
            let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(PANEL_WIDTH, HEADER_HEIGHT)),
                // 제목 막대를 투명하게 덮어 둥근 모서리와 그림자만 남깁니다.
                NSWindowStyleMask::Titled | NSWindowStyleMask::FullSizeContentView,
                NSBackingStoreType::Buffered,
                false,
            );
            panel.setReleasedWhenClosed(false);
            panel
        };
        panel.setTitle(&NSString::from_str(s.find_title));
        panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        panel.setTitlebarAppearsTransparent(true);
        for button in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            if let Some(button) = panel.standardWindowButton(button) {
                button.setHidden(true);
            }
        }
        panel.setMovableByWindowBackground(true);
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(true);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        // This object outlives the panel and implements windowDidResignKey:.
        panel.setDelegate(Some(ProtocolObject::from_ref(self)));

        // 뒤 화면의 색이 흐리게 비치는 HUD 재질. 흐림 층을 옅게 하면 뒤 글자가 겹쳐 보여 그대로 둡니다.
        let root = NSVisualEffectView::new(mtm);
        root.setMaterial(NSVisualEffectMaterial::HUDWindow);
        root.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        root.setState(NSVisualEffectState::Active);
        panel.setContentView(Some(&root));

        let glass = NSImageView::new(mtm);
        glass.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                ns_string!("magnifyingglass"),
                None,
            )
            .as_deref(),
        );
        glass.setSymbolConfiguration(Some(
            &NSImageSymbolConfiguration::configurationWithPointSize_weight(17.0, 0.0),
        ));
        glass.setContentTintColor(Some(&NSColor::secondaryLabelColor()));

        let field = NSTextField::textFieldWithString(ns_string!(""), mtm);
        field.setPlaceholderString(Some(&NSString::from_str(s.find_placeholder)));
        field.setFont(Some(&NSFont::systemFontOfSize_weight(20.0, -0.4)));
        field.setBezeled(false);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setUsesSingleLineMode(true);
        field.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
        // This object outlives the panel's controls.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(self))) };

        let separator = NSBox::new(mtm);
        separator.setBoxType(NSBoxType::Separator);

        let table = NSTableView::new(mtm);
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("result"));
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setRowHeight(ROW_HEIGHT);
        table.setIntercellSpacing(NSSize::new(0.0, 0.0));
        table.setStyle(NSTableViewStyle::Inset);
        table.setBackgroundColor(&NSColor::clearColor());
        // This object outlives the table and implements the single-sender openClicked: action.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(self));
            table.setDoubleAction(Some(sel!(openClicked:)));
        }
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(&table));
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);

        let status = NSTextField::labelWithString(ns_string!(""), mtm);
        status.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        status.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);

        for view in [&*glass as &NSView, &field, &separator, &scroll, &status] {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            root.addSubview(view);
        }
        let pin = |constraint: Retained<NSLayoutConstraint>| constraint.setActive(true);
        // 검색창 줄: 위에서 HEADER_HEIGHT만큼, 돋보기와 입력칸.
        pin(glass
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&root.leadingAnchor(), 18.0));
        pin(glass
            .centerYAnchor()
            .constraintEqualToAnchor_constant(&root.topAnchor(), HEADER_HEIGHT / 2.0));
        pin(glass.widthAnchor().constraintEqualToConstant(20.0));
        pin(field
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&glass.trailingAnchor(), 10.0));
        pin(field
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&root.trailingAnchor(), -18.0));
        pin(field
            .centerYAnchor()
            .constraintEqualToAnchor(&glass.centerYAnchor()));
        // 결과 영역: 구분선, 목록, 상태 줄.
        for view in [&*separator as &NSView, &scroll] {
            pin(view
                .leadingAnchor()
                .constraintEqualToAnchor(&root.leadingAnchor()));
            pin(view
                .trailingAnchor()
                .constraintEqualToAnchor(&root.trailingAnchor()));
        }
        pin(separator
            .topAnchor()
            .constraintEqualToAnchor_constant(&root.topAnchor(), HEADER_HEIGHT));
        pin(scroll
            .topAnchor()
            .constraintEqualToAnchor(&separator.bottomAnchor()));
        let list_height = scroll.heightAnchor().constraintEqualToConstant(0.0);
        list_height.setActive(true);
        pin(status
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&root.leadingAnchor(), 18.0));
        pin(status
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&root.trailingAnchor(), -18.0));
        pin(status
            .centerYAnchor()
            .constraintEqualToAnchor_constant(&scroll.bottomAnchor(), STATUS_HEIGHT / 2.0));

        Views {
            panel,
            field,
            separator,
            scroll,
            list_height,
            table,
            status,
        }
    }

    fn views(&self) -> &Views {
        self.ivars().views.get().expect("패널은 생성할 때 만듭니다")
    }

    /// 실행 후 처음 열 때는 보호 폴더 접근 권한부터 요청하고, 답을 받은 뒤 패널을 띄웁니다.
    /// macOS 확인 창이 뜨면 패널이 포커스를 잃고 닫히기 때문입니다.
    pub fn show(&self) {
        if self.ivars().asked_access.replace(true) {
            self.present();
            return;
        }
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            self.present();
            return;
        };
        let panel = MainThreadBound::new(Weak::from(self), self.mtm());
        std::thread::spawn(move || {
            request_folder_access(&home);
            run_on_main(move |mtm| {
                if let Some(panel) = panel.get(mtm).load() {
                    panel.present();
                }
            });
        });
    }

    fn present(&self) {
        let views = self.views();
        if !views.panel.isVisible() {
            // Spotlight처럼 화면 위쪽 가운데에 띄웁니다. 결과가 늘어나도 위쪽 가장자리는 그대로입니다.
            let screen = NSScreen::mainScreen(self.mtm()).map(|screen| screen.visibleFrame());
            if let Some(area) = screen {
                let top = area.origin.y + area.size.height * 0.78;
                let x = area.origin.x + (area.size.width - PANEL_WIDTH) / 2.0;
                views.panel.setFrame_display(
                    NSRect::new(
                        NSPoint::new(x, top - HEADER_HEIGHT),
                        NSSize::new(PANEL_WIDTH, HEADER_HEIGHT),
                    ),
                    false,
                );
            }
        }
        views.panel.makeKeyAndOrderFront(None);
        views.panel.makeFirstResponder(Some(&views.field));
        // 다시 열면 이전 검색어를 바로 덮어쓸 수 있게 전부 선택합니다.
        // selectText: accepts a nil sender.
        unsafe { views.field.selectText(None) };
        self.search();
    }

    /// 입력이 바뀔 때마다 검색을 새로 시작합니다.
    fn search(&self) {
        self.stop_query();
        let text = self.views().field.stringValue().to_string();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        match search::parse(&text, home.as_deref()) {
            Input::Empty => {
                self.ivars().hits.borrow_mut().clear();
                self.views().table.reloadData();
                self.resize();
            }
            Input::Path { path, in_folder } => {
                self.show_hits(search::complete_path(&path, in_folder, fold));
            }
            Input::Name(name) => self.start_query(fold(&name)),
        }
    }

    fn start_query(&self, text: String) {
        let query = name_query(&text);
        // The notification names are framework constants.
        unsafe {
            let center = NSNotificationCenter::defaultCenter();
            for name in [
                NSMetadataQueryGatheringProgressNotification,
                NSMetadataQueryDidFinishGatheringNotification,
            ] {
                // This object implements queryChanged: and stays alive for the app's lifetime.
                center.addObserver_selector_name_object(
                    self,
                    sel!(queryChanged:),
                    Some(name),
                    Some(&query),
                );
            }
        }
        let started = query.startQuery();
        *self.ivars().query.borrow_mut() = Some((query, text));
        if started {
            // 새 결과가 올 때까지 이전 결과를 그대로 두어 입력할 때마다 깜빡이지 않게 합니다.
            self.ivars().gathering.set(true);
        } else {
            // 알림 구독을 정리합니다.
            self.stop_query();
            self.show_hits(Vec::new());
        }
    }

    fn stop_query(&self) {
        let Some((query, _)) = self.ivars().query.borrow_mut().take() else {
            return;
        };
        query.stopQuery();
        // Removes only this object's observations of the old query.
        unsafe {
            NSNotificationCenter::defaultCenter().removeObserver_name_object(
                self,
                None,
                Some(&query),
            );
        }
        self.ivars().gathering.set(false);
    }

    fn show_hits(&self, hits: Vec<Hit>) {
        let s = strings();
        let views = self.views();
        // 결과가 있으면 목록만 보여 주고, 없을 때만 상태 문구를 띄웁니다.
        let status = match (hits.len(), self.ivars().gathering.get()) {
            (0, true) => s.searching,
            (0, false) => s.no_matches,
            _ => "",
        };
        views.status.setStringValue(&NSString::from_str(status));
        let has_hits = !hits.is_empty();
        *self.ivars().hits.borrow_mut() = hits;
        views.table.reloadData();
        self.resize();
        if has_hits {
            self.select(0);
        }
    }

    /// 입력이 없으면 검색창만, 있으면 결과 수에 맞춰 아래로 늘립니다.
    fn resize(&self) {
        let views = self.views();
        let rows = self.ivars().hits.borrow().len();
        let expanded = !views.field.stringValue().to_string().trim().is_empty();
        let list = if rows == 0 {
            0.0
        } else {
            rows.min(VISIBLE_ROWS) as f64 * ROW_HEIGHT + LIST_PADDING
        };
        views.list_height.setConstant(list);
        views.separator.setHidden(!expanded);
        views.scroll.setHidden(rows == 0);
        // 결과가 있으면 상태 줄 대신 아래 여백만 조금 둡니다.
        let footer = if rows == 0 { STATUS_HEIGHT } else { 6.0 };
        views.status.setHidden(!expanded || rows > 0);
        let height = if expanded {
            HEADER_HEIGHT + 1.0 + list + footer
        } else {
            HEADER_HEIGHT
        };
        let frame = views.panel.frame();
        let top = frame.origin.y + frame.size.height;
        views.panel.setFrame_display(
            NSRect::new(
                NSPoint::new(frame.origin.x, top - height),
                NSSize::new(frame.size.width, height),
            ),
            true,
        );
    }

    fn selected(&self) -> Option<usize> {
        usize::try_from(self.views().table.selectedRow()).ok()
    }

    fn select(&self, row: usize) {
        let table = &self.views().table;
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
        table.scrollRowToVisible(row as NSInteger);
    }

    fn move_selection(&self, step: isize) {
        let count = self.ivars().hits.borrow().len();
        if count == 0 {
            return;
        }
        let row = self
            .selected()
            .map_or(0, |row| row.saturating_add_signed(step).min(count - 1));
        self.select(row);
    }

    /// Tab: 고른 항목의 경로로 입력을 채웁니다. 폴더면 그 안을 보여 줍니다.
    fn complete_selected(&self) {
        let path = {
            let hits = self.ivars().hits.borrow();
            let Some(hit) = self.selected().and_then(|row| hits.get(row)) else {
                return;
            };
            path_input(&hit.path, hit.is_dir)
        };
        self.set_input(&path);
    }

    /// Return 또는 두 번 클릭: 파일은 Moru에서 열고(⌘이면 Finder에서 보기), 폴더는 그 안으로 들어갑니다.
    fn activate(&self, row: Option<usize>, reveal: bool) {
        let (path, is_dir) = {
            let hits = self.ivars().hits.borrow();
            let Some(hit) = row.and_then(|row| hits.get(row)) else {
                return;
            };
            (hit.path.clone(), hit.is_dir)
        };
        if is_dir && !reveal {
            self.set_input(&path_input(&path, true));
            return;
        }
        let Some(url) = NSURL::from_file_path(&path) else {
            return;
        };
        if reveal {
            NSWorkspace::sharedWorkspace()
                .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
            return;
        }
        self.views().panel.orderOut(None);
        self.stop_query();
        if let Some(delegate) = self.ivars().delegate.load() {
            delegate.open(url);
        }
    }

    fn set_input(&self, text: &str) {
        let field = &self.views().field;
        field.setStringValue(&NSString::from_str(text));
        // 커서를 끝으로 옮겨 이어서 입력할 수 있게 합니다.
        if let Some(editor) = field.currentEditor() {
            editor.setSelectedRange(NSRange::new(editor.string().length(), 0));
        }
        self.search();
    }
}

/// macOS가 보호하는 폴더. 앱이 권한을 받기 전에는 Spotlight가 이 안의 결과를 알리지 않고 뺍니다.
fn protected_folders(home: &Path) -> [PathBuf; 4] {
    [
        home.join("Desktop"),
        home.join("Documents"),
        home.join("Downloads"),
        home.join("Library/Mobile Documents/com~apple~CloudDocs"),
    ]
}

/// 폴더 안을 한 번 읽어, 아직 정하지 않은 폴더마다 macOS가 허용 여부를 묻게 합니다.
/// 사용자가 답할 때까지 막히므로 메인 스레드가 아닌 곳에서 부릅니다. 이미 정한 폴더는 바로 지나갑니다.
fn request_folder_access(home: &Path) {
    for folder in protected_folders(home) {
        if let Ok(mut entries) = std::fs::read_dir(&folder) {
            let _ = entries.next();
        }
    }
}

/// 입력창에 넣을 경로. 홈 폴더 아래는 `~`로 줄이고, 폴더는 `/`로 끝냅니다.
fn path_input(path: &Path, is_dir: bool) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let shown = match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) => Path::new("~").join(rest),
        None => path.to_owned(),
    };
    let mut text = shown.to_string_lossy().into_owned();
    if is_dir && !text.ends_with('/') {
        text.push('/');
    }
    text
}

/// 비교용으로 이름을 접습니다. 한글 파일명은 자모가 분리된 형태(NFD)로 저장되기도 해서 NFC로 맞춥니다.
fn fold(text: &str) -> String {
    NSString::from_str(text)
        .precomposedStringWithCanonicalMapping()
        .to_string()
        .to_lowercase()
}

/// 이름에 검색어(접은 형태)가 들어간 항목을 이 Mac 전체에서 찾는 Spotlight 질의. 시작은 하지 않습니다.
fn name_query(text: &str) -> Retained<NSMetadataQuery> {
    let patterns = search::like_patterns(text);
    let format = vec!["kMDItemFSName LIKE[cd] %@"; patterns.len()].join(" AND ");
    let arguments: Vec<_> = patterns.iter().map(|p| NSString::from_str(p)).collect();
    let arguments: Vec<&AnyObject> = arguments.iter().map(|a| a.as_ref()).collect();
    let query = NSMetadataQuery::new();
    // The format has one %@ per string argument. The scope is a framework constant string.
    unsafe {
        let predicate = NSPredicate::predicateWithFormat_argumentArray(
            &NSString::from_str(&format),
            Some(&NSArray::from_slice(&arguments)),
        );
        query.setPredicate(Some(&predicate));
        query.setSearchScopes(&NSArray::from_slice(&[
            NSMetadataQueryLocalComputerScope.as_ref() as &AnyObject,
        ]));
    }
    query.setNotificationBatchingInterval(0.1);
    query
}

fn spotlight_hits(query: &NSMetadataQuery, text: &str) -> Vec<Hit> {
    query.disableUpdates();
    let count = query.resultCount().min(MAX_CANDIDATES);
    // NSMetadataItemPathKey is a framework constant string.
    let key = unsafe { NSMetadataItemPathKey };
    let candidates: Vec<_> = (0..count)
        .filter_map(|index| {
            // valueOfAttribute:forResultAtIndex:는 경로를 nil로 돌려줍니다. 결과 항목에서 직접 읽어야 합니다.
            let item = query
                .resultAtIndex(index)
                .downcast::<NSMetadataItem>()
                .ok()?;
            let path = item
                .valueForAttribute(key)?
                .downcast::<NSString>()
                .ok()?
                .to_string();
            let name = fold(path.rsplit('/').next().unwrap_or_default());
            Some((path, name))
        })
        .collect();
    query.enableUpdates();
    let home = std::env::var("HOME").ok();
    search::best_files(candidates, text, home.as_deref())
}

/// 한 줄짜리 결과: 작은 아이콘, 파일 이름, 흐린 상위 폴더. 좁으면 폴더 쪽을 먼저 줄입니다.
fn row_view(mtm: MainThreadMarker, hit: &Hit) -> Retained<NSView> {
    let path = hit.path.to_string_lossy();
    let icon = NSImageView::new(mtm);
    icon.setImage(Some(
        &NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&path)),
    ));
    icon.widthAnchor()
        .constraintEqualToConstant(ICON_SIZE)
        .setActive(true);
    icon.heightAnchor()
        .constraintEqualToConstant(ICON_SIZE)
        .setActive(true);

    let mut name = hit.path.file_name().map_or_else(
        || path.clone().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    if hit.is_dir {
        name.push('/');
    }
    let title = NSTextField::labelWithString(&NSString::from_str(&name), mtm);
    title.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let folder = hit
        .path
        .parent()
        .map(|parent| path_input(parent, false))
        .unwrap_or_default();
    let detail = NSTextField::labelWithString(&NSString::from_str(&folder), mtm);
    detail.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    detail.setTextColor(Some(&NSColor::tertiaryLabelColor()));
    detail.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    detail.setContentCompressionResistancePriority_forOrientation(
        250.0,
        NSLayoutConstraintOrientation::Horizontal,
    );

    let row = NSStackView::stackViewWithViews(
        &NSArray::<NSView>::from_slice(&[&icon, &title, &detail]),
        mtm,
    );
    row.setSpacing(7.0);
    row.setAlignment(NSLayoutAttribute::CenterY);
    row.setEdgeInsets(NSEdgeInsets {
        top: 0.0,
        left: 4.0,
        bottom: 0.0,
        right: 4.0,
    });
    row.into_super()
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSDate, NSRunLoop};
    use std::time::{Duration, Instant};

    /// 이 저장소의 README가 Spotlight에 색인되어 있어야 하므로 기본으로는 돌리지 않습니다.
    /// `cargo test -p moru -- --ignored spotlight`
    #[test]
    #[ignore = "Spotlight 색인에 의존합니다"]
    fn spotlight_finds_files_by_name() {
        let readme = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
        let readme = readme.canonicalize().unwrap();
        let query = name_query("readme");
        assert!(query.startQuery());
        let deadline = Instant::now() + Duration::from_secs(30);
        while query.isGathering() && Instant::now() < deadline {
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.1));
        }
        query.stopQuery();
        assert!(query.resultCount() > 0, "Spotlight 결과가 없습니다");
        let hits = spotlight_hits(&query, "readme");
        assert!(
            hits.iter().any(|hit| hit.path == readme),
            "{} 이(가) 결과에 없습니다: {hits:?}",
            readme.display()
        );
    }
}
