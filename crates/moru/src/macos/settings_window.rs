use super::settings::{LanguageChoice, Settings, Theme, MAX_FONT_SIZE, MIN_FONT_SIZE};
use super::strings::strings;
use super::Delegate;
use objc2::rc::Retained;
use objc2::{sel, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSControl, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSGridView, NSPopUpButton, NSStackView, NSStepper, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSEdgeInsets, NSPoint, NSRect, NSSize, NSString};

pub(super) struct SettingsWindow {
    window: Retained<NSWindow>,
    language: Retained<NSPopUpButton>,
    theme: Retained<NSPopUpButton>,
    markdown_start: Retained<NSPopUpButton>,
    font_size: Retained<NSStepper>,
    font_label: Retained<NSTextField>,
    remote_images: Retained<NSButton>,
    restart_note: Retained<NSTextField>,
}

impl SettingsWindow {
    pub fn new(delegate: &Delegate, settings: Settings) -> Self {
        let mtm = delegate.mtm();
        let s = strings();
        // Retained by this struct and reused after close.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(420.0, 240.0)),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(&NSString::from_str(s.settings_title));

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

        let label = |text: &str| NSTextField::labelWithString(&NSString::from_str(text), mtm);
        let header = |text: &str| {
            let header = label(text);
            header.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
            header
        };
        let (general, text, markdown) =
            (header(s.general), header(s.mode_text), header(s.markdown));
        let (language_label, theme_label) = (label(s.language), label(s.theme));
        let (markdown_label, font_label_title) = (label(s.markdown_start), label(s.font_size));
        let empty = NSView::new(mtm);
        let rows: [[&NSView; 2]; 8] = [
            [&general, &NSView::new(mtm)],
            [&language_label, &language],
            [&theme_label, &theme],
            [&markdown_label, &markdown_start],
            [&text, &NSView::new(mtm)],
            [&font_label_title, &font_row],
            [&markdown, &NSView::new(mtm)],
            [&empty, &remote_images],
        ];
        let rows: Vec<_> = rows.iter().map(|row| NSArray::from_slice(row)).collect();
        let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&rows), mtm);
        grid.setRowSpacing(10.0);
        grid.setColumnSpacing(12.0);

        let restart_note = label(s.restart_note);
        restart_note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        restart_note.setHidden(true);
        let stack = NSStackView::stackViewWithViews(
            &NSArray::<NSView>::from_slice(&[&grid, &restart_note]),
            mtm,
        );
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setEdgeInsets(NSEdgeInsets {
            top: 20.0,
            left: 24.0,
            bottom: 20.0,
            right: 24.0,
        });
        window.setContentView(Some(&stack));
        window.setContentSize(stack.fittingSize());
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

    pub fn set_restart_note_visible(&self, visible: bool) {
        self.restart_note.setHidden(!visible);
    }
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
