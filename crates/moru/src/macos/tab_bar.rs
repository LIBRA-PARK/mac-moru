//! 칸 위쪽의 탭 막대. 열어 둔 파일마다 아이콘, 이름, 닫기 버튼을 가진 탭을 하나씩 그립니다.
use super::strings::strings;
use super::window::{attach, hairline, indigo, paper, tab_ground};
use super::Delegate;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly, Message};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSColor, NSEvent, NSFont, NSImage, NSImageView,
    NSLayoutConstraintOrientation, NSLayoutYAxisAnchor, NSLineBreakMode, NSRectFill, NSResponder,
    NSStackView, NSTextField, NSTitlePosition, NSView, NSWorkspace,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use std::cell::{Cell, OnceCell, RefCell};

pub(super) const TAB_BAR_HEIGHT: f64 = 32.0;
const TAB_MAX_WIDTH: f64 = 220.0;
const TAB_MIN_WIDTH: f64 = 96.0;
const ICON_SIZE: f64 = 16.0;
const CLOSE_SIZE: f64 = 16.0;

/// 탭 하나에 보일 내용.
pub(super) struct TabLabel {
    pub name: String,
    pub path: String,
}

pub(super) struct TabItemState {
    delegate: Retained<Delegate>,
    index: usize,
    active: Cell<bool>,
    close: OnceCell<Retained<NSButton>>,
}

define_class!(
    // 그리기와 마우스 처리만 더한 NSView입니다. AppKit이 메인 스레드에서 부릅니다.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TabItemState]
    struct TabItem;

    unsafe impl NSObjectProtocol for TabItem {}

    impl TabItem {
        // 보이는 탭은 내용과 같은 종이색에 위쪽 쪽빛 선, 나머지는 막대 바탕색입니다.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let bounds = self.bounds();
            let active = self.ivars().active.get();
            if active {
                paper().setFill();
                NSRectFill(bounds);
                indigo().setFill();
                NSRectFill(NSRect::new(
                    NSPoint::new(0.0, bounds.size.height - 2.0),
                    NSSize::new(bounds.size.width, 2.0),
                ));
            }
            NSColor::separatorColor().setFill();
            NSRectFill(NSRect::new(
                NSPoint::new(bounds.size.width - 1.0, 0.0),
                NSSize::new(1.0, bounds.size.height),
            ));
        }

        // 닫기 버튼 말고는 탭 전체가 클릭을 받습니다.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: point] };
            let close = self
                .ivars()
                .close
                .get()
                .map_or(std::ptr::null(), |button| {
                    let view: &NSView = button;
                    view as *const NSView
                });
            if hit.is_null() || std::ptr::eq(hit, close) {
                hit
            } else {
                let view: &NSView = self;
                view as *const NSView as *mut NSView
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            let state = self.ivars();
            state.delegate.select_tab(self, state.index);
        }

        // 가운데 버튼 클릭으로도 닫습니다.
        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, _event: &NSEvent) {
            let state = self.ivars();
            state.delegate.close_tab(self, state.index);
        }

        #[unsafe(method(closeTab:))]
        fn close_tab(&self, _sender: Option<&AnyObject>) {
            let state = self.ivars();
            state.delegate.close_tab(self, state.index);
        }
    }
);

impl TabItem {
    fn new(delegate: &Delegate, index: usize, label: &TabLabel, active: bool) -> Retained<Self> {
        let mtm = delegate.mtm();
        let this = Self::alloc(mtm).set_ivars(TabItemState {
            delegate: delegate.retain(),
            index,
            active: Cell::new(active),
            close: OnceCell::new(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let path = NSString::from_str(&label.path);
        this.setToolTip(Some(&path));

        let icon = NSImageView::new(mtm);
        let image = NSWorkspace::sharedWorkspace().iconForFile(&path);
        image.setSize(NSSize::new(ICON_SIZE, ICON_SIZE));
        icon.setImage(Some(&image));
        // 아이콘이 클릭을 가로채지 않게 합니다.
        icon.unregisterDraggedTypes();

        let title = NSTextField::labelWithString(&NSString::from_str(&label.name), mtm);
        title.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        let color = if active {
            NSColor::labelColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        title.setTextColor(Some(&color));
        title.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        // 탭이 좁아지면 이름부터 줄어듭니다.
        title.setContentCompressionResistancePriority_forOrientation(
            250.0,
            NSLayoutConstraintOrientation::Horizontal,
        );

        let close_title = NSString::from_str(strings().close_tab);
        let symbol = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str("xmark"),
            Some(&close_title),
        )
        .expect("SF Symbol available on macOS 11");
        // TabItem이 closeTab:을 구현합니다.
        let close = unsafe {
            NSButton::buttonWithImage_target_action(
                &symbol,
                Some(&this),
                Some(sel!(closeTab:)),
                mtm,
            )
        };
        close.setBordered(false);
        let tint = if active {
            NSColor::secondaryLabelColor()
        } else {
            NSColor::tertiaryLabelColor()
        };
        close.setContentTintColor(Some(&tint));
        close.setToolTip(Some(&close_title));
        let _ = this.ivars().close.set(close.clone());

        for view in [&*icon as &NSView, &title, &close] {
            attach(&this, view);
            view.centerYAnchor()
                .constraintEqualToAnchor(&this.centerYAnchor())
                .setActive(true);
        }
        let constraints = [
            icon.leadingAnchor()
                .constraintEqualToAnchor_constant(&this.leadingAnchor(), 12.0),
            icon.widthAnchor().constraintEqualToConstant(ICON_SIZE),
            icon.heightAnchor().constraintEqualToConstant(ICON_SIZE),
            title
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&icon.trailingAnchor(), 6.0),
            close
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&title.trailingAnchor(), 6.0),
            close
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&this.trailingAnchor(), -8.0),
            close.widthAnchor().constraintEqualToConstant(CLOSE_SIZE),
            close.heightAnchor().constraintEqualToConstant(CLOSE_SIZE),
            this.widthAnchor()
                .constraintLessThanOrEqualToConstant(TAB_MAX_WIDTH),
        ];
        for constraint in constraints {
            constraint.setActive(true);
        }
        // 탭이 많으면 최소 너비보다 더 좁아질 수 있게, 필수보다 낮은 우선순위로 둡니다.
        let min = this
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(TAB_MIN_WIDTH);
        min.setPriority(700.0);
        min.setActive(true);
        this
    }
}

/// 칸 하나의 탭 막대.
pub(super) struct TabBar {
    pub view: Retained<NSBox>,
    stack: Retained<NSStackView>,
    delegate: Retained<Delegate>,
    /// 방금 뺀 탭. 자기 클릭을 처리하는 도중에 사라지지 않도록 다음에 다시 그릴 때까지 붙잡아 둡니다.
    retired: RefCell<Vec<Retained<NSView>>>,
}

impl TabBar {
    /// `parent` 안에서 `top` 바로 아래에 막대를 놓습니다.
    pub fn new(delegate: &Delegate, parent: &NSView, top: &NSLayoutYAxisAnchor) -> Self {
        let mtm = delegate.mtm();
        let view = NSBox::new(mtm);
        view.setBoxType(NSBoxType::Custom);
        view.setBorderWidth(0.0);
        view.setTitlePosition(NSTitlePosition::NoTitle);
        view.setContentViewMargins(NSSize::ZERO);
        view.setFillColor(&tab_ground());
        attach(parent, &view);
        let constraints = [
            view.topAnchor().constraintEqualToAnchor(top),
            view.leadingAnchor()
                .constraintEqualToAnchor(&parent.leadingAnchor()),
            view.trailingAnchor()
                .constraintEqualToAnchor(&parent.trailingAnchor()),
            view.heightAnchor()
                .constraintEqualToConstant(TAB_BAR_HEIGHT),
        ];
        for constraint in constraints {
            constraint.setActive(true);
        }
        hairline(mtm, &view)
            .bottomAnchor()
            .constraintEqualToAnchor(&view.bottomAnchor())
            .setActive(true);

        let stack = NSStackView::new(mtm);
        stack.setSpacing(0.0);
        attach(&view, &stack);
        let constraints = [
            stack
                .leadingAnchor()
                .constraintEqualToAnchor(&view.leadingAnchor()),
            stack.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
            // 탭 아래의 구분선은 보이는 탭이 덮어, 내용과 이어져 보입니다.
            stack
                .bottomAnchor()
                .constraintEqualToAnchor(&view.bottomAnchor()),
            stack
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor(&view.trailingAnchor()),
        ];
        for constraint in constraints {
            constraint.setActive(true);
        }
        Self {
            view,
            stack,
            delegate: delegate.retain(),
            retired: RefCell::default(),
        }
    }

    /// 탭을 모두 다시 그립니다.
    pub fn show(&self, tabs: &[TabLabel], active: Option<usize>) {
        let mut retired = self.retired.borrow_mut();
        retired.clear();
        for old in self.stack.arrangedSubviews() {
            self.stack.removeArrangedSubview(&old);
            old.removeFromSuperview();
            retired.push(old);
        }
        for (index, label) in tabs.iter().enumerate() {
            let item = TabItem::new(&self.delegate, index, label, Some(index) == active);
            self.stack.addArrangedSubview(&item);
            item.heightAnchor()
                .constraintEqualToAnchor(&self.stack.heightAnchor())
                .setActive(true);
        }
    }
}
