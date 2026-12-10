use super::file::{Mode, OpenFile};
use super::files_sidebar;
use super::markdown;
use super::settings::Settings;
use super::slide::{self, Slide};
use super::strings::strings;
use super::Delegate;
use block2::RcBlock;
use moru_reader::format_hex;
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{sel, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibility, NSAnimatablePropertyContainer, NSAnimationContext, NSAppearance,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSBackingStoreType, NSBox, NSBoxType, NSButton,
    NSColor, NSFont, NSImage, NSImageSymbolConfiguration, NSImageView, NSLayoutAttribute,
    NSLayoutGuide, NSScrollView, NSSegmentedControl, NSSplitView, NSSplitViewDividerStyle,
    NSStackView, NSTextField, NSTextView, NSTitlebarAccessoryViewController,
    NSTitlebarSeparatorStyle, NSUserInterfaceLayoutOrientation, NSView, NSVisualEffectMaterial,
    NSVisualEffectView, NSWindow, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    ns_string, MainThreadMarker, NSArray, NSNumber, NSObjectNSKeyValueCoding, NSPoint, NSRange,
    NSRect, NSSize, NSString,
};
use objc2_quick_look_ui::{QLPreviewView, QLPreviewViewStyle};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebpagePreferences};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

const TOOLBAR_HEIGHT: f64 = 40.0;
const FOOTER_HEIGHT: f64 = 32.0;
/// File-open reveal and view-switch cross-fade, in seconds.
const REVEAL: f64 = 0.16;
const SWITCH: f64 = 0.12;
const STATUS_HEIGHT: f64 = 24.0;

pub(super) struct ReaderWindow {
    pub window: Retained<NSWindow>,
    /// 원격 파일 목록이 들어갈 왼쪽 칸. 접속하기 전에는 숨깁니다.
    pub sidebar: Retained<Slide>,
    /// 창 아래의 연결 상태바. 접속하기 전에는 숨깁니다.
    pub status_bar: Retained<NSView>,
    /// 내장 터미널이 들어갈 칸. 파일 보기 위에 놓이며 접속하기 전에는 숨깁니다.
    terminal_slot: Retained<NSView>,
    welcome: Retained<NSStackView>,
    reader: Retained<NSView>,
    modes: Retained<NSSegmentedControl>,
    scroll: Retained<NSScrollView>,
    text: Retained<NSTextView>,
    preview: Option<Retained<QLPreviewView>>,
    markdown_view: Retained<WKWebView>,
    /// Base URL and markdown file URL last loaded into `markdown_view`, for its navigation policy.
    markdown_document: RefCell<(String, String)>,
    settings: Cell<Settings>,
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

impl ReaderWindow {
    pub fn new(delegate: &Delegate) -> Self {
        let mtm = delegate.mtm();
        // The window is retained by this struct for its lifetime, including after close.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(860.0, 560.0)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable
                    // Content runs under the translucent title bar, like light behind paper.
                    | NSWindowStyleMask::FullSizeContentView,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(ns_string!("Moru"));
        window.setBackgroundColor(Some(&paper()));
        // Empty window: no content behind the bar, so let the paper run through it.
        window.setTitlebarAppearsTransparent(true);
        window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::Line);
        window.setContentMinSize(NSSize::new(660.0, 320.0));
        window.center();

        let (sidebar, root, status_bar) = split(delegate, &window);
        let welcome = welcome_view(delegate, &root);
        let reader = NSView::new(mtm);
        fill(&root, &reader, 0.0, 0.0);
        reader.setHidden(true);

        let open = icon_button(delegate, "folder", strings().open_file, sel!(openDocument:));
        let modes = NSSegmentedControl::new(mtm);
        modes.setSelectedSegmentBezelColor(Some(&segment_indigo()));
        modes.setEnabled(false);
        modes.setSegmentCount(3);
        let s = strings();
        for (i, title) in [s.mode_preview, s.mode_text, s.mode_hex].iter().enumerate() {
            modes.setLabel_forSegment(&NSString::from_str(title), i as isize);
        }
        // Delegate implements changeMode: with the single sender argument.
        unsafe {
            modes.setTarget(Some(delegate));
            modes.setAction(Some(sel!(changeMode:)));
        }
        // The view row lives in the title bar's own translucent material, under the title.
        let toolbar = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::ZERO, NSSize::new(860.0, TOOLBAR_HEIGHT)),
        );
        for view in [&**modes as &NSView, &**open] {
            attach(&toolbar, view);
            view.centerYAnchor()
                .constraintEqualToAnchor(&toolbar.centerYAnchor())
                .setActive(true);
        }
        modes
            .centerXAnchor()
            .constraintEqualToAnchor(&toolbar.centerXAnchor())
            .setActive(true);
        open.trailingAnchor()
            .constraintEqualToAnchor_constant(&toolbar.trailingAnchor(), -14.0)
            .setActive(true);
        // Drawn here because the system title bar separator does not show over the accessory.
        hairline(mtm, &toolbar)
            .bottomAnchor()
            .constraintEqualToAnchor(&toolbar.bottomAnchor())
            .setActive(true);
        let accessory = NSTitlebarAccessoryViewController::new(mtm);
        accessory.setView(&toolbar);
        accessory.setLayoutAttribute(NSLayoutAttribute::Bottom);
        window.addTitlebarAccessoryViewController(&accessory);
        // Below the title bar and its accessory; views that cannot inset their content start here.
        let top = window
            .contentLayoutGuide()
            .and_then(|guide| guide.downcast::<NSLayoutGuide>().ok())
            .expect("NSWindow content layout guide")
            .topAnchor();

        let scroll = NSTextView::scrollableTextView(mtm);
        let text = scroll
            .documentView()
            .and_then(|view| view.downcast::<NSTextView>().ok())
            .expect("scrollableTextView contains an NSTextView");
        text.setRichText(false);
        text.setEditable(false);
        text.setSelectable(true);
        text.setTextContainerInset(NSSize::new(28.0, 20.0));
        text.setBackgroundColor(&paper());
        scroll.setBackgroundColor(&paper());
        // The scroll view insets its own content below the title bar, so text scrolls under it.
        fill(&reader, &scroll, 0.0, FOOTER_HEIGHT);

        // Normal style embeds a read-only Quick Look view; it closes with its window.
        let preview = unsafe {
            QLPreviewView::initWithFrame_style(
                QLPreviewView::alloc(mtm),
                scroll.frame(),
                QLPreviewViewStyle::Normal,
            )
        };
        if let Some(view) = &preview {
            fill_below(&reader, view, &top, FOOTER_HEIGHT);
            view.setHidden(true);
        }
        let markdown_view = markdown_view(mtm, scroll.frame());
        // The delegate outlives the window and implements the navigation policy method.
        unsafe { markdown_view.setNavigationDelegate(Some(ProtocolObject::from_ref(delegate))) };
        fill_below(&reader, &markdown_view, &top, FOOTER_HEIGHT);
        markdown_view.setHidden(true);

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
        let info =
            NSStackView::stackViewWithViews(&NSArray::<NSView>::from_slice(&[&pager, &size]), mtm);
        info.setSpacing(16.0);
        let footer = bar(mtm, &reader, &kind, &info, FOOTER_HEIGHT);
        footer
            .bottomAnchor()
            .constraintEqualToAnchor(&reader.bottomAnchor())
            .setActive(true);

        let terminal_slot = NSView::new(mtm);
        fill_below(&root, &terminal_slot, &top, 0.0);
        terminal_slot.setHidden(true);

        Self {
            window,
            sidebar,
            status_bar,
            terminal_slot,
            welcome,
            reader,
            modes,
            scroll,
            text,
            preview,
            markdown_view,
            markdown_document: RefCell::default(),
            settings: Cell::default(),
            status,
            switches: Rc::default(),
            revealing: Cell::new(false),
            size,
            pager,
            page_input,
            page_total,
            previous,
            next,
        }
    }

    /// 터미널을 넣을 칸과, 터미널을 보이는 동안 숨길 화면.
    pub fn terminal_parts(&self) -> (Retained<NSView>, [Retained<NSView>; 2]) {
        let welcome: &NSView = &self.welcome;
        (
            self.terminal_slot.clone(),
            [welcome.retain(), self.reader.clone()],
        )
    }

    pub fn mode(&self) -> Mode {
        match self.modes.selectedSegment() {
            0 => Mode::Preview,
            1 => Mode::Text,
            _ => Mode::Hex,
        }
    }

    pub fn opened(&self, file: &OpenFile, name: &NSString) {
        self.window.setRepresentedURL(Some(&file.url));
        self.window.setTitle(name);
        self.window.setTitlebarAppearsTransparent(false);
        self.welcome.setHidden(true);
        self.reader.setHidden(false);
        self.modes.setEnabled(true);
        self.revealing.set(true);
        self.display(
            file,
            file.initial_mode(self.settings.get().markdown_preview),
        );
        self.revealing.set(false);
        // The signature move: the file comes up from behind the paper; the bars stay still.
        fade_in(self.shown(), REVEAL);
    }

    pub fn display(&self, file: &OpenFile, requested: Mode) {
        let decoded = file
            .encoding
            .and_then(|encoding| encoding.decode(&file.page));
        let can_preview = self.preview.is_some() || file.markdown.is_some();
        let old = self.shown().retain();
        let mode = match requested {
            Mode::Preview if !can_preview => Mode::Hex,
            Mode::Text if decoded.is_none() => Mode::Hex,
            other => other,
        };
        self.modes
            .setEnabled_forSegment(can_preview, Mode::Preview as isize);
        self.modes
            .setEnabled_forSegment(decoded.is_some(), Mode::Text as isize);
        self.modes.setSelectedSegment(mode as isize);
        let show_preview = mode == Mode::Preview;
        let source = file.markdown.as_deref().filter(|_| show_preview);
        let show_quick_look = show_preview && source.is_none();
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
                .map(|s| markdown::render_html(s, self.settings.get().allow_remote_images))
                .unwrap_or_default();
            // Relative links and images resolve against the markdown file's folder.
            let base = source.and(file.url.URLByDeletingLastPathComponent());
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
            self.text.setString(&NSString::from_str(&content));
            self.text.setSelectedRange(NSRange::new(0, 0));
            self.text.scrollRangeToVisible(NSRange::new(0, 0));
        }

        if !self.revealing.get() {
            self.cross_fade(&old);
        }

        let s = strings();
        // Quick Look is showing the file as a document, so name its kind rather than "binary".
        let quick_look_kind = show_quick_look.then(|| file.kind_name()).flatten();
        let kind = match (file.byte_len(), mode, file.encoding, quick_look_kind) {
            (0, _, _, _) => s.empty_file.to_owned(),
            _ if source.is_some() => s.markdown.to_owned(),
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

    /// The content view on screen: markdown, Quick Look, or the text/hex scroll view.
    fn shown(&self) -> &NSView {
        match &self.preview {
            _ if !self.markdown_view.isHidden() => &self.markdown_view,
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
        if self.mode() != Mode::Text {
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

    pub fn settings(&self) -> Settings {
        self.settings.get()
    }

    pub fn set_settings(&self, settings: Settings) {
        self.settings.set(settings);
    }

    pub fn set_page_number(&self, number: u64) {
        self.page_input
            .setStringValue(&NSString::from_str(&number.to_string()));
    }
}

/// 창을 왼쪽 사이드바, 오른쪽 파일 보기, 아래 상태바로 나눕니다.
/// 숨긴 사이드바와 상태바는 자리를 차지하지 않습니다.
fn split(
    delegate: &Delegate,
    window: &NSWindow,
) -> (Retained<Slide>, Retained<NSView>, Retained<NSView>) {
    let mtm = delegate.mtm();
    let split = NSSplitView::new(mtm);
    // 대리자는 창보다 오래 살며, 숨긴 사이드바의 구분선을 감춥니다.
    split.setDelegate(Some(ProtocolObject::from_ref(delegate)));
    split.setVertical(true);
    split.setDividerStyle(NSSplitViewDividerStyle::Thin);
    let effect = NSVisualEffectView::new(mtm);
    effect.setMaterial(NSVisualEffectMaterial::Sidebar);
    let sidebar = Retained::into_super(effect);
    let content = NSView::new(mtm);
    split.addArrangedSubview(&sidebar);
    split.addArrangedSubview(&content);
    // 창 크기를 바꾸면 파일 보기가 늘고 줄어듭니다.
    split.setHoldingPriority_forSubviewAtIndex(260.0, 0);
    let [minimum, _] = [&sidebar, &content].map(|view| {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        let minimum = view
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(240.0);
        minimum.setActive(true);
        minimum
    });
    let preferred = sidebar
        .widthAnchor()
        .constraintEqualToConstant(files_sidebar::WIDTH);
    // 구분선을 끌면 바뀔 수 있는 기본 너비입니다.
    preferred.setPriority(slide::RESTING_PRIORITY);
    preferred.setActive(true);
    sidebar.setHidden(true);

    let status_bar = NSView::new(mtm);
    status_bar.setHidden(true);
    let stack = NSStackView::stackViewWithViews(
        &NSArray::<NSView>::from_slice(&[&split, &status_bar]),
        mtm,
    );
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setSpacing(0.0);
    for view in [&split as &NSView, &status_bar] {
        view.widthAnchor()
            .constraintEqualToAnchor(&stack.widthAnchor())
            .setActive(true);
    }
    status_bar
        .heightAnchor()
        .constraintEqualToConstant(STATUS_HEIGHT)
        .setActive(true);
    window.setContentView(Some(&stack));
    let sidebar = Slide::new(mtm, sidebar, minimum, preferred);
    (sidebar, content, status_bar)
}

fn markdown_view(mtm: MainThreadMarker, frame: NSRect) -> Retained<WKWebView> {
    // Plain WebKit objects created on the main thread; scripts in documents never run.
    unsafe {
        let page = WKWebpagePreferences::new(mtm);
        page.setAllowsContentJavaScript(false);
        let configuration = WKWebViewConfiguration::new(mtm);
        configuration.setDefaultWebpagePreferences(Some(&page));
        let view =
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &configuration);
        // The default white page flashes in dark mode while a document loads; show the paper instead.
        view.setValue_forKey(
            Some(&NSNumber::new_bool(false)),
            ns_string!("drawsBackground"),
        );
        view
    }
}

fn button(delegate: &Delegate, title: &str, action: Sel) -> Retained<NSButton> {
    // All call sites pass a single-sender action implemented by Delegate.
    unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(delegate),
            Some(action),
            delegate.mtm(),
        )
    }
}

/// A toolbar-style icon button; the title becomes its tooltip and accessibility label.
fn icon_button(delegate: &Delegate, symbol: &str, title: &str, action: Sel) -> Retained<NSButton> {
    let title = NSString::from_str(title);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&title),
    )
    .expect("SF Symbol available on macOS 11");
    // The action is a single-sender method implemented by Delegate.
    let button = unsafe {
        NSButton::buttonWithImage_target_action(
            &image,
            Some(delegate),
            Some(action),
            delegate.mtm(),
        )
    };
    // A bordered toolbar bezel paints its symbol in the accent colour and ignores the tint.
    button.setBordered(false);
    // Monochrome like other Mac toolbar icons; indigo stays reserved for the selected view.
    button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    button.setToolTip(Some(&title));
    button.setAccessibilityLabel(Some(&title));
    button
}

fn welcome_view(delegate: &Delegate, root: &NSView) -> Retained<NSStackView> {
    // Open… sits in the title bar from the first moment; the empty window holds one mark only.
    let mtm = delegate.mtm();
    let symbol = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        ns_string!("rectangle.split.2x2"),
        None,
    );
    let icon = NSImageView::new(mtm);
    icon.setImage(symbol.as_deref());
    icon.setSymbolConfiguration(Some(
        &NSImageSymbolConfiguration::configurationWithPointSize_weight(44.0, -0.4),
    ));
    icon.setContentTintColor(Some(&lattice()));
    icon.widthAnchor()
        .constraintEqualToConstant(54.0)
        .setActive(true);
    icon.heightAnchor()
        .constraintEqualToConstant(54.0)
        .setActive(true);
    let prompt = NSTextField::labelWithString(&NSString::from_str(strings().choose_file), mtm);
    prompt.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    prompt.setTextColor(Some(&NSColor::secondaryLabelColor()));
    let stack =
        NSStackView::stackViewWithViews(&NSArray::<NSView>::from_slice(&[&icon, &prompt]), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::CenterX);
    stack.setSpacing(14.0);
    attach(root, &stack);
    stack
        .centerXAnchor()
        .constraintEqualToAnchor(&root.centerXAnchor())
        .setActive(true);
    stack
        .centerYAnchor()
        .constraintEqualToAnchor(&root.centerYAnchor())
        .setActive(true);
    stack
}

fn attach(parent: &NSView, child: &NSView) {
    child.setTranslatesAutoresizingMaskIntoConstraints(false);
    parent.addSubview(child);
}

fn fill(parent: &NSView, child: &NSView, top: f64, bottom: f64) {
    attach(parent, child);
    child
        .leadingAnchor()
        .constraintEqualToAnchor(&parent.leadingAnchor())
        .setActive(true);
    child
        .trailingAnchor()
        .constraintEqualToAnchor(&parent.trailingAnchor())
        .setActive(true);
    child
        .topAnchor()
        .constraintEqualToAnchor_constant(&parent.topAnchor(), top)
        .setActive(true);
    child
        .bottomAnchor()
        .constraintEqualToAnchor_constant(&parent.bottomAnchor(), -bottom)
        .setActive(true);
}

/// A full-width separator line inside `row`; the caller pins its top or bottom.
fn hairline(mtm: MainThreadMarker, row: &NSView) -> Retained<NSBox> {
    let rail = NSBox::new(mtm);
    rail.setBoxType(NSBoxType::Separator);
    attach(row, &rail);
    rail.leadingAnchor()
        .constraintEqualToAnchor(&row.leadingAnchor())
        .setActive(true);
    rail.trailingAnchor()
        .constraintEqualToAnchor(&row.trailingAnchor())
        .setActive(true);
    rail
}

fn bar(
    mtm: MainThreadMarker,
    parent: &NSView,
    left: &NSView,
    right: &NSView,
    height: f64,
) -> Retained<NSView> {
    // Transparent, so the window's paper ground shows through under a hairline rail.
    let row = NSView::new(mtm);
    attach(parent, &row);
    let rail = hairline(mtm, &row);
    rail.topAnchor()
        .constraintEqualToAnchor(&row.topAnchor())
        .setActive(true);
    row.leadingAnchor()
        .constraintEqualToAnchor(&parent.leadingAnchor())
        .setActive(true);
    row.trailingAnchor()
        .constraintEqualToAnchor(&parent.trailingAnchor())
        .setActive(true);
    row.heightAnchor()
        .constraintEqualToConstant(height)
        .setActive(true);
    for view in [left, right] {
        attach(&row, view);
        view.centerYAnchor()
            .constraintEqualToAnchor(&row.centerYAnchor())
            .setActive(true);
    }
    left.leadingAnchor()
        .constraintEqualToAnchor_constant(&row.leadingAnchor(), 16.0)
        .setActive(true);
    right
        .trailingAnchor()
        .constraintEqualToAnchor_constant(&row.trailingAnchor(), -16.0)
        .setActive(true);
    left.trailingAnchor()
        .constraintLessThanOrEqualToAnchor_constant(&right.leadingAnchor(), -10.0)
        .setActive(true);
    row
}

fn fill_below(
    parent: &NSView,
    child: &NSView,
    top: &objc2_app_kit::NSLayoutYAxisAnchor,
    bottom: f64,
) {
    attach(parent, child);
    child
        .leadingAnchor()
        .constraintEqualToAnchor(&parent.leadingAnchor())
        .setActive(true);
    child
        .trailingAnchor()
        .constraintEqualToAnchor(&parent.trailingAnchor())
        .setActive(true);
    child
        .topAnchor()
        .constraintEqualToAnchor(top)
        .setActive(true);
    child
        .bottomAnchor()
        .constraintEqualToAnchor_constant(&parent.bottomAnchor(), -bottom)
        .setActive(true);
}

/// Fades a view up from transparent; an instant swap when the user asks for reduced motion.
fn fade_in(view: &NSView, seconds: f64) {
    if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
        view.setAlphaValue(1.0);
        return;
    }
    view.setAlphaValue(0.0);
    let changes = RcBlock::new(|context: NonNull<NSAnimationContext>| {
        // AppKit passes the current, valid animation context.
        unsafe { context.as_ref() }.setDuration(seconds);
        view.animator().setAlphaValue(1.0);
    });
    NSAnimationContext::runAnimationGroup(&changes);
}

/// The window's paper ground: warm grey-white in light mode, lacquer in dark mode.
fn paper() -> Retained<NSColor> {
    dynamic((0.969, 0.965, 0.949), (0.090, 0.086, 0.082))
}

/// 쪽빛 indigo, used only for the selected view and the status chip.
/// Indigo deep enough under the segment's white label in both modes (>4.5:1).
fn segment_indigo() -> Retained<NSColor> {
    dynamic((0.184, 0.294, 0.486), (0.290, 0.408, 0.651))
}

fn indigo() -> Retained<NSColor> {
    dynamic((0.184, 0.294, 0.486), (0.427, 0.557, 0.808))
}

/// Lattice brown for the empty window's mark.
fn lattice() -> Retained<NSColor> {
    dynamic((0.369, 0.322, 0.282), (0.651, 0.604, 0.557))
}

fn dynamic(light: (f64, f64, f64), dark: (f64, f64, f64)) -> Retained<NSColor> {
    let srgb = |(r, g, b): (f64, f64, f64)| -> &'static NSColor {
        // Leaked once per colour so the provider can hand back pointers that stay valid.
        Box::leak(Box::new(NSColor::colorWithSRGBRed_green_blue_alpha(
            r, g, b, 1.0,
        )))
    };
    let (light, dark) = (srgb(light), srgb(dark));
    let provider = RcBlock::new(move |appearance: NonNull<NSAppearance>| {
        // AppKit passes the appearance it is resolving the colour for.
        let names =
            unsafe { NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) };
        let best = unsafe { appearance.as_ref() }.bestMatchFromAppearancesWithNames(&names);
        let is_dark = best.is_some_and(|name| unsafe { &*name == NSAppearanceNameDarkAqua });
        NonNull::from(if is_dark { dark } else { light })
    });
    // The provider returns pointers to the leaked colours above, which live for the process.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
}
