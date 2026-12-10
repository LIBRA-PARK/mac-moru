use super::file::{Mode, OpenFile};
use super::markdown;
use super::settings::Settings;
use super::strings::strings;
use super::Delegate;
use moru_reader::format_hex;
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{sel, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSFont, NSImage, NSImageSymbolConfiguration,
    NSImageView, NSLayoutAttribute, NSScrollView, NSSegmentedControl, NSStackView, NSTextField,
    NSTextView, NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    ns_string, MainThreadMarker, NSArray, NSPoint, NSRange, NSRect, NSSize, NSString,
};
use objc2_quick_look_ui::{QLPreviewView, QLPreviewViewStyle};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebpagePreferences};
use std::cell::{Cell, RefCell};

const HEADER_HEIGHT: f64 = 54.0;
const FOOTER_HEIGHT: f64 = 42.0;

pub(super) struct ReaderWindow {
    pub window: Retained<NSWindow>,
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
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(ns_string!("Moru"));
        window.setContentMinSize(NSSize::new(660.0, 320.0));
        window.center();

        let root = window.contentView().expect("NSWindow content view");
        let welcome = welcome_view(delegate, &root);
        let reader = NSView::new(mtm);
        fill(&root, &reader, 0.0, 0.0);
        reader.setHidden(true);

        let open = button(delegate, strings().open_file, sel!(openDocument:));
        let modes = NSSegmentedControl::new(mtm);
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
        let header = bar(mtm, &reader, &open, &modes, HEADER_HEIGHT);
        header
            .topAnchor()
            .constraintEqualToAnchor(&reader.topAnchor())
            .setActive(true);

        let scroll = NSTextView::scrollableTextView(mtm);
        let text = scroll
            .documentView()
            .and_then(|view| view.downcast::<NSTextView>().ok())
            .expect("scrollableTextView contains an NSTextView");
        text.setRichText(false);
        text.setEditable(false);
        text.setSelectable(true);
        text.setTextContainerInset(NSSize::new(18.0, 16.0));
        fill(&reader, &scroll, HEADER_HEIGHT, FOOTER_HEIGHT);

        // Normal style embeds a read-only Quick Look view; it closes with its window.
        let preview = unsafe {
            QLPreviewView::initWithFrame_style(
                QLPreviewView::alloc(mtm),
                scroll.frame(),
                QLPreviewViewStyle::Normal,
            )
        };
        if let Some(view) = &preview {
            fill(&reader, view, HEADER_HEIGHT, FOOTER_HEIGHT);
            view.setHidden(true);
        }
        let markdown_view = markdown_view(mtm, scroll.frame());
        // The delegate outlives the window and implements the navigation policy method.
        unsafe { markdown_view.setNavigationDelegate(Some(ProtocolObject::from_ref(delegate))) };
        fill(&reader, &markdown_view, HEADER_HEIGHT, FOOTER_HEIGHT);
        markdown_view.setHidden(true);

        let status = NSTextField::labelWithString(ns_string!(""), mtm);
        status.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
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
        let pager = NSStackView::stackViewWithViews(
            &NSArray::<NSView>::from_slice(&[&previous, &page_input, &page_total, &next]),
            mtm,
        );
        pager.setSpacing(6.0);
        let footer = bar(mtm, &reader, &status, &pager, FOOTER_HEIGHT);
        footer
            .bottomAnchor()
            .constraintEqualToAnchor(&reader.bottomAnchor())
            .setActive(true);

        Self {
            window,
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
            pager,
            page_input,
            page_total,
            previous,
            next,
        }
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
        self.welcome.setHidden(true);
        self.reader.setHidden(false);
        self.display(
            file,
            file.initial_mode(self.settings.get().markdown_preview),
        );
    }

    pub fn display(&self, file: &OpenFile, requested: Mode) {
        let decoded = file
            .encoding
            .and_then(|encoding| encoding.decode(&file.page));
        let can_preview = self.preview.is_some() || file.markdown.is_some();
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

        let s = strings();
        let size = (s.bytes)(file.byte_len());
        let status = match (file.byte_len(), mode, file.encoding) {
            (0, _, _) => format!("{} · {size}", s.empty_file),
            _ if source.is_some() => format!("{} · {size}", s.markdown),
            (_, Mode::Text, Some(encoding)) => format!("{} · {size}", encoding.label()),
            (_, Mode::Hex, _) if requested == Mode::Text => {
                format!("{} · {size}", s.hex_page)
            }
            _ => size,
        };
        self.status.setStringValue(&NSString::from_str(&status));
        self.pager.setHidden(show_preview || file.page_count() == 1);
        self.set_page_number(file.page_number());
        self.page_total
            .setStringValue(&NSString::from_str(&format!("/ {}", file.page_count())));
        self.previous.setEnabled(file.page_number() > 1);
        self.next.setEnabled(file.page_number() < file.page_count());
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

fn markdown_view(mtm: MainThreadMarker, frame: NSRect) -> Retained<WKWebView> {
    // Plain WebKit objects created on the main thread; scripts in documents never run.
    unsafe {
        let page = WKWebpagePreferences::new(mtm);
        page.setAllowsContentJavaScript(false);
        let configuration = WKWebViewConfiguration::new(mtm);
        configuration.setDefaultWebpagePreferences(Some(&page));
        WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &configuration)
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

fn welcome_view(delegate: &Delegate, root: &NSView) -> Retained<NSStackView> {
    let mtm = delegate.mtm();
    let symbol = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        ns_string!("doc.text.magnifyingglass"),
        None,
    );
    let icon = NSImageView::new(mtm);
    icon.setImage(symbol.as_deref());
    icon.setSymbolConfiguration(Some(
        &NSImageSymbolConfiguration::configurationWithPointSize_weight(40.0, 0.0),
    ));
    icon.setContentTintColor(Some(&NSColor::controlAccentColor()));
    icon.widthAnchor()
        .constraintEqualToConstant(54.0)
        .setActive(true);
    icon.heightAnchor()
        .constraintEqualToConstant(54.0)
        .setActive(true);
    let prompt = NSTextField::labelWithString(&NSString::from_str(strings().choose_file), mtm);
    prompt.setFont(Some(&NSFont::systemFontOfSize_weight(19.0, 0.23)));
    let open = button(delegate, strings().open_file, sel!(openDocument:));
    open.setKeyEquivalent(ns_string!("\r"));
    let stack = NSStackView::stackViewWithViews(
        &NSArray::<NSView>::from_slice(&[&icon, &prompt, &open]),
        mtm,
    );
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

fn bar(
    mtm: MainThreadMarker,
    parent: &NSView,
    left: &NSView,
    right: &NSView,
    height: f64,
) -> Retained<NSView> {
    let row = NSView::new(mtm);
    attach(parent, &row);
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
