//! Files dropped on a pane open there as a new tab. Tabs dragged onto a pane split the window or
//! move to that pane (see `Delegate::perform_drop`).
//!
//! NSWindow does not pass dragging messages on to its delegate, so the pane's root view takes
//! them. The markdown web view, even while hidden, takes any drag over the text and refuses it,
//! so it forwards file drops to the pane too.
use super::Delegate;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadOnly, Message};
use objc2_app_kit::{
    NSDragOperation, NSDraggingDestination, NSDraggingInfo, NSPasteboardTypeFileURL, NSResponder,
    NSView,
};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSRect};
use objc2_pdf_kit::PDFView;
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};

define_class!(
    // A plain NSView; AppKit sends it dragging messages on the main thread.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<Delegate>]
    struct PaneRoot;

    unsafe impl NSObjectProtocol for PaneRoot {}

    unsafe impl NSDraggingDestination for PaneRoot {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.ivars().drag_over(info, self)
        }

        #[unsafe(method(draggingUpdated:))]
        fn dragging_updated(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.ivars().drag_over(info, self)
        }

        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            self.ivars().drag_exited(self);
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag_operation(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.ivars().perform_drop(info, self)
        }
    }
);

define_class!(
    // WKWebView has no subclass invariants; AppKit sends it dragging messages on the main
    // thread.
    #[unsafe(super(WKWebView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<Delegate>]
    struct DropWebView;

    unsafe impl NSObjectProtocol for DropWebView {}

    // Overrides WebKit's handling, which would load a dropped file as a page.
    unsafe impl NSDraggingDestination for DropWebView {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.ivars().drag_over(info, self)
        }

        #[unsafe(method(draggingUpdated:))]
        fn dragging_updated(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.ivars().drag_over(info, self)
        }

        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            self.ivars().drag_exited(self);
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare_for_drag_operation(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.ivars().is_dragging_tab() || super::dropped_file(info).is_some()
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag_operation(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.ivars().perform_drop(info, self)
        }

        #[unsafe(method(concludeDragOperation:))]
        fn conclude_drag_operation(&self, _info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {}
    }
);

define_class!(
    // PDFView has no subclass invariants; AppKit sends it dragging messages on the main
    // thread.
    #[unsafe(super(PDFView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<Delegate>]
    struct DropPdfView;

    unsafe impl NSObjectProtocol for DropPdfView {}

    // PDFView takes a file drag and refuses it; open the file instead.
    unsafe impl NSDraggingDestination for DropPdfView {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.ivars().drag_over(info, self)
        }

        #[unsafe(method(draggingUpdated:))]
        fn dragging_updated(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.ivars().drag_over(info, self)
        }

        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            self.ivars().drag_exited(self);
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare_for_drag_operation(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.ivars().is_dragging_tab() || super::dropped_file(info).is_some()
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag_operation(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.ivars().perform_drop(info, self)
        }

        #[unsafe(method(concludeDragOperation:))]
        fn conclude_drag_operation(&self, _info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {}
    }
);

/// A pane's root view, which opens files dropped on it. Call `accept` once it is in a window.
pub(super) fn pane_root(delegate: &Delegate) -> Retained<NSView> {
    let this = PaneRoot::alloc(delegate.mtm()).set_ivars(delegate.retain());
    let this: Retained<PaneRoot> = unsafe { msg_send![super(this), init] };
    Retained::into_super(this)
}

/// Starts taking file and tab drops on `view`.
pub(super) fn accept(view: &NSView) {
    let tab = super::tab_bar::tab_type();
    view.registerForDraggedTypes(&NSArray::from_slice(&[
        unsafe { NSPasteboardTypeFileURL },
        &*tab,
    ]));
}

/// A web view that opens files dropped on it in Moru instead of loading them.
pub(super) fn web_view(
    delegate: &Delegate,
    frame: NSRect,
    configuration: &WKWebViewConfiguration,
) -> Retained<WKWebView> {
    let this = DropWebView::alloc(delegate.mtm()).set_ivars(delegate.retain());
    let this: Retained<DropWebView> =
        unsafe { msg_send![super(this), initWithFrame: frame, configuration: configuration] };
    accept(&this);
    Retained::into_super(this)
}

/// A PDF view that opens files dropped on it in Moru.
pub(super) fn pdf_view(delegate: &Delegate, frame: NSRect) -> Retained<PDFView> {
    let this = DropPdfView::alloc(delegate.mtm()).set_ivars(delegate.retain());
    let this: Retained<DropPdfView> = unsafe { msg_send![super(this), initWithFrame: frame] };
    accept(&this);
    Retained::into_super(this)
}
