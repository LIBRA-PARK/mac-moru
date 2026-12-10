//! 접속 정보를 추가하고 편집하는 시트.
use super::ssh::{self, Host, Invalid};
use super::ssh_card;
use super::ssh_window::{now, SshWindow};
use super::strings::strings;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBox, NSBoxType, NSButton, NSColor, NSControlSize, NSControlStateValueOn,
    NSFont, NSImage, NSImageView, NSLayoutAttribute, NSSecureTextField, NSSegmentDistribution,
    NSSegmentSwitchTracking, NSSegmentedControl, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{ns_string, NSArray, NSEdgeInsets, NSPoint, NSRect, NSSize, NSString};

const CARD_WIDTH: f64 = 392.0;
const CARD_PADDING: f64 = 16.0;
/// 카드 안에서 내용이 차지하는 너비.
const INNER_WIDTH: f64 = CARD_WIDTH - CARD_PADDING * 2.0;
const PORT_WIDTH: f64 = 76.0;
const MARGIN: f64 = 20.0;
const PASSWORD: isize = 0;
const KEY_FILE: isize = 1;

pub(super) struct Editor {
    pub window: Retained<NSWindow>,
    /// 편집 중인 항목. 새로 추가할 때는 없습니다.
    pub existing: Option<Host>,
    content: Retained<NSStackView>,
    name: Retained<NSTextField>,
    address: Retained<NSTextField>,
    port: Retained<NSTextField>,
    user: Retained<NSTextField>,
    auth: Retained<NSSegmentedControl>,
    key_path: Retained<NSTextField>,
    /// 키 파일 인증에서만 보이는 부분.
    key_block: Retained<NSStackView>,
    secret_label: Retained<NSTextField>,
    secret: Retained<NSSecureTextField>,
    forget: Retained<NSButton>,
    error: Retained<NSTextField>,
}

impl Editor {
    /// `target`은 changeAuth:, chooseKey:, saveHost:, cancelHost:를 구현합니다.
    pub fn new(target: &SshWindow, mtm: MainThreadMarker, existing: Option<Host>) -> Self {
        let s = strings();
        let host = existing.clone().unwrap_or_default();
        // 테두리 없는 입력칸. 위의 작은 라벨과 구분선이 경계를 대신합니다.
        let field = |value: &str, placeholder: &str, size: f64| {
            let field = NSTextField::textFieldWithString(&NSString::from_str(value), mtm);
            field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
            plain(&field, size);
            field
        };
        let label = |text: &str| NSTextField::labelWithString(&NSString::from_str(text), mtm);
        let caption = |text: &str| {
            let label = label(text);
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            label.setFont(Some(&NSFont::systemFontOfSize(
                NSFont::smallSystemFontSize(),
            )));
            label
        };
        // 작은 라벨을 위에 둔 입력 묶음.
        let group = |title: &NSTextField, input: &NSView| column(mtm, &[title, input], 3.0);
        let line = || {
            let line = NSBox::initWithFrame(NSBox::alloc(mtm), Default::default());
            line.setBoxType(NSBoxType::Separator);
            width(&line, INNER_WIDTH);
            line
        };
        let header = |symbol: &str, text: &str| {
            let icon = NSImageView::new(mtm);
            icon.setImage(
                NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &NSString::from_str(symbol),
                    None,
                )
                .as_deref(),
            );
            icon.setContentTintColor(Some(&NSColor::controlAccentColor()));
            let title = label(text);
            title.setTextColor(Some(&NSColor::controlAccentColor()));
            title.setFont(Some(&NSFont::boldSystemFontOfSize(12.0)));
            row(mtm, &[&icon, &title], 6.0)
        };

        let name = field(&host.name, s.ssh_optional, INNER_WIDTH);
        let address = field(
            &host.address,
            "example.com",
            INNER_WIDTH - PORT_WIDTH - 12.0,
        );
        let port_text = host.port.map(|p| p.to_string()).unwrap_or_default();
        let port = field(&port_text, "22", PORT_WIDTH);
        let user = field(&host.user, s.ssh_optional, INNER_WIDTH);
        let endpoint = row(
            mtm,
            &[
                &group(&caption(s.ssh_host), &address),
                &group(&caption(s.ssh_port), &port),
            ],
            12.0,
        );
        let server = card(
            mtm,
            &[
                &header("server.rack", s.ssh_server),
                &group(&caption(s.ssh_name), &name),
                &line(),
                &endpoint,
                &line(),
                &group(&caption(s.ssh_user), &user),
            ],
        );

        let auth = NSSegmentedControl::new(mtm);
        auth.setSegmentCount(2);
        auth.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
        auth.setSegmentDistribution(NSSegmentDistribution::FillEqually);
        auth.setControlSize(NSControlSize::Large);
        auth.setLabel_forSegment(&NSString::from_str(s.ssh_password), PASSWORD);
        auth.setLabel_forSegment(&NSString::from_str(s.ssh_key), KEY_FILE);
        auth.setSelectedSegment(if host.key_path.is_empty() {
            PASSWORD
        } else {
            KEY_FILE
        });
        width(&auth, INNER_WIDTH);
        // SshWindow는 changeAuth:를 구현합니다.
        unsafe {
            auth.setTarget(Some(target));
            auth.setAction(Some(sel!(changeAuth:)));
        }

        let key_path = field(&host.key_path, "~/.ssh/id_ed25519", INNER_WIDTH - 34.0);
        let choose = symbol_button(target, mtm, "folder", s.ssh_choose_key, sel!(chooseKey:));
        choose.setBordered(false);
        choose.setContentTintColor(Some(&NSColor::controlAccentColor()));
        width(&choose, 26.0);
        let key_block = column(
            mtm,
            &[
                &group(&caption(s.ssh_key), &row(mtm, &[&key_path, &choose], 8.0)),
                &line(),
            ],
            10.0,
        );
        let secret = NSSecureTextField::new(mtm);
        plain(&secret, INNER_WIDTH);
        let secret_label = caption("");
        // 대상이 없는 체크박스는 상태만 바꿉니다.
        let forget = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(s.ssh_forget_secret),
                None,
                None,
                mtm,
            )
        };
        let lock = NSImageView::new(mtm);
        lock.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                ns_string!("lock.fill"),
                None,
            )
            .as_deref(),
        );
        lock.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
        let note = row(mtm, &[&lock, &caption(s.ssh_keychain_note)], 5.0);
        let sign_in = card(
            mtm,
            &[
                &header("key.fill", s.ssh_auth),
                &auth,
                &key_block,
                &group(&secret_label, &secret),
                &line(),
                &note,
                &forget,
            ],
        );

        let title = label(if existing.is_some() {
            s.ssh_edit_title
        } else {
            s.ssh_add_title
        });
        title.setFont(Some(&NSFont::boldSystemFontOfSize(17.0)));
        let error = NSTextField::wrappingLabelWithString(&NSString::new(), mtm);
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setHidden(true);

        let button = |title: &str, action: Sel, key: &NSString| {
            // SshWindow는 두 동작을 모두 구현합니다.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            button.setKeyEquivalent(key);
            button
        };
        let cancel = button(s.cancel, sel!(cancelHost:), ns_string!("\u{1b}"));
        let save = button(s.save, sel!(saveHost:), ns_string!("\r"));
        save.setBezelColor(Some(&NSColor::controlAccentColor()));
        for button in [&cancel, &save] {
            button.setControlSize(NSControlSize::Large);
        }
        let spacer = NSView::new(mtm);
        let buttons = NSStackView::stackViewWithViews(
            &NSArray::<NSView>::from_slice(&[&spacer, &cancel, &save]),
            mtm,
        );

        let content = column(mtm, &[&title, &server, &sign_in, &error, &buttons], 12.0);
        content.setEdgeInsets(NSEdgeInsets {
            top: MARGIN,
            left: MARGIN,
            bottom: MARGIN,
            right: MARGIN,
        });
        width(&buttons, CARD_WIDTH);
        width(&error, CARD_WIDTH);

        // 창은 Editor가 시트를 닫은 뒤까지 보관합니다.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(CARD_WIDTH + MARGIN * 2.0, 100.0)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setContentView(Some(&content));
        window.setInitialFirstResponder(Some(&name));
        // Tab 키가 화면에 놓인 순서대로 이동합니다.
        window.setAutorecalculatesKeyViewLoop(true);

        let editor = Self {
            window,
            existing,
            key_block,
            content,
            name,
            address,
            port,
            user,
            auth,
            key_path,
            secret_label,
            secret,
            forget,
            error,
        };
        editor.refresh();
        editor
    }

    fn uses_key(&self) -> bool {
        self.auth.selectedSegment() == KEY_FILE
    }

    /// 인증 방식에 맞는 칸만 보이고 창 높이를 맞춥니다.
    pub fn refresh(&self) {
        let s = strings();
        let uses_key = self.uses_key();
        // 저장한 값은 저장할 때와 같은 인증 방식에서만 유지됩니다.
        let saved = self
            .existing
            .as_ref()
            .is_some_and(|h| h.has_secret && h.key_path.is_empty() != uses_key);
        self.key_block.setHidden(!uses_key);
        self.forget.setHidden(!saved);
        let label = if uses_key {
            s.ssh_passphrase
        } else {
            s.ssh_password
        };
        self.secret_label.setStringValue(&NSString::from_str(label));
        let placeholder = if saved {
            s.ssh_secret_keep
        } else {
            s.ssh_optional
        };
        self.secret
            .setPlaceholderString(Some(&NSString::from_str(placeholder)));
        self.fit();
    }

    fn fit(&self) {
        self.content.layoutSubtreeIfNeeded();
        self.window.setContentSize(self.content.fittingSize());
    }

    pub fn set_key_path(&self, path: &NSString) {
        self.key_path.setStringValue(path);
    }

    pub fn secret(&self) -> String {
        self.secret.stringValue().to_string()
    }

    pub fn forget(&self) -> bool {
        !self.forget.isHidden() && self.forget.state() == NSControlStateValueOn
    }

    pub fn show_error(&self, message: &str) {
        self.error.setStringValue(&NSString::from_str(message));
        self.error.setHidden(false);
        self.fit();
    }

    /// 입력한 접속 정보. 올바르지 않으면 보여 줄 메시지를 돌려줍니다.
    pub fn read(&self) -> Result<Host, String> {
        let s = strings();
        let message = |invalid| {
            match invalid {
                Invalid::Address => s.ssh_invalid_address,
                Invalid::User => s.ssh_invalid_user,
                Invalid::Port => s.ssh_invalid_port,
                Invalid::Text => s.ssh_invalid_text,
            }
            .to_owned()
        };
        let text = |field: &NSTextField| field.stringValue().to_string().trim().to_owned();
        let key_path = if self.uses_key() {
            text(&self.key_path)
        } else {
            String::new()
        };
        if self.uses_key() && key_path.is_empty() {
            return Err(s.ssh_key_required.to_owned());
        }
        let existing = self.existing.as_ref();
        let host = Host {
            id: existing.map_or_else(|| now().as_nanos().to_string(), |h| h.id.clone()),
            name: text(&self.name),
            address: text(&self.address),
            port: ssh::parse_port(&text(&self.port)).map_err(message)?,
            user: text(&self.user),
            key_path,
            has_secret: existing.is_some_and(|h| h.has_secret),
            last_used: existing.map_or(0, |h| h.last_used),
        };
        host.validate().map_err(message)?;
        Ok(host)
    }
}

fn width(view: &NSView, width: f64) {
    view.widthAnchor()
        .constraintEqualToConstant(width)
        .setActive(true);
}

fn plain(field: &NSTextField, size: f64) {
    field.setBordered(false);
    field.setBezeled(false);
    field.setDrawsBackground(false);
    field.setFont(Some(&NSFont::systemFontOfSize(14.0)));
    width(field, size);
}

fn row(mtm: MainThreadMarker, views: &[&NSView], spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setSpacing(spacing);
    stack
}

/// 왼쪽에 맞춘 세로 묶음. 숨긴 뷰는 자리를 차지하지 않습니다.
fn column(mtm: MainThreadMarker, views: &[&NSView], spacing: f64) -> Retained<NSStackView> {
    let stack = row(mtm, views, spacing);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack
}

/// 목록과 같은 모양의 채움 카드.
fn card(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSView> {
    let card = NSView::new(mtm);
    let background = ssh_card::filled(mtm, 14.0);
    background.setFillColor(&NSColor::quaternaryLabelColor());
    let content = column(mtm, views, 10.0);
    content.setEdgeInsets(NSEdgeInsets {
        top: 14.0,
        left: CARD_PADDING,
        bottom: 14.0,
        right: CARD_PADDING,
    });
    for view in [&background as &NSView, &content] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        card.addSubview(view);
        for constraint in [
            view.leadingAnchor()
                .constraintEqualToAnchor(&card.leadingAnchor()),
            view.trailingAnchor()
                .constraintEqualToAnchor(&card.trailingAnchor()),
            view.topAnchor().constraintEqualToAnchor(&card.topAnchor()),
            view.bottomAnchor()
                .constraintEqualToAnchor(&card.bottomAnchor()),
        ] {
            constraint.setActive(true);
        }
    }
    width(&card, CARD_WIDTH);
    card
}

/// SF Symbol 아이콘 버튼. 설명은 도움말과 접근성 이름으로 씁니다.
pub(super) fn symbol_button(
    target: &AnyObject,
    mtm: MainThreadMarker,
    symbol: &str,
    hint: &str,
    action: Sel,
) -> Retained<NSButton> {
    let hint = NSString::from_str(hint);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&hint),
    )
    .expect("macOS 11의 기본 SF Symbol");
    // 모든 호출부는 target이 구현한 인자 하나짜리 동작을 넘깁니다.
    let button =
        unsafe { NSButton::buttonWithImage_target_action(&image, Some(target), Some(action), mtm) };
    button.setToolTip(Some(&hint));
    button
}
