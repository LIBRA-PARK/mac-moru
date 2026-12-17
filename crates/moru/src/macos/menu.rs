use super::strings::{strings, Strings};
use super::Delegate;
use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, Sel};
use objc2::{define_class, msg_send, sel, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSDocument, NSDocumentController, NSEventModifierFlags, NSMenu, NSMenuItem,
};
use objc2_foundation::{ns_string, NSError, NSObjectProtocol, NSString, NSURL};

define_class!(
    // Adds no state; AppKit calls the document controller on the main thread.
    #[unsafe(super = NSDocumentController)]
    #[thread_kind = MainThreadOnly]
    struct RecentFiles;

    impl RecentFiles {
        /// Moru has no NSDocument class, so a chosen recent file goes to the app's own open path.
        #[unsafe(method(openDocumentWithContentsOfURL:display:completionHandler:))]
        fn open_recent(
            &self,
            url: &NSURL,
            _display: Bool,
            done: &DynBlock<dyn Fn(*mut NSDocument, Bool, *mut NSError)>,
        ) {
            let app = NSApplication::sharedApplication(self.mtm());
            if let (Some(delegate), Some(path)) = (app.delegate(), url.path()) {
                // The app delegate implements application:openFile: (see Delegate).
                let _: bool = unsafe { msg_send![&*delegate, application: &*app, openFile: &*path] };
            }
            // No NSDocument was made; a nil error tells AppKit not to show an alert.
            done.call((std::ptr::null_mut(), Bool::NO, std::ptr::null_mut()));
        }
    }
);

pub(super) fn install(app: &NSApplication, delegate: &Delegate) {
    let mtm = delegate.mtm();
    // The first document controller made becomes the shared one; it must exist before the menu.
    let _: Retained<RecentFiles> = unsafe { msg_send![RecentFiles::alloc(mtm), init] };
    let bar = NSMenu::new(mtm);
    let submenu = |title: &NSString| -> Retained<NSMenu> {
        let item = NSMenuItem::new(mtm);
        item.setTitle(title);
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), title);
        item.setSubmenu(Some(&menu));
        bar.addItem(&item);
        menu
    };

    let application = submenu(ns_string!("Moru"));
    let s = strings();
    let file = submenu(&NSString::from_str(s.file_menu));
    let edit = submenu(&NSString::from_str(s.edit_menu));
    let view = submenu(&NSString::from_str(s.view_menu));
    // AppKit fills this with the window list and the tab commands (next tab, merge windows).
    let windows = submenu(&NSString::from_str(s.window_menu));
    let help = submenu(&NSString::from_str(s.help_menu));
    // Each selector is a single-sender AppKit action. Standard commands use the responder chain.
    unsafe {
        let settings = application.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.settings_menu),
            Some(sel!(showSettings:)),
            ns_string!(","),
        );
        settings.setTarget(Some(delegate));
        application.addItem(&NSMenuItem::separatorItem(mtm));
        application.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.quit),
            Some(sel!(terminate:)),
            ns_string!("q"),
        );
        let open = file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.open_file),
            Some(sel!(openDocument:)),
            ns_string!("o"),
        );
        open.setTarget(Some(delegate));
        let recent = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(s.open_recent));
        // Without a nib, AppKit only fills Open Recent once the menu carries this name.
        // A private method: skip it if a future macOS drops it, rather than crash at launch.
        if recent.respondsToSelector(sel!(_setMenuName:)) {
            let _: () = msg_send![&recent, _setMenuName: ns_string!("NSRecentDocumentsMenu")];
        }
        recent.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.clear_menu),
            Some(sel!(clearRecentDocuments:)),
            ns_string!(""),
        );
        file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.open_recent),
            None,
            ns_string!(""),
        )
        .setSubmenu(Some(&recent));
        let find = file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.find_file),
            Some(sel!(findFile:)),
            ns_string!("k"),
        );
        find.setTarget(Some(delegate));
        file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.file_info),
            Some(sel!(showInfo:)),
            ns_string!("i"),
        )
        .setTarget(Some(delegate));
        for (title, action, key, flags) in finder_tools(s) {
            let item = file.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            );
            item.setKeyEquivalentModifierMask(flags);
            item.setTarget(Some(delegate));
        }
        // 대문자 키는 Shift를 포함합니다(⇧⌘K).
        let ssh = file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.ssh_menu),
            Some(sel!(showConnections:)),
            ns_string!("K"),
        );
        ssh.setTarget(Some(delegate));
        let toggle = file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.terminal_toggle),
            Some(sel!(toggleTerminal:)),
            ns_string!("j"),
        );
        toggle.setTarget(Some(delegate));
        let files = file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.files_toggle),
            Some(sel!(toggleFileList:)),
            ns_string!("["),
        );
        files.setTarget(Some(delegate));
        // ⌘W closes the current tab first; the window closes (and the app quits) once it is empty.
        file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.close_tab),
            Some(sel!(closeDocument:)),
            ns_string!("w"),
        )
        .setTarget(Some(delegate));
        file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.close_window),
            Some(sel!(performClose:)),
            ns_string!("W"),
        );
        edit.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.undo),
            Some(sel!(undo:)),
            ns_string!("z"),
        );
        edit.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.cut),
            Some(sel!(cut:)),
            ns_string!("x"),
        );
        edit.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.copy),
            Some(sel!(copy:)),
            ns_string!("c"),
        );
        edit.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.paste),
            Some(sel!(paste:)),
            ns_string!("v"),
        );
        edit.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.select_all),
            Some(sel!(selectAll:)),
            ns_string!("a"),
        );
        edit.addItem(&NSMenuItem::separatorItem(mtm));
        // Find runs on the open file, so the delegate takes these, not the responder chain.
        for (title, action, key) in [
            (s.find, sel!(showFind:), "f"),
            (s.find_next, sel!(findNext:), "g"),
            (s.find_previous, sel!(findPrevious:), "G"),
        ] {
            edit.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
            .setTarget(Some(delegate));
        }
    }
    // Tag 0 is automatic; the rest index ENCODINGS from 1. The delegate checks the current one.
    let encodings = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(s.text_encoding));
    let names = std::iter::once(s.encoding_auto).chain(super::ENCODINGS.iter().map(|e| e.label()));
    for (tag, name) in names.enumerate() {
        let item = unsafe {
            encodings.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str(name),
                Some(sel!(chooseEncoding:)),
                ns_string!(""),
            )
        };
        item.setTag(tag as isize);
        unsafe { item.setTarget(Some(delegate)) };
        if tag == 0 {
            encodings.addItem(&NSMenuItem::separatorItem(mtm));
        }
    }
    unsafe {
        view.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.text_encoding),
            None,
            ns_string!(""),
        )
    }
    .setSubmenu(Some(&encodings));
    view.addItem(&NSMenuItem::separatorItem(mtm));
    // The delegate shows a check on the two toggles and needs text for going to a line.
    for (title, action, key) in [
        (s.line_numbers, sel!(toggleLineNumbers:), ""),
        (s.wrap_lines, sel!(toggleWrap:), ""),
        (s.go_to_line, sel!(goToLine:), "l"),
        (s.split_pane, sel!(splitPane:), "\\"),
        (s.close_pane, sel!(closePane:), "|"),
        // 대괄호에 Shift를 더한 키입니다(⇧⌘] / ⇧⌘[), Safari와 VS Code처럼.
        (s.next_tab, sel!(nextTab:), "}"),
        (s.previous_tab, sel!(previousTab:), "{"),
    ] {
        unsafe {
            view.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
            .setTarget(Some(delegate))
        };
    }
    app.setMainMenu(Some(&bar));
    app.setWindowsMenu(Some(&windows));
    // ⌘/ lists every shortcut read back from this menu bar, so the list never goes stale.
    unsafe {
        help.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.keyboard_shortcuts),
            Some(sel!(showShortcuts:)),
            ns_string!("/"),
        )
        .setTarget(Some(delegate))
    };
    app.setHelpMenu(Some(&help));
}

/// Every menu item with a key equivalent, grouped under its menu's title:
/// "File" then lines of "⌘O<tab>Open…".
pub(super) fn shortcut_list(app: &NSApplication) -> String {
    let mut out = String::new();
    let Some(bar) = app.mainMenu() else {
        return out;
    };
    for top in bar.itemArray() {
        let Some(menu) = top.submenu() else { continue };
        let mut lines = Vec::new();
        collect(&menu, &mut lines);
        if lines.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("{}\n", menu.title()));
        for line in lines {
            out.push_str(&format!("{line}\n"));
        }
    }
    out
}

fn collect(menu: &NSMenu, lines: &mut Vec<String>) {
    for item in menu.itemArray() {
        if let Some(sub) = item.submenu() {
            collect(&sub, lines);
            continue;
        }
        let key = item.keyEquivalent().to_string();
        let label = shortcut_label(&key, item.keyEquivalentModifierMask());
        if !label.is_empty() {
            lines.push(format!("{label}\t{}", item.title()));
        }
    }
}

/// "⇧⌘G" for the key "G" with Command: an upper-case letter means Shift, as AppKit reads it.
pub(super) fn shortcut_label(key: &str, flags: NSEventModifierFlags) -> String {
    if key.is_empty() {
        return String::new();
    }
    // Shift를 눌러야 나오는 기호는 메뉴 막대처럼 원래 키에 ⇧를 붙여 적습니다.
    let (key, shifted) = match key {
        "{" => ("[", true),
        "}" => ("]", true),
        "|" => ("\\", true),
        other => (other, false),
    };
    let shift = shifted
        || flags.contains(NSEventModifierFlags::Shift)
        || key.chars().any(char::is_uppercase);
    [
        (flags.contains(NSEventModifierFlags::Control), "⌃"),
        (flags.contains(NSEventModifierFlags::Option), "⌥"),
        (shift, "⇧"),
        (flags.contains(NSEventModifierFlags::Command), "⌘"),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, mark)| *mark)
    .collect::<String>()
        + &key.to_uppercase()
}

/// File menu items that act on the open file: title, action, key and modifiers.
pub(super) fn finder_tools(
    s: &Strings,
) -> Vec<(&'static str, Sel, &'static str, NSEventModifierFlags)> {
    let command = NSEventModifierFlags::Command;
    vec![
        // An uppercase key includes Shift (⇧⌘R).
        (s.reveal_in_finder, sel!(revealInFinder:), "R", command),
        (
            s.copy_path,
            sel!(copyPath:),
            "c",
            command | NSEventModifierFlags::Option,
        ),
        (s.open_with, sel!(openWithApp:), "", command),
    ]
}

/// Whether a menu action needs a file open in the focused pane.
pub(super) fn needs_open_file(action: Sel) -> bool {
    [sel!(revealInFinder:), sel!(copyPath:), sel!(openWithApp:)].contains(&action)
}

/// Whether `url` is an application bundle that files can be opened with.
pub(super) fn is_app_bundle(url: &NSURL) -> bool {
    url.pathExtension()
        .is_some_and(|ext| ext.to_string().eq_ignore_ascii_case("app"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_menu_offers_finder_tools_with_their_shortcuts() {
        use super::super::strings::KOREAN;
        let shown: Vec<_> = finder_tools(&KOREAN)
            .iter()
            .map(|(title, action, key, flags)| (*title, *action, shortcut_label(key, *flags)))
            .collect();
        assert_eq!(
            shown,
            [
                ("Finder에서 보기", sel!(revealInFinder:), "⇧⌘R".to_owned()),
                ("경로 복사", sel!(copyPath:), "⌥⌘C".to_owned()),
                ("다른 앱으로 열기…", sel!(openWithApp:), String::new()),
            ]
        );
    }

    #[test]
    fn finder_tools_need_an_open_file() {
        for action in [sel!(revealInFinder:), sel!(copyPath:), sel!(openWithApp:)] {
            assert!(needs_open_file(action), "{action:?}");
        }
        assert!(!needs_open_file(sel!(openDocument:)));
        assert!(!needs_open_file(sel!(showFileInfo:)));
    }

    #[test]
    fn opens_files_only_with_app_bundles() {
        let url = |path: &str| NSURL::fileURLWithPath(&NSString::from_str(path));
        assert!(is_app_bundle(&url("/Applications/TextEdit.app")));
        assert!(is_app_bundle(&url("/Applications/Old.APP")));
        assert!(!is_app_bundle(&url("/Applications/notes.txt")));
        assert!(!is_app_bundle(&url("/Applications")));
    }

    #[test]
    fn labels_shortcuts_like_the_menu_bar() {
        let command = NSEventModifierFlags::Command;
        assert_eq!(shortcut_label("o", command), "⌘O");
        assert_eq!(shortcut_label("G", command), "⇧⌘G");
        assert_eq!(shortcut_label("W", command), "⇧⌘W");
        assert_eq!(shortcut_label("\\", command), "⌘\\");
        assert_eq!(shortcut_label("}", command), "⇧⌘]");
        assert_eq!(shortcut_label("{", command), "⇧⌘[");
        assert_eq!(shortcut_label("|", command), "⇧⌘\\");
        assert_eq!(
            shortcut_label("f", command | NSEventModifierFlags::Control),
            "⌃⌘F"
        );
        assert_eq!(shortcut_label("", command), "");
    }
}
