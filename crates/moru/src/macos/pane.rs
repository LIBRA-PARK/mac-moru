//! One document area of a window: the empty prompt, or the reader (preview, text, hex) with its
//! tab bar and footer. A window shows one pane, or two side by side when split.
use super::file::{Mode, Native, OpenFile, Rendered};
use super::line_ruler::{line_range, LineRuler};
use super::settings::Settings;
use super::strings::strings;
use super::tab_bar::{TabBar, TabLabel, TAB_BAR_HEIGHT};
use super::tabs::{tab_names, ContentDrop, TabList};
use super::window::{
    bar, button, fade_in, fill, fill_below, indigo, markdown_view, paper, segment_indigo,
    welcome_view, FOOTER_HEIGHT,
};
use super::Delegate;
use block2::RcBlock;
use moru_reader::format_hex;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{sel, AllocAnyThread, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSBox, NSBoxType, NSButton, NSColor,
    NSControlSize, NSFont, NSImage, NSImageScaling, NSImageSymbolConfiguration, NSImageView,
    NSLayoutYAxisAnchor, NSMenuItem, NSScrollView, NSSegmentedControl, NSSplitView, NSStackView,
    NSTextField, NSTextView, NSTitlePosition, NSView, NSWindow, NSWorkspace,
};
use objc2_foundation::{ns_string, NSArray, NSPoint, NSRange, NSRect, NSSize, NSString, NSURL};
use objc2_pdf_kit::{PDFDocument, PDFView};
use objc2_quick_look_ui::{QLPreviewView, QLPreviewViewStyle};
use objc2_web_kit::WKWebView;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::ptr::NonNull;
use std::rc::Rc;

/// File-open reveal and view-switch cross-fade, in seconds.
const REVEAL: f64 = 0.16;
const SWITCH: f64 = 0.12;

/// 열어 둔 파일 하나. 보이지 않는 동안에는 파일과 보던 자리를 여기에 맡겨 둡니다.
pub(super) struct Tab {
    url: Retained<NSURL>,
    /// 보이는 탭의 파일은 `Pane::file`에 있으므로 비어 있습니다.
    parked: Option<OpenFile>,
    mode: Mode,
    origin: NSPoint,
}

pub(super) struct Pane {
    pub root: Retained<NSView>,
    window: Retained<NSWindow>,
    /// 이 칸의 보기 전환(미리보기, 텍스트, 16진수). 아래 상태바 오른쪽에 있습니다.
    modes: Retained<NSSegmentedControl>,
    tab_bar: TabBar,
    tabs: RefCell<TabList<Tab>>,
    /// 탭을 보기 영역 위로 끌 때, 놓으면 탭이 갈 곳을 덮는 반투명한 판.
    drop_hint: Retained<NSBox>,
    focused: Cell<bool>,
    mode: Cell<Mode>,
    /// Whether the preview and text segments can be chosen for the open file.
    can: Cell<(bool, bool)>,
    /// The open file's URL, for the window title; kept apart from `file`, which callers borrow.
    shown_url: RefCell<Option<Retained<NSURL>>>,
    /// 보이는 탭의 파일.
    pub file: RefCell<Option<OpenFile>>,
    welcome: Retained<NSStackView>,
    reader: Retained<NSView>,
    scroll: Retained<NSScrollView>,
    text: Retained<NSTextView>,
    ruler: Retained<LineRuler>,
    preview: Option<Retained<QLPreviewView>>,
    /// PDFs and images, drawn here so a file dropped on them reaches the pane.
    native: Retained<NSView>,
    pdf_view: Retained<PDFView>,
    image_view: Retained<NSImageView>,
    markdown_view: Retained<WKWebView>,
    /// Base URL and markdown file URL last loaded into `markdown_view`, for its navigation policy.
    markdown_document: RefCell<(String, String)>,
    settings: Rc<Cell<Settings>>,
    line_numbers: Rc<Cell<bool>>,
    status: Retained<NSTextField>,
    /// Bumped on every view switch so a stale cross-fade does not hide the current view.
    switches: Rc<Cell<u64>>,
    revealing: Cell<bool>,
    size: Retained<NSTextField>,
    pager: Retained<NSStackView>,
    pub page_input: Retained<NSTextField>,
    page_total: Retained<NSTextField>,
    previous: Retained<NSButton>,
    next: Retained<NSButton>,
}

impl Pane {
    pub fn new(
        delegate: &Delegate,
        window: &NSWindow,
        top: &NSLayoutYAxisAnchor,
        parent: &NSSplitView,
        settings: Rc<Cell<Settings>>,
        line_numbers: Rc<Cell<bool>>,
    ) -> Rc<Self> {
        let mtm = delegate.mtm();
        let root = super::drop::pane_root(delegate);
        // In the window before any view inside is pinned below the title bar, or AppKit throws.
        parent.addArrangedSubview(&root);
        // Registered once in the window, where AppKit routes drags to it.
        super::drop::accept(&root);
        let welcome = welcome_view(delegate, &root);
        let reader = NSView::new(mtm);
        fill(&root, &reader, 0.0, 0.0);
        reader.setHidden(true);
        let tab_bar = TabBar::new(delegate, &reader, top);
        let below_tabs = tab_bar.view.bottomAnchor();

        let scroll = NSTextView::scrollableTextView(mtm);
        let text = scroll
            .documentView()
            .and_then(|view| view.downcast::<NSTextView>().ok())
            .expect("scrollableTextView contains an NSTextView");
        text.setRichText(false);
        text.setEditable(false);
        text.setSelectable(true);
        text.setUsesFindBar(true);
        text.setIncrementalSearchingEnabled(true);
        // A text view takes file drops itself; let them fall through to the pane.
        text.unregisterDraggedTypes();
        text.setTextContainerInset(NSSize::new(28.0, 20.0));
        text.setBackgroundColor(&paper());
        scroll.setBackgroundColor(&paper());
        let ruler = LineRuler::new(&scroll, &text);
        scroll.setVerticalRulerView(Some(&ruler));
        scroll.setHasVerticalRuler(true);
        // 탭 막대 아래에서 시작하므로 제목 막대만큼 안쪽으로 밀 필요가 없습니다.
        scroll.setAutomaticallyAdjustsContentInsets(false);
        fill_below(&reader, &scroll, &below_tabs, FOOTER_HEIGHT);

        // Normal style embeds a read-only Quick Look view; it closes with its window.
        let preview = unsafe {
            QLPreviewView::initWithFrame_style(
                QLPreviewView::alloc(mtm),
                scroll.frame(),
                QLPreviewViewStyle::Normal,
            )
        };
        if let Some(view) = &preview {
            fill_below(&reader, view, &below_tabs, FOOTER_HEIGHT);
            view.setHidden(true);
            // Let a dropped file fall through to the pane, which opens it.
            view.unregisterDraggedTypes();
        }
        let pdf_view = super::drop::pdf_view(delegate, scroll.frame());
        unsafe {
            pdf_view.setAutoScales(true);
            pdf_view.setBackgroundColor(&paper());
        }
        let image_view = NSImageView::new(mtm);
        image_view.setImageScaling(NSImageScaling::ScaleProportionallyDown);
        image_view.setAnimates(true);
        image_view.unregisterDraggedTypes();
        // Holds the PDF or image view only while one is on screen: either view, even hidden,
        // makes AppKit refuse file drags anywhere over the pane.
        let native = NSView::new(mtm);
        fill_below(&reader, &native, &below_tabs, FOOTER_HEIGHT);
        native.setHidden(true);
        let markdown_view = markdown_view(delegate, scroll.frame());
        // The delegate outlives the window and implements the navigation policy method.
        unsafe { markdown_view.setNavigationDelegate(Some(ProtocolObject::from_ref(delegate))) };
        fill_below(&reader, &markdown_view, &below_tabs, FOOTER_HEIGHT);
        markdown_view.setHidden(true);

        let s = strings();
        let status = NSTextField::labelWithString(ns_string!(""), mtm);
        status.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let status_chip = NSImageView::new(mtm);
        status_chip.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                ns_string!("circle.fill"),
                None,
            )
            .as_deref(),
        );
        status_chip.setSymbolConfiguration(Some(
            &NSImageSymbolConfiguration::configurationWithPointSize_weight(6.0, 0.0),
        ));
        status_chip.setContentTintColor(Some(&indigo()));
        let kind = NSStackView::stackViewWithViews(
            &NSArray::<NSView>::from_slice(&[&status_chip, &status]),
            mtm,
        );
        kind.setSpacing(7.0);
        let size = NSTextField::labelWithString(ns_string!(""), mtm);
        size.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
            12.0, 0.0,
        )));
        size.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let previous = button(delegate, s.previous, sel!(previousPage:));
        let next = button(delegate, s.next, sel!(nextPage:));
        let page_input = NSTextField::textFieldWithString(ns_string!("1"), mtm);
        page_input.setToolTip(Some(&NSString::from_str(s.page_hint)));
        page_input
            .widthAnchor()
            .constraintEqualToConstant(66.0)
            .setActive(true);
        // Delegate implements goToPage: with the single sender argument.
        unsafe {
            page_input.setTarget(Some(delegate));
            page_input.setAction(Some(sel!(goToPage:)));
        }
        let page_total = NSTextField::labelWithString(ns_string!(""), mtm);
        for field in [&page_input, &page_total] {
            field.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
                12.0, 0.0,
            )));
        }
        let pager = NSStackView::stackViewWithViews(
            &NSArray::<NSView>::from_slice(&[&previous, &page_input, &page_total, &next]),
            mtm,
        );
        pager.setSpacing(6.0);
        let modes = NSSegmentedControl::new(mtm);
        modes.setSelectedSegmentBezelColor(Some(&segment_indigo()));
        modes.setControlSize(NSControlSize::Small);
        modes.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        modes.setEnabled(false);
        set_mode_segments(&modes, true);
        // Delegate implements changeMode: with the single sender argument.
        unsafe {
            modes.setTarget(Some(delegate));
            modes.setAction(Some(sel!(changeMode:)));
        }
        let info = NSStackView::stackViewWithViews(
            &NSArray::<NSView>::from_slice(&[&pager, &size, &modes]),
            mtm,
        );
        info.setSpacing(16.0);
        let footer = bar(mtm, &reader, &kind, &info, FOOTER_HEIGHT);
        footer
            .bottomAnchor()
            .constraintEqualToAnchor(&reader.bottomAnchor())
            .setActive(true);

        // 다른 뷰 위에 그리도록 맨 나중에 넣습니다. 자리는 보일 때 정합니다.
        let drop_hint = NSBox::new(mtm);
        drop_hint.setBoxType(NSBoxType::Custom);
        drop_hint.setTitlePosition(NSTitlePosition::NoTitle);
        // 테두리 없이 옅은 먹색만 깝니다. 쪽빛과 상자는 크롬에 쓰지 않습니다.
        drop_hint.setBorderWidth(0.0);
        drop_hint.setFillColor(&NSColor::labelColor().colorWithAlphaComponent(0.08));
        drop_hint.setHidden(true);
        root.addSubview(&drop_hint);

        Rc::new(Self {
            root,
            window: window.retain(),
            modes,
            tab_bar,
            tabs: RefCell::default(),
            drop_hint,
            focused: Cell::new(false),
            mode: Cell::new(Mode::Text),
            can: Cell::new((false, false)),
            shown_url: RefCell::default(),
            file: RefCell::default(),
            welcome,
            reader,
            scroll,
            text,
            ruler,
            preview,
            native,
            pdf_view,
            image_view,
            markdown_view,
            markdown_document: RefCell::default(),
            settings,
            line_numbers,
            status,
            switches: Rc::default(),
            revealing: Cell::new(false),
            size,
            pager,
            page_input,
            page_total,
            previous,
            next,
        })
    }

    pub fn mode(&self) -> Mode {
        self.mode.get()
    }

    pub fn is_focused(&self) -> bool {
        self.focused.get()
    }

    pub fn window(&self) -> &NSWindow {
        &self.window
    }

    pub fn shows(&self, web: &WKWebView) -> bool {
        std::ptr::eq(&*self.markdown_view, web)
    }

    /// Takes or gives up the focus; the focused pane drives the window title.
    pub fn set_focused(&self, on: bool) {
        self.focused.set(on);
        // The other pane's footer steps back so the focused one reads as current.
        let color = if on || !self.is_split() {
            NSColor::secondaryLabelColor()
        } else {
            NSColor::tertiaryLabelColor()
        };
        self.status.setTextColor(Some(&*color));
        // 보기 전환은 칸마다 따로 있어 늘 자기 파일을 따르므로, 제목만 맞춥니다.
        if on {
            self.sync_title();
        }
    }

    fn is_split(&self) -> bool {
        // The pane's parent is the window's split view while the pane is shown.
        unsafe { self.root.superview() }.is_some_and(|parent| parent.subviews().count() > 1)
    }

    fn sync_modes(&self) {
        let open = self.shown_url.borrow().is_some();
        let (preview, text) = self.can.get();
        // 빈 창은 세 버튼을 모두 흐리게 두고, 파일을 열면 미리보기가 없는 파일에서 그 버튼을 뺍니다.
        set_mode_segments(&self.modes, preview || !open);
        self.modes.setEnabled(open);
        for segment in 0..self.modes.segmentCount() {
            let enabled = match mode_of_segment(&self.modes, segment) {
                Mode::Preview => preview,
                Mode::Text => text,
                Mode::Hex => true,
            };
            self.modes.setEnabled_forSegment(enabled, segment);
        }
        if open {
            self.modes.selectSegmentWithTag(self.mode.get() as isize);
        } else {
            self.modes.setSelectedSegment(-1);
        }
    }

    fn sync_title(&self) {
        if !self.focused.get() {
            return;
        }
        let url = self.shown_url.borrow();
        self.window.setRepresentedURL(url.as_deref());
        let name = url.as_deref().and_then(|url| url.lastPathComponent());
        self.window
            .setTitle(name.as_deref().unwrap_or(ns_string!("Moru")));
        // Empty window: no content behind the bar, so let the paper run through it.
        self.window.setTitlebarAppearsTransparent(url.is_none());
    }

    /// 이 칸의 탭을 모두 닫고 빈 화면으로 돌아갑니다.
    pub fn closed(&self) {
        self.file.borrow_mut().take();
        *self.tabs.borrow_mut() = TabList::default();
        self.show_empty();
        self.refresh_tabs();
    }

    /// The view chosen in the footer switch.
    pub fn chosen_mode(&self) -> Mode {
        match self.modes.selectedSegment() {
            -1 => Mode::Hex,
            segment => mode_of_segment(&self.modes, segment),
        }
    }

    /// `url`을 이미 연 탭의 위치.
    pub fn tab_for(&self, url: &NSURL) -> Option<usize> {
        let path = url.path();
        self.tabs.borrow().position(|tab| tab.url.path() == path)
    }

    pub fn active_tab(&self) -> Option<usize> {
        self.tabs.borrow().active()
    }

    pub fn tab_count(&self) -> usize {
        self.tabs.borrow().len()
    }

    /// 지금 탭 오른쪽에 새 탭을 열어 `file`을 보입니다.
    pub fn add_tab(&self, file: OpenFile) {
        self.park();
        self.tabs.borrow_mut().open(Tab {
            url: file.url.clone(),
            parked: None,
            mode: Mode::Text,
            origin: NSPoint::ZERO,
        });
        self.opened(&file);
        *self.file.borrow_mut() = Some(file);
        self.refresh_tabs();
    }

    /// 다른 탭으로 바꿉니다. 떠나는 탭은 보기와 스크롤 위치를 기억합니다.
    pub fn activate(&self, index: usize) {
        if index >= self.tab_count() || self.active_tab() == Some(index) {
            return;
        }
        self.park();
        self.tabs.borrow_mut().set_active(index);
        self.bring_active();
        self.refresh_tabs();
    }

    /// 다음(또는 이전) 탭으로 갑니다. 끝에서는 반대쪽 끝으로 돌아갑니다.
    pub fn step_tab(&self, forward: bool) {
        // 빌림을 먼저 풀어야 activate가 목록을 바꿀 수 있습니다.
        let next = self.tabs.borrow().neighbor(forward);
        if let Some(index) = next {
            self.activate(index);
        }
    }

    /// 탭을 닫습니다. 보이던 탭이면 오른쪽(없으면 왼쪽) 탭이 보이고, 마지막 탭이면 빈 화면이 됩니다.
    pub fn close_tab(&self, index: usize) {
        let was_active = self.active_tab() == Some(index);
        if self.tabs.borrow_mut().remove(index).is_none() {
            return;
        }
        if was_active {
            self.file.borrow_mut().take();
            if self.active_tab().is_some() {
                self.bring_active();
            } else {
                self.show_empty();
            }
        }
        self.refresh_tabs();
    }

    /// 같은 칸 안에서 `from` 탭을 `to` 자리(옮기기 전 기준) 앞으로 옮깁니다.
    pub fn move_tab(&self, from: usize, to: usize) {
        if self.tabs.borrow_mut().move_item(from, to).is_some() {
            self.refresh_tabs();
        }
    }

    /// 다른 칸으로 옮기려고 탭을 꺼냅니다. 보이던 탭이면 이웃 탭이나 빈 화면이 보입니다.
    pub fn take_tab(&self, index: usize) -> Option<Tab> {
        let was_active = self.active_tab() == Some(index);
        if was_active {
            self.park();
        }
        let tab = self.tabs.borrow_mut().remove(index)?;
        if was_active {
            if self.active_tab().is_some() {
                self.bring_active();
            } else {
                self.show_empty();
            }
        }
        self.refresh_tabs();
        Some(tab)
    }

    /// 다른 칸에서 꺼낸 탭을 `at` 자리(없으면 지금 탭 오른쪽)에 넣고 보입니다.
    pub fn put_tab(&self, tab: Tab, at: Option<usize>) {
        self.park();
        {
            let mut tabs = self.tabs.borrow_mut();
            match at {
                Some(at) => tabs.insert(at, tab),
                None => tabs.open(tab),
            };
        }
        self.bring_active();
        self.refresh_tabs();
    }

    /// 탭을 끌어 보기 영역 위에 있을 때 놓일 곳을 덮어 보여 줍니다. `None`이면 숨깁니다.
    pub fn show_drop_hint(&self, drop: Option<ContentDrop>) {
        let Some(drop) = drop else {
            self.drop_hint.setHidden(true);
            return;
        };
        // 탭 막대와 상태바 사이, 나눌 때는 그 오른쪽 절반. 빈 칸은 제목 막대 아래 전체.
        let bounds = self.root.bounds();
        let top = if self.reader.isHidden() {
            bounds.size.height - TAB_BAR_HEIGHT
        } else {
            let tabs = self.tab_bar.view.frame();
            self.root
                .convertRect_fromView(tabs, Some(&self.reader))
                .origin
                .y
        };
        let bottom = if self.reader.isHidden() {
            0.0
        } else {
            FOOTER_HEIGHT
        };
        let (x, width) = match drop {
            ContentDrop::Split => (bounds.size.width / 2.0, bounds.size.width / 2.0),
            ContentDrop::Move => (0.0, bounds.size.width),
        };
        let inset = 6.0;
        self.drop_hint.setFrame(NSRect::new(
            NSPoint::new(x + inset, bottom + inset),
            NSSize::new(
                (width - inset * 2.0).max(0.0),
                (top - bottom - inset * 2.0).max(0.0),
            ),
        ));
        self.drop_hint.setHidden(false);
    }

    /// 보이는 파일을 그 탭에 맡깁니다.
    fn park(&self) {
        let Some(file) = self.file.borrow_mut().take() else {
            return;
        };
        let origin = self.scroll.contentView().documentVisibleRect().origin;
        let mut tabs = self.tabs.borrow_mut();
        let Some(index) = tabs.active() else { return };
        if let Some(tab) = tabs.get_mut(index) {
            tab.parked = Some(file);
            tab.mode = self.mode.get();
            tab.origin = origin;
        }
    }

    /// 활성 탭에 맡겨 둔 파일을 꺼내 보던 보기와 자리로 보입니다.
    fn bring_active(&self) {
        let parked = {
            let mut tabs = self.tabs.borrow_mut();
            let index = tabs.active();
            index
                .and_then(|i| tabs.get_mut(i))
                .and_then(|tab| tab.parked.take().map(|file| (file, tab.mode, tab.origin)))
        };
        let Some((file, mode, origin)) = parked else {
            return;
        };
        *self.shown_url.borrow_mut() = Some(file.url.clone());
        self.sync_title();
        self.welcome.setHidden(true);
        self.reader.setHidden(false);
        self.display(&file, mode);
        if !self.scroll.isHidden() {
            let clip = self.scroll.contentView();
            clip.scrollToPoint(origin);
            self.scroll.reflectScrolledClipView(&clip);
        }
        *self.file.borrow_mut() = Some(file);
    }

    fn refresh_tabs(&self) {
        let tabs = self.tabs.borrow();
        let paths: Vec<PathBuf> = tabs
            .iter()
            .map(|tab| {
                tab.url
                    .path()
                    .map(|p| PathBuf::from(p.to_string()))
                    .unwrap_or_default()
            })
            .collect();
        let names = tab_names(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>());
        let labels: Vec<TabLabel> = names
            .into_iter()
            .zip(&paths)
            .map(|(name, path)| TabLabel {
                name,
                path: path.to_string_lossy().into_owned(),
            })
            .collect();
        self.tab_bar.show(&labels, tabs.active());
    }

    /// Back to the empty prompt, as at launch. Clearing Quick Look also stops playing media.
    fn show_empty(&self) {
        if let Some(view) = &self.preview {
            unsafe { view.setPreviewItem(None) };
            view.setHidden(true);
        }
        self.show_native(None, None);
        unsafe {
            self.markdown_view
                .loadHTMLString_baseURL(ns_string!(""), None)
        };
        self.markdown_view.setHidden(true);
        self.text.setString(ns_string!(""));
        self.reader.setHidden(true);
        self.welcome.setHidden(false);
        *self.shown_url.borrow_mut() = None;
        self.sync_modes();
        self.sync_title();
    }

    fn opened(&self, file: &OpenFile) {
        *self.shown_url.borrow_mut() = Some(file.url.clone());
        self.sync_title();
        self.welcome.setHidden(true);
        self.reader.setHidden(false);
        self.revealing.set(true);
        self.display(
            file,
            file.initial_mode(self.settings.get().markdown_preview),
        );
        self.revealing.set(false);
        // The signature move: the file comes up from behind the paper; the bars stay still.
        fade_in(self.shown(), REVEAL);
    }

    /// Opens the find bar over the text or hex view.
    pub fn show_find_bar(&self) {
        // Tag 1 is NSTextFinderAction.showFindInterface.
        let item = NSMenuItem::new(self.window.mtm());
        item.setTag(1);
        self.window.makeFirstResponder(Some(&self.text));
        unsafe { self.text.performTextFinderAction(Some(&item)) };
    }

    /// Selects and flashes the line that starts at file offset `at`.
    pub fn select_line(&self, file: &OpenFile, at: u64) {
        let Some(start) = file.encoding.and_then(|e| e.units_before(&file.page, at)) else {
            return;
        };
        self.flash(line_range(&self.text.string(), start));
    }

    /// Selects the match of `query` that starts at file offset `at` and flashes it. A match that
    /// runs past the page end is selected up to the end of the page.
    pub fn select_match(&self, file: &OpenFile, at: u64, query: &str) {
        let Some(start) = file.encoding.and_then(|e| e.units_before(&file.page, at)) else {
            return;
        };
        let total = self.text.string().length();
        let start = start.min(total);
        self.flash(NSRange::new(
            start,
            query.encode_utf16().count().min(total - start),
        ));
    }

    fn flash(&self, range: NSRange) {
        self.window.makeFirstResponder(Some(&self.text));
        self.text.setSelectedRange(range);
        self.text.scrollRangeToVisible(range);
        self.text.showFindIndicatorForRange(range);
    }

    /// Shows or hides the line numbers after View > Show Line Numbers changed.
    pub fn refresh_ruler(&self) {
        self.scroll
            .setRulersVisible(self.line_numbers.get() && self.mode() == Mode::Text);
    }

    /// Wraps long lines at the pane edge, or lets them run on with a horizontal scroller.
    pub fn set_wrap(&self, wrap: bool) {
        let Some(container) = (unsafe { self.text.textContainer() }) else {
            return;
        };
        let far = 1.0e7;
        self.scroll.setHasHorizontalScroller(!wrap);
        self.text.setHorizontallyResizable(!wrap);
        self.text.setMaxSize(NSSize::new(far, far));
        container.setWidthTracksTextView(wrap);
        if wrap {
            let width = self.scroll.contentSize().width;
            self.text
                .setFrameSize(NSSize::new(width, self.text.frame().size.height));
        } else {
            container.setContainerSize(NSSize::new(far, far));
        }
        // Re-lays out text already shown so the change takes effect without reopening the file.
        self.text.sizeToFit();
    }

    /// Shows a reread file in the same view, keeping the scroll position or following the end.
    pub fn reloaded(&self, file: &OpenFile) {
        let clip = self.scroll.contentView();
        let visible = clip.documentVisibleRect();
        let height = self.text.frame().size.height;
        let at_end = visible.origin.y + visible.size.height >= height - 1.0;
        self.display(file, self.mode());
        if let Some(view) = self.preview.as_ref().filter(|view| !view.isHidden()) {
            // The item URL is unchanged, so Quick Look must be told to read it again.
            unsafe { view.refreshPreviewItem() };
        }
        if at_end {
            let end = self.text.string().length();
            self.text.scrollRangeToVisible(NSRange::new(end, 0));
        } else {
            clip.scrollToPoint(visible.origin);
            self.scroll.reflectScrolledClipView(&clip);
        }
    }

    pub fn display(&self, file: &OpenFile, requested: Mode) {
        let decoded = file
            .encoding
            .and_then(|encoding| encoding.decode(&file.page));
        // 텍스트 파일의 Quick Look은 텍스트 보기와 같은 내용이라 미리보기를 내지 않습니다.
        let can_preview = file.has_preview() && (self.preview.is_some() || file.rendered.is_some());
        let old = self.shown().retain();
        let mode = match requested {
            Mode::Preview if !can_preview && decoded.is_some() => Mode::Text,
            Mode::Preview if !can_preview => Mode::Hex,
            Mode::Text if decoded.is_none() => Mode::Hex,
            other => other,
        };
        self.mode.set(mode);
        self.can.set((can_preview, decoded.is_some()));
        self.sync_modes();
        let show_preview = mode == Mode::Preview;
        let source = file.rendered.as_ref().filter(|_| show_preview);
        let native = file
            .native_preview()
            .filter(|_| show_preview && source.is_none());
        let pdf = (native == Some(Native::Pdf))
            .then(|| unsafe { PDFDocument::initWithURL(PDFDocument::alloc(), &file.url) })
            .flatten();
        let image = (native == Some(Native::Image))
            .then(|| NSImage::initWithContentsOfURL(NSImage::alloc(), &file.url))
            .flatten();
        // Files PDFKit or NSImage cannot read still get Quick Look.
        let show_quick_look = show_preview && source.is_none() && pdf.is_none() && image.is_none();
        self.show_native(pdf.as_deref(), image.as_deref());
        if let Some(view) = &self.preview {
            // NSURL conforms to QLPreviewItem. Clearing the item also stops media on a mode change.
            if show_quick_look || !view.isHidden() {
                unsafe {
                    view.setPreviewItem(
                        show_quick_look.then(|| ProtocolObject::from_ref(&*file.url)),
                    )
                };
            }
            view.setHidden(!show_quick_look);
        }
        if source.is_some() || !self.markdown_view.isHidden() {
            let html = source
                .map(|s| s.html(self.settings.get().allow_remote_images))
                .unwrap_or_default();
            // Relative links and images resolve against the markdown file's folder.
            let base = source
                .filter(|s| matches!(s, Rendered::Markdown(_)))
                .and(file.url.URLByDeletingLastPathComponent());
            let text = |url: Option<Retained<NSString>>| url.map(|u| u.to_string());
            *self.markdown_document.borrow_mut() = (
                text(base.as_deref().and_then(|url| url.absoluteString()))
                    .unwrap_or_else(|| "about:blank".to_owned()),
                text(file.url.absoluteString()).unwrap_or_default(),
            );
            unsafe {
                self.markdown_view
                    .loadHTMLString_baseURL(&NSString::from_str(&html), base.as_deref())
            };
        }
        self.markdown_view.setHidden(source.is_none());
        self.scroll.setHidden(show_preview);
        if !show_preview {
            let (content, font) = if mode == Mode::Text {
                (
                    decoded.unwrap_or_default(),
                    NSFont::systemFontOfSize(self.settings.get().text_font_size),
                )
            } else {
                (
                    format_hex(file.page.bytes(), file.page.offset()),
                    NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
                )
            };
            self.text.setFont(Some(&font));
            self.text.setTextColor(Some(&NSColor::textColor()));
            if mode == Mode::Text {
                let lines = content.matches('\n').count() as u64;
                self.ruler.show(file.first_line, lines);
            }
            self.text.setString(&NSString::from_str(&content));
            self.text.setSelectedRange(NSRange::new(0, 0));
            self.text.scrollRangeToVisible(NSRange::new(0, 0));
        }
        self.refresh_ruler();

        if !self.revealing.get() {
            self.cross_fade(&old);
        }

        let s = strings();
        // Quick Look is showing the file as a document, so name its kind rather than "binary".
        let quick_look_kind = show_quick_look.then(|| file.kind_name()).flatten();
        let kind = match (file.byte_len(), mode, file.encoding, quick_look_kind) {
            (0, _, _, _) => s.empty_file.to_owned(),
            _ if source.is_some() => source.map(Rendered::label).unwrap_or_default().to_owned(),
            (_, _, _, Some(name)) => name,
            (_, Mode::Text, Some(encoding), _) => encoding.label().to_owned(),
            (_, Mode::Hex, _, _) if requested == Mode::Text => s.hex_page.to_owned(),
            (_, _, Some(encoding), _) => encoding.label().to_owned(),
            _ => s.binary.to_owned(),
        };
        self.status.setStringValue(&NSString::from_str(&kind));
        self.size
            .setStringValue(&NSString::from_str(&(s.bytes)(file.byte_len())));
        self.pager.setHidden(show_preview || file.page_count() == 1);
        self.set_page_number(file.page_number());
        self.page_total
            .setStringValue(&NSString::from_str(&format!("/ {}", file.page_count())));
        self.previous.setEnabled(file.page_number() > 1);
        self.next.setEnabled(file.page_number() < file.page_count());
    }

    /// Puts the PDF or image view on screen, or takes both off when neither is given.
    fn show_native(&self, pdf: Option<&PDFDocument>, image: Option<&NSImage>) {
        unsafe { self.pdf_view.setDocument(pdf) };
        self.image_view.setImage(image);
        for (view, on) in [
            (&**self.pdf_view as &NSView, pdf.is_some()),
            (&self.image_view, image.is_some()),
        ] {
            if !on {
                view.removeFromSuperview();
            } else if !view.isDescendantOf(&self.native) {
                fill(&self.native, view, 0.0, 0.0);
            }
        }
        self.native.setHidden(pdf.is_none() && image.is_none());
    }

    /// The content view on screen: markdown, Quick Look, or the text/hex scroll view.
    fn shown(&self) -> &NSView {
        match &self.preview {
            _ if !self.markdown_view.isHidden() => &self.markdown_view,
            _ if !self.native.isHidden() => &self.native,
            Some(view) if !view.isHidden() => view,
            _ => &self.scroll,
        }
    }

    /// Keeps `old` on screen while the newly shown view takes its place, then hides it.
    fn cross_fade(&self, old: &Retained<NSView>) {
        let new = self.shown();
        if std::ptr::eq(&**old, new)
            || NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
        {
            return;
        }
        // Subview order: scroll view, Quick Look, markdown. The upper view does the fading.
        let rank = |view: &NSView| {
            [&*self.scroll as &NSView, &self.markdown_view]
                .iter()
                .position(|v| std::ptr::eq(*v, view))
                .map_or(1, |i| i * 2)
        };
        let new_on_top = rank(new) > rank(old);
        old.setHidden(false);
        if new_on_top {
            new.setAlphaValue(0.0);
        }
        let generation = self.switches.get() + 1;
        self.switches.set(generation);
        let (switches, old, new) = (self.switches.clone(), old.clone(), new.retain());
        let changes = RcBlock::new({
            let (old, new) = (old.clone(), new.clone());
            move |context: NonNull<NSAnimationContext>| {
                // AppKit passes the current, valid animation context.
                unsafe { context.as_ref() }.setDuration(SWITCH);
                if new_on_top {
                    new.animator().setAlphaValue(1.0);
                } else {
                    old.animator().setAlphaValue(0.0);
                }
            }
        });
        let done = RcBlock::new(move || {
            if switches.get() == generation {
                old.setHidden(true);
            }
            old.setAlphaValue(1.0);
            new.setAlphaValue(1.0);
        });
        NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&done));
    }

    pub fn markdown_document(&self) -> (String, String) {
        self.markdown_document.borrow().clone()
    }

    /// Changes only the font, so the reading position and selection stay put.
    pub fn set_text_font_size(&self, size: f64) {
        if self.mode() != Mode::Text || self.shown_url.borrow().is_none() {
            return;
        }
        // Keep the first visible character on top; the old offset lands elsewhere once lines resize.
        let top = self
            .text
            .characterIndexForInsertionAtPoint(self.text.visibleRect().origin);
        self.text.setFont(Some(&NSFont::systemFontOfSize(size)));
        // Asking for the layout manager keeps this text view on TextKit 1, which is fine for plain text.
        if let Some(layout) = unsafe { self.text.layoutManager() } {
            let glyph = layout.glyphIndexForCharacterAtIndex(top);
            // A null range pointer is allowed; the call lays out text up to this glyph.
            let line = unsafe {
                layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
            };
            let inset = self.text.textContainerOrigin();
            self.text
                .scrollPoint(NSPoint::new(0.0, line.origin.y + inset.y));
        }
    }

    pub fn set_page_number(&self, number: u64) {
        self.page_input
            .setStringValue(&NSString::from_str(&number.to_string()));
    }
}

/// 보기 버튼을 [미리보기,] 텍스트, 16진수로 맞춥니다. 각 버튼의 태그가 `Mode` 값입니다.
fn set_mode_segments(modes: &NSSegmentedControl, with_preview: bool) {
    let s = strings();
    let all = [
        (Mode::Preview, s.mode_preview),
        (Mode::Text, s.mode_text),
        (Mode::Hex, s.mode_hex),
    ];
    let shown: Vec<_> = all
        .into_iter()
        .filter(|(mode, _)| with_preview || *mode != Mode::Preview)
        .collect();
    if modes.segmentCount() == shown.len() as isize {
        return;
    }
    modes.setSegmentCount(shown.len() as isize);
    for (segment, (mode, title)) in shown.into_iter().enumerate() {
        modes.setLabel_forSegment(&NSString::from_str(title), segment as isize);
        modes.setTag_forSegment(mode as isize, segment as isize);
    }
}

fn mode_of_segment(modes: &NSSegmentedControl, segment: isize) -> Mode {
    match modes.tagForSegment(segment) {
        0 => Mode::Preview,
        1 => Mode::Text,
        _ => Mode::Hex,
    }
}
