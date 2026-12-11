use super::strings::strings;
use super::Delegate;
use objc2::rc::Retained;
use objc2::{sel, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::{ns_string, NSString};

pub(super) fn install(app: &NSApplication, delegate: &Delegate) {
    let mtm = delegate.mtm();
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
        let find = file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.find_file),
            Some(sel!(findFile:)),
            ns_string!("k"),
        );
        find.setTarget(Some(delegate));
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
            ns_string!("t"),
        );
        toggle.setTarget(Some(delegate));
        let files = file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.files_toggle),
            Some(sel!(toggleFileList:)),
            ns_string!("["),
        );
        files.setTarget(Some(delegate));
        file.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(s.close_window),
            Some(sel!(performClose:)),
            ns_string!("w"),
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
    }
    app.setMainMenu(Some(&bar));
}
