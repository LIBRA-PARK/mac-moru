//! 접속 목록의 카드 한 장. 접힌 카드는 요약만, 펼친 카드는 상세 정보와 동작을 보여 줍니다.
use super::ssh::Host;
use super::ssh_editor::symbol_button;
use super::ssh_window::SshWindow;
use super::strings::strings;
use objc2::rc::Retained;
use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSColor, NSControlSize, NSFont, NSLayoutAttribute,
    NSLayoutConstraintOrientation, NSLineBreakMode, NSStackView, NSTextField, NSTitlePosition,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSString};
use std::path::Path;

pub(super) const COLLAPSED_HEIGHT: f64 = 60.0;
pub(super) const EXPANDED_HEIGHT: f64 = 142.0;
const AVATAR: f64 = 36.0;
/// 상세 정보가 이름과 같은 선에서 시작하도록 맞춘 왼쪽 여백.
const TEXT_INSET: f64 = 62.0;

/// `target`은 toggleCard:, connectCard:, filesCard:, editCard:, deleteCard:를 구현합니다.
pub(super) fn make(
    target: &SshWindow,
    mtm: MainThreadMarker,
    host: &Host,
    expanded: bool,
    selected: bool,
) -> Retained<NSView> {
    let s = strings();
    let card = NSView::new(mtm);
    // 처음 세 하위 뷰(배경, 아바타 원, 머리글자)는 `highlight`가 찾아 씁니다.
    let background = filled(mtm, 14.0);
    let circle = filled(mtm, AVATAR / 2.0);
    let initial: String = host
        .title()
        .chars()
        .take(1)
        .flat_map(char::to_uppercase)
        .collect();
    let letter = NSTextField::labelWithString(&NSString::from_str(&initial), mtm);
    letter.setFont(Some(&NSFont::boldSystemFontOfSize(15.0)));
    paint(&background, &circle, &letter, selected);
    for view in [&background as &NSView, &circle, &letter] {
        add(&card, view);
    }
    for constraint in [
        background
            .leadingAnchor()
            .constraintEqualToAnchor(&card.leadingAnchor()),
        background
            .trailingAnchor()
            .constraintEqualToAnchor(&card.trailingAnchor()),
        background
            .topAnchor()
            .constraintEqualToAnchor(&card.topAnchor()),
        background
            .bottomAnchor()
            .constraintEqualToAnchor(&card.bottomAnchor()),
        circle
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&card.leadingAnchor(), 14.0),
        circle
            .centerYAnchor()
            .constraintEqualToAnchor_constant(&card.topAnchor(), COLLAPSED_HEIGHT / 2.0),
        circle.widthAnchor().constraintEqualToConstant(AVATAR),
        circle.heightAnchor().constraintEqualToConstant(AVATAR),
        letter
            .centerXAnchor()
            .constraintEqualToAnchor(&circle.centerXAnchor()),
        letter
            .centerYAnchor()
            .constraintEqualToAnchor(&circle.centerYAnchor()),
    ] {
        constraint.setActive(true);
    }

    let label = |text: &str, size: f64, color: &NSColor| {
        let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(size)));
        label.setTextColor(Some(color));
        label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        // 긴 글은 창을 넓히지 않고 잘립니다.
        label.setContentCompressionResistancePriority_forOrientation(
            250.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        label
    };
    let column = |views: &[&NSView], spacing: f64| {
        let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(spacing);
        stack
    };

    let name = label(host.title(), 14.0, &NSColor::labelColor());
    let address = label(&host.destination(), 11.0, &NSColor::secondaryLabelColor());
    // 이름 없이 주소만 등록한 항목은 같은 글을 두 번 보이지 않습니다.
    address.setHidden(host.title() == host.destination());
    let summary = column(&[&name, &address], 2.0);
    let last = label(
        &last_used_text(host.last_used),
        11.0,
        &NSColor::tertiaryLabelColor(),
    );
    let (symbol, hint) = if expanded {
        ("chevron.down", s.ssh_collapse)
    } else {
        ("chevron.right", s.ssh_expand)
    };
    let chevron = borderless(target, mtm, symbol, hint, sel!(toggleCard:));
    chevron.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    for view in [&summary as &NSView, &last, &chevron] {
        add(&card, view);
        view.centerYAnchor()
            .constraintEqualToAnchor_constant(&card.topAnchor(), COLLAPSED_HEIGHT / 2.0)
            .setActive(true);
    }
    for constraint in [
        summary
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&card.leadingAnchor(), TEXT_INSET),
        chevron
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&card.trailingAnchor(), -10.0),
        last.trailingAnchor()
            .constraintEqualToAnchor_constant(&chevron.leadingAnchor(), -6.0),
    ] {
        constraint.setActive(true);
    }
    summary
        .trailingAnchor()
        .constraintLessThanOrEqualToAnchor_constant(&last.leadingAnchor(), -10.0)
        .setActive(true);

    if !expanded {
        return card;
    }
    let sign_in = if host.key_path.is_empty() {
        let saved = if host.has_secret {
            s.ssh_saved
        } else {
            s.ssh_not_saved
        };
        format!("{} · {saved}", s.ssh_password)
    } else {
        let file = Path::new(&host.key_path).file_name().map_or_else(
            || host.key_path.clone(),
            |n| n.to_string_lossy().into_owned(),
        );
        format!("{} · {file}", s.ssh_key)
    };
    let port = host.port.map_or_else(|| "22".to_owned(), |p| p.to_string());
    let chips = NSStackView::stackViewWithViews(
        &NSArray::<NSView>::from_slice(&[
            &chip(mtm, &sign_in),
            &chip(mtm, &format!("{} {port}", s.ssh_port)),
        ]),
        mtm,
    );
    chips.setSpacing(6.0);
    // SshWindow는 connectCard:를 구현합니다.
    let connect = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(s.ssh_connect),
            Some(target),
            Some(sel!(connectCard:)),
            mtm,
        )
    };
    connect.setBezelColor(Some(&NSColor::controlAccentColor()));
    connect.setControlSize(NSControlSize::Large);
    // SshWindow는 filesCard:를 구현합니다.
    let files = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(s.ssh_files),
            Some(target),
            Some(sel!(filesCard:)),
            mtm,
        )
    };
    files.setToolTip(Some(&NSString::from_str(s.ssh_files_hint)));
    files.setControlSize(NSControlSize::Large);
    let edit = borderless(target, mtm, "pencil", s.ssh_edit, sel!(editCard:));
    let delete = borderless(target, mtm, "trash", s.ssh_delete_hint, sel!(deleteCard:));
    for view in [&chips as &NSView, &connect, &files, &edit, &delete] {
        add(&card, view);
    }
    for constraint in [
        chips
            .topAnchor()
            .constraintEqualToAnchor_constant(&card.topAnchor(), COLLAPSED_HEIGHT + 4.0),
        chips
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&card.leadingAnchor(), TEXT_INSET),
        connect
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&card.leadingAnchor(), TEXT_INSET),
        connect
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&card.bottomAnchor(), -14.0),
        files
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&connect.trailingAnchor(), 8.0),
        files
            .centerYAnchor()
            .constraintEqualToAnchor(&connect.centerYAnchor()),
        delete
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&card.trailingAnchor(), -10.0),
        edit.trailingAnchor()
            .constraintEqualToAnchor_constant(&delete.leadingAnchor(), -4.0),
        delete
            .centerYAnchor()
            .constraintEqualToAnchor(&connect.centerYAnchor()),
        edit.centerYAnchor()
            .constraintEqualToAnchor(&connect.centerYAnchor()),
    ] {
        constraint.setActive(true);
    }
    chips
        .trailingAnchor()
        .constraintLessThanOrEqualToAnchor_constant(&card.trailingAnchor(), -14.0)
        .setActive(true);
    card
}

/// 선택한 카드는 강조색을 옅게 깔고 아바타를 진하게 칠합니다.
pub(super) fn highlight(card: &NSView, selected: bool) {
    let views = card.subviews();
    if views.count() < 3 {
        return;
    }
    let background = views.objectAtIndex(0).downcast::<NSBox>();
    let circle = views.objectAtIndex(1).downcast::<NSBox>();
    let letter = views.objectAtIndex(2).downcast::<NSTextField>();
    if let (Ok(background), Ok(circle), Ok(letter)) = (background, circle, letter) {
        paint(&background, &circle, &letter, selected);
    }
}

fn paint(background: &NSBox, circle: &NSBox, letter: &NSTextField, selected: bool) {
    let accent = NSColor::controlAccentColor();
    let tint = accent.colorWithAlphaComponent(0.18);
    if selected {
        background.setFillColor(&tint);
        circle.setFillColor(&accent);
        letter.setTextColor(Some(&NSColor::whiteColor()));
    } else {
        background.setFillColor(&NSColor::quaternaryLabelColor());
        circle.setFillColor(&tint);
        letter.setTextColor(Some(&accent));
    }
}

/// 테두리 없이 색으로만 채운 둥근 면.
pub(super) fn filled(mtm: MainThreadMarker, radius: f64) -> Retained<NSBox> {
    let surface = NSBox::initWithFrame(NSBox::alloc(mtm), Default::default());
    surface.setBoxType(NSBoxType::Custom);
    surface.setTitlePosition(NSTitlePosition::NoTitle);
    surface.setBorderWidth(0.0);
    surface.setCornerRadius(radius);
    surface
}

/// 짧은 정보를 담는 알약 모양 칩.
fn chip(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    let chip = NSView::new(mtm);
    let surface = filled(mtm, 11.0);
    surface.setFillColor(&NSColor::quaternaryLabelColor());
    let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    label.setContentCompressionResistancePriority_forOrientation(
        250.0,
        NSLayoutConstraintOrientation::Horizontal,
    );
    add(&chip, &surface);
    add(&chip, &label);
    for constraint in [
        chip.heightAnchor().constraintEqualToConstant(22.0),
        surface
            .leadingAnchor()
            .constraintEqualToAnchor(&chip.leadingAnchor()),
        surface
            .trailingAnchor()
            .constraintEqualToAnchor(&chip.trailingAnchor()),
        surface
            .topAnchor()
            .constraintEqualToAnchor(&chip.topAnchor()),
        surface
            .bottomAnchor()
            .constraintEqualToAnchor(&chip.bottomAnchor()),
        label
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&chip.leadingAnchor(), 9.0),
        label
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&chip.trailingAnchor(), -9.0),
        label
            .centerYAnchor()
            .constraintEqualToAnchor(&chip.centerYAnchor()),
    ] {
        constraint.setActive(true);
    }
    chip
}

fn add(parent: &NSView, child: &NSView) {
    child.setTranslatesAutoresizingMaskIntoConstraints(false);
    parent.addSubview(child);
}

fn borderless(
    target: &SshWindow,
    mtm: MainThreadMarker,
    symbol: &str,
    hint: &str,
    action: objc2::runtime::Sel,
) -> Retained<NSButton> {
    let button = symbol_button(target, mtm, symbol, hint, action);
    button.setBordered(false);
    button
        .widthAnchor()
        .constraintEqualToConstant(26.0)
        .setActive(true);
    button
}

fn last_used_text(seconds: u64) -> String {
    if seconds == 0 {
        return String::new();
    }
    let formatter = NSDateFormatter::new();
    formatter.setDateStyle(NSDateFormatterStyle::ShortStyle);
    formatter.setTimeStyle(NSDateFormatterStyle::ShortStyle);
    // 오늘과 어제는 날짜 대신 그 말로 표시합니다.
    formatter.setDoesRelativeDateFormatting(true);
    formatter
        .stringFromDate(&NSDate::dateWithTimeIntervalSince1970(seconds as f64))
        .to_string()
}
