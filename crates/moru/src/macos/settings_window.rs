use super::settings::{LanguageChoice, Settings, Theme, MAX_FONT_SIZE, MIN_FONT_SIZE};
use super::strings::strings;
use super::{ssh_store, terminal, Delegate};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSButton, NSColor, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSFont,
    NSGridCellPlacement, NSGridRow, NSGridRowAlignment, NSGridView, NSImage, NSLayoutAttribute,
    NSPopUpButton, NSStackView, NSStepper, NSTabViewController, NSTabViewControllerTabStyle,
    NSTabViewItem, NSTextField, NSUserInterfaceLayoutOrientation, NSView, NSViewController,
    NSWindow, NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSEdgeInsets, NSRect, NSSize, NSString};

/// Width shared by every pane.
const PANE_WIDTH: f64 = 500.0;
/// Label column width shared by every pane, so the colons line up across tabs.
const LABEL_WIDTH: f64 = 180.0;

pub(super) struct SettingsWindow {
    window: Retained<NSWindow>,
    language: Retained<NSPopUpButton>,
    theme: Retained<NSPopUpButton>,
    markdown_start: Retained<NSPopUpButton>,
    font_size: Retained<NSStepper>,
    font_label: Retained<NSTextField>,
    remote_images: Retained<NSButton>,
    restart_note: Retained<NSGridRow>,
    terminal: Retained<NSPopUpButton>,
    /// `terminal` 팝업의 항목별 값. 내장 터미널, 시스템 기본값(빈 값), 설치된 앱 순서입니다.
    terminal_ids: Vec<&'static str>,
    pub shell: Retained<NSTextField>,
    pub terminal_font: Retained<NSTextField>,
}

impl SettingsWindow {
    pub fn new(delegate: &Delegate, settings: Settings) -> Self {
        let mtm = delegate.mtm();
        let s = strings();

        let popup = |titles: &[&str], selected: usize| {
            let popup = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::ZERO,
                false,
            );
            let titles: Vec<_> = titles.iter().map(|t| NSString::from_str(t)).collect();
            popup.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
            popup.selectItemAtIndex(selected as isize);
            listen(delegate, &popup);
            popup
        };
        let language = popup(
            &[s.follow_system, "한국어", "English"],
            settings.language as usize,
        );
        let theme = popup(&[s.theme_system, s.light, s.dark], settings.theme as usize);
        let markdown_start = popup(
            &[s.mode_text, s.mode_preview],
            usize::from(settings.markdown_preview),
        );

        let mut terminal_ids = vec![terminal::BUILTIN, ""];
        let mut titles = vec![s.terminal_builtin, s.terminal_default];
        for (id, name) in terminal::installed() {
            terminal_ids.push(id);
            titles.push(name);
        }
        let saved = ssh_store::terminal();
        let selected = terminal_ids.iter().position(|id| *id == saved);
        let terminal_popup = popup(&titles, selected.unwrap_or(0));
        // Delegate implements changeTerminal: with the single sender argument.
        unsafe { terminal_popup.setAction(Some(sel!(changeTerminal:))) };

        // 내장 터미널의 글자 입력란. 비워 두면 `placeholder`처럼 동작합니다.
        let field = |value: &str, placeholder: &str| {
            let field = NSTextField::textFieldWithString(&NSString::from_str(value), mtm);
            field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
            field
                .widthAnchor()
                .constraintEqualToConstant(220.0)
                .setActive(true);
            // 대리자는 앱이 끝날 때까지 살아 있습니다.
            unsafe { field.setDelegate(Some(ProtocolObject::from_ref(delegate))) };
            field
        };
        let fallback = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
        let shell = field(&ssh_store::shell(), &fallback);
        let terminal_font = field(&ssh_store::font(), "JetBrainsMono Nerd Font");

        let font_size = NSStepper::new(mtm);
        font_size.setMinValue(MIN_FONT_SIZE);
        font_size.setMaxValue(MAX_FONT_SIZE);
        font_size.setIncrement(1.0);
        font_size.setValueWraps(false);
        font_size.setDoubleValue(settings.text_font_size);
        listen(delegate, &font_size);
        let font_label = NSTextField::labelWithString(&NSString::new(), mtm);
        set_font_label(&font_label, settings.text_font_size);
        let font_row = NSStackView::stackViewWithViews(
            &NSArray::<NSView>::from_slice(&[&font_label, &font_size]),
            mtm,
        );

        // The checkbox targets the delegate's single-sender changeSetting: action.
        let remote_images = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(s.remote_images),
                Some(delegate),
                Some(sel!(changeSetting:)),
                mtm,
            )
        };
        remote_images.setState(if settings.allow_remote_images {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });

        let label = |text: &str| {
            NSTextField::labelWithString(&NSString::from_str(&format!("{text}:")), mtm)
        };
        let note = NSTextField::labelWithString(&NSString::from_str(s.restart_note), mtm);
        note.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let general = form(
            mtm,
            &[
                [&label(s.language), &language],
                [&NSView::new(mtm), &note],
                [&label(s.theme), &theme],
            ],
        );
        let restart_note = general.rowAtIndex(1);
        restart_note.setHidden(true);
        let text = form(mtm, &[[&label(s.font_size), &font_row]]);
        let markdown = form(
            mtm,
            &[
                [&label(s.markdown_start), &markdown_start],
                [&NSView::new(mtm), &remote_images],
            ],
        );

        let ssh = form(
            mtm,
            &[
                [&label(s.terminal), &terminal_popup],
                [&label(s.shell), &shell],
                [&label(s.terminal_font), &terminal_font],
            ],
        );

        let panes = [
            (pane(mtm, &general), s.general, "gearshape"),
            (pane(mtm, &text), s.mode_text, "textformat.size"),
            (pane(mtm, &markdown), s.markdown, "doc.richtext"),
            (pane(mtm, &ssh), "SSH", "terminal"),
        ];
        // 탭을 바꿔도 창 크기가 따라가지 않으므로, 가장 높은 탭에 모두 맞춥니다.
        let height = panes
            .iter()
            .map(|(pane, ..)| pane.fittingSize().height)
            .fold(0.0, f64::max);
        let tabs = NSTabViewController::new(mtm);
        tabs.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
        for (pane, title, symbol) in &panes {
            let size = NSSize::new(PANE_WIDTH, height);
            tabs.addTabViewItem(&tab(mtm, pane, size, title, symbol));
        }

        // Retained by this struct and reused after close.
        let window = NSWindow::windowWithContentViewController(&tabs);
        unsafe { window.setReleasedWhenClosed(false) };
        window.setStyleMask(NSWindowStyleMask::Titled | NSWindowStyleMask::Closable);
        window.setToolbarStyle(NSWindowToolbarStyle::Preference);
        window.center();

        Self {
            window,
            language,
            theme,
            markdown_start,
            font_size,
            font_label,
            remote_images,
            restart_note,
            terminal: terminal_popup,
            terminal_ids,
            shell,
            terminal_font,
        }
    }

    pub fn show(&self) {
        self.window.makeKeyAndOrderFront(None);
    }

    /// The settings the controls currently show; also refreshes the font size label.
    pub fn read(&self) -> Settings {
        let size = self.font_size.doubleValue();
        set_font_label(&self.font_label, size);
        Settings {
            language: match self.language.indexOfSelectedItem() {
                1 => LanguageChoice::Korean,
                2 => LanguageChoice::English,
                _ => LanguageChoice::System,
            },
            theme: match self.theme.indexOfSelectedItem() {
                1 => Theme::Light,
                2 => Theme::Dark,
                _ => Theme::System,
            },
            markdown_preview: self.markdown_start.indexOfSelectedItem() == 1,
            text_font_size: size,
            allow_remote_images: self.remote_images.state() == NSControlStateValueOn,
        }
    }

    /// 선택한 터미널.
    pub fn terminal(&self) -> &'static str {
        usize::try_from(self.terminal.indexOfSelectedItem())
            .ok()
            .and_then(|index| self.terminal_ids.get(index))
            .copied()
            .unwrap_or("")
    }

    pub fn set_restart_note_visible(&self, visible: bool) {
        self.restart_note.setHidden(!visible);
    }
}

/// A pane laid out like macOS settings: right-aligned labels beside left-aligned controls.
fn form(mtm: MainThreadMarker, rows: &[[&NSView; 2]]) -> Retained<NSGridView> {
    let rows: Vec<_> = rows.iter().map(|row| NSArray::from_slice(row)).collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&rows), mtm);
    grid.setRowSpacing(12.0);
    grid.setColumnSpacing(8.0);
    grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
    let labels = grid.columnAtIndex(0);
    labels.setXPlacement(NSGridCellPlacement::Trailing);
    labels.setWidth(LABEL_WIDTH);
    grid
}

fn pane(mtm: MainThreadMarker, form: &NSGridView) -> Retained<NSStackView> {
    let pane = NSStackView::stackViewWithViews(&NSArray::<NSView>::from_slice(&[form]), mtm);
    pane.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    pane.setAlignment(NSLayoutAttribute::Leading);
    pane.setEdgeInsets(NSEdgeInsets {
        top: 24.0,
        left: 30.0,
        bottom: 24.0,
        right: 30.0,
    });
    pane
}

fn tab(
    mtm: MainThreadMarker,
    pane: &NSStackView,
    size: NSSize,
    title: &str,
    symbol: &str,
) -> Retained<NSTabViewItem> {
    pane.setFrameSize(size);
    let controller = NSViewController::new(mtm);
    controller.setView(pane);
    controller.setPreferredContentSize(size);
    // The tab view controller shows the selected pane's title as the window title.
    controller.setTitle(Some(&NSString::from_str(title)));
    let item = NSTabViewItem::tabViewItemWithViewController(&controller);
    item.setLabel(&NSString::from_str(title));
    item.setImage(
        NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            None,
        )
        .as_deref(),
    );
    item
}

fn listen(delegate: &Delegate, control: &NSControl) {
    // Delegate implements changeSetting: with the single sender argument.
    unsafe {
        control.setTarget(Some(delegate));
        control.setAction(Some(sel!(changeSetting:)));
    }
}

fn set_font_label(label: &NSTextField, size: f64) {
    label.setStringValue(&NSString::from_str(&format!("{size:.0} pt")));
}
