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

    let application = submenu(ns_string!("Moruoo"));
    let file = submenu(ns_string!("파일"));
    let edit = submenu(ns_string!("편집"));
    // Each selector is a single-sender AppKit action. Standard commands use the responder chain.
    unsafe {
        application.addItemWithTitle_action_keyEquivalent(
            ns_string!("Moruoo 종료"),
            Some(sel!(terminate:)),
            ns_string!("q"),
        );
        let open = file.addItemWithTitle_action_keyEquivalent(
            ns_string!("파일 열기…"),
            Some(sel!(openDocument:)),
            ns_string!("o"),
        );
        open.setTarget(Some(delegate));
        file.addItemWithTitle_action_keyEquivalent(
            ns_string!("창 닫기"),
            Some(sel!(performClose:)),
            ns_string!("w"),
        );
        edit.addItemWithTitle_action_keyEquivalent(
            ns_string!("복사"),
            Some(sel!(copy:)),
            ns_string!("c"),
        );
        edit.addItemWithTitle_action_keyEquivalent(
            ns_string!("모두 선택"),
            Some(sel!(selectAll:)),
            ns_string!("a"),
        );
    }
    app.setMainMenu(Some(&bar));
}
