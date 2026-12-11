use super::file::Mode;
use super::files_sidebar;
use super::pane::Pane;
use super::settings::{self, Settings};
use super::slide::{self, Slide};
use super::strings::strings;
use super::Delegate;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{sel, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibility, NSAnimatablePropertyContainer, NSAnimationContext, NSAppearance,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSBackingStoreType, NSBox, NSBoxType, NSButton,
    NSClickGestureRecognizer, NSColor, NSFont, NSImage, NSImageSymbolConfiguration, NSImageView,
    NSLayoutAttribute, NSLayoutGuide, NSLayoutYAxisAnchor, NSSegmentedControl, NSSplitView,
    NSSplitViewDividerStyle, NSStackView, NSTextField, NSTitlebarAccessoryViewController,
    NSTitlebarSeparatorStyle, NSUserInterfaceLayoutOrientation, NSView, NSVisualEffectMaterial,
    NSVisualEffectView, NSWindow, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    ns_string, MainThreadMarker, NSArray, NSNumber, NSObjectNSKeyValueCoding, NSPoint, NSRect,
    NSSize, NSString,
};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebpagePreferences};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

const TOOLBAR_HEIGHT: f64 = 40.0;
pub(super) const FOOTER_HEIGHT: f64 = 32.0;
const STATUS_HEIGHT: f64 = 24.0;

pub(super) struct ReaderWindow {
    pub window: Retained<NSWindow>,
    /// 원격 파일 목록이 들어갈 왼쪽 칸. 접속하기 전에는 숨깁니다.
    pub sidebar: Retained<Slide>,
    /// 창 아래의 연결 상태바. 접속하기 전에는 숨깁니다.
    pub status_bar: Retained<NSView>,
    /// 내장 터미널이 들어갈 칸. 파일 보기 위에 놓이며 접속하기 전에는 숨깁니다.
    terminal_slot: Retained<NSView>,
    modes: Retained<NSSegmentedControl>,
    /// Below the title bar; Quick Look and web views, which cannot inset content, start here.
    top: Retained<NSLayoutYAxisAnchor>,
    /// Holds one pane, or two side by side.
    panes_view: Retained<NSSplitView>,
    panes: RefCell<Vec<Rc<Pane>>>,
    settings: Rc<Cell<Settings>>,
    line_numbers: Rc<Cell<bool>>,
}

impl ReaderWindow {
    pub fn new(
        delegate: &Delegate,
        settings: Rc<Cell<Settings>>,
        line_numbers: Rc<Cell<bool>>,
    ) -> Self {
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
        window.setDelegate(Some(ProtocolObject::from_ref(delegate)));
        window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::Line);
        window.setContentMinSize(NSSize::new(660.0, 320.0));
        window.setTabbingIdentifier(ns_string!("moru"));
        window.center();

        let (sidebar, root, status_bar) = split(delegate, &window);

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
        let top = window
            .contentLayoutGuide()
            .and_then(|guide| guide.downcast::<NSLayoutGuide>().ok())
            .expect("NSWindow content layout guide")
            .topAnchor();

        let panes_view = NSSplitView::new(mtm);
        panes_view.setVertical(true);
        panes_view.setDividerStyle(NSSplitViewDividerStyle::Thin);
        fill(&root, &panes_view, 0.0, 0.0);

        let terminal_slot = NSView::new(mtm);
        fill_below(&root, &terminal_slot, &top, 0.0);
        terminal_slot.setHidden(true);

        let this = Self {
            window,
            sidebar,
            status_bar,
            terminal_slot,
            modes,
            top,
            panes_view,
            panes: RefCell::default(),
            settings,
            line_numbers,
        };
        this.add_pane(delegate);
        this
    }

    /// Adds an empty pane on the right and gives it the focus.
    pub fn add_pane(&self, delegate: &Delegate) -> Rc<Pane> {
        let pane = Pane::new(
            delegate,
            &self.window,
            &self.top,
            &self.modes,
            &self.panes_view,
            self.settings.clone(),
            self.line_numbers.clone(),
        );
        pane.root
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(280.0)
            .setActive(true);
        // A click on an empty pane gives it the focus; the delegate implements focusPane:.
        let click = unsafe {
            NSClickGestureRecognizer::initWithTarget_action(
                NSClickGestureRecognizer::alloc(delegate.mtm()),
                Some(delegate),
                Some(sel!(focusPane:)),
            )
        };
        click.setDelaysPrimaryMouseButtonEvents(false);
        pane.root.addGestureRecognizer(&click);
        pane.set_wrap(settings::view_flag(settings::WRAP_LINES));
        self.panes.borrow_mut().push(pane.clone());
        if self.panes.borrow().len() > 1 {
            self.panes_view.layoutSubtreeIfNeeded();
            let half = self.panes_view.frame().size.width / 2.0;
            self.panes_view.setPosition_ofDividerAtIndex(half, 0);
        }
        self.focus(&pane);
        pane
    }

    /// Removes a pane when the window has another one, which takes the focus.
    pub fn remove_pane(&self, pane: &Rc<Pane>) {
        if self.panes.borrow().len() < 2 {
            return;
        }
        pane.closed();
        self.panes.borrow_mut().retain(|p| !Rc::ptr_eq(p, pane));
        pane.root.removeFromSuperview();
        let rest = self.panes.borrow()[0].clone();
        self.focus(&rest);
    }

    pub fn panes(&self) -> Vec<Rc<Pane>> {
        self.panes.borrow().clone()
    }

    pub fn is_split(&self) -> bool {
        self.panes.borrow().len() > 1
    }

    pub fn focused(&self) -> Rc<Pane> {
        let panes = self.panes.borrow();
        panes
            .iter()
            .find(|pane| pane.is_focused())
            .unwrap_or(&panes[0])
            .clone()
    }

    pub fn focus(&self, pane: &Rc<Pane>) {
        let panes = self.panes();
        // Unfocus first so the focused pane's footer colour accounts for the split.
        for other in panes.iter().filter(|p| !Rc::ptr_eq(p, pane)) {
            other.set_focused(false);
        }
        pane.set_focused(true);
    }

    /// The pane that holds `view`, such as a footer button or the first responder.
    pub fn pane_holding(&self, view: &NSView) -> Option<Rc<Pane>> {
        self.panes()
            .into_iter()
            .find(|pane| view.isDescendantOf(&pane.root))
    }

    /// 터미널을 넣을 칸과, 터미널을 보이는 동안 숨길 화면.
    pub fn terminal_parts(&self) -> (Retained<NSView>, [Retained<NSView>; 1]) {
        let panes: &NSView = &self.panes_view;
        (self.terminal_slot.clone(), [panes.retain()])
    }

    /// The view chosen in the title bar switch.
    pub fn chosen_mode(&self) -> Mode {
        match self.modes.selectedSegment() {
            0 => Mode::Preview,
            1 => Mode::Text,
            _ => Mode::Hex,
        }
    }

    pub fn set_line_numbers(&self, on: bool) {
        self.line_numbers.set(on);
        for pane in self.panes() {
            pane.refresh_ruler();
        }
    }

    pub fn set_wrap(&self, wrap: bool) {
        for pane in self.panes() {
            pane.set_wrap(wrap);
        }
    }

    pub fn set_text_font_size(&self, size: f64) {
        for pane in self.panes() {
            pane.set_text_font_size(size);
        }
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

pub(super) fn markdown_view(delegate: &Delegate, frame: NSRect) -> Retained<WKWebView> {
    let mtm = delegate.mtm();
    // Plain WebKit objects created on the main thread; scripts in documents never run.
    unsafe {
        let page = WKWebpagePreferences::new(mtm);
        page.setAllowsContentJavaScript(false);
        let configuration = WKWebViewConfiguration::new(mtm);
        configuration.setDefaultWebpagePreferences(Some(&page));
        let view = super::drop::web_view(delegate, frame, &configuration);
        // The default white page flashes in dark mode while a document loads; show the paper instead.
        view.setValue_forKey(
            Some(&NSNumber::new_bool(false)),
            ns_string!("drawsBackground"),
        );
        view
    }
}

pub(super) fn button(delegate: &Delegate, title: &str, action: Sel) -> Retained<NSButton> {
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

pub(super) fn welcome_view(delegate: &Delegate, root: &NSView) -> Retained<NSStackView> {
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

pub(super) fn attach(parent: &NSView, child: &NSView) {
    child.setTranslatesAutoresizingMaskIntoConstraints(false);
    parent.addSubview(child);
}

pub(super) fn fill(parent: &NSView, child: &NSView, top: f64, bottom: f64) {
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

pub(super) fn bar(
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

pub(super) fn fill_below(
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
pub(super) fn fade_in(view: &NSView, seconds: f64) {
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
pub(super) fn paper() -> Retained<NSColor> {
    dynamic((0.969, 0.965, 0.949), (0.090, 0.086, 0.082))
}

/// 쪽빛 indigo, used only for the selected view and the status chip.
/// Indigo deep enough under the segment's white label in both modes (>4.5:1).
fn segment_indigo() -> Retained<NSColor> {
    dynamic((0.184, 0.294, 0.486), (0.290, 0.408, 0.651))
}

pub(super) fn indigo() -> Retained<NSColor> {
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
