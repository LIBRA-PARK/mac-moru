//! Line numbers beside the text view, counted from the start of the file across pages.
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSRectFill, NSResponder,
    NSRulerOrientation, NSRulerView, NSScrollView, NSStringDrawing, NSTextView, NSView,
};
use objc2_foundation::{
    NSDictionary, NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSString,
};
use std::cell::Cell;

const FONT_SIZE: f64 = 11.0;

define_class!(
    // NSRulerView has no subclass invariants; AppKit draws it on the main thread.
    #[unsafe(super(NSRulerView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<u64>]
    pub(super) struct LineRuler;

    impl LineRuler {
        // Paints the paper colour instead of the ruler's own chrome, then the numbers.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _rect: NSRect) {
            super::window::paper().setFill();
            // Views no longer clip to their bounds (macOS 14), and the dirty rect can reach
            // into the text beside the ruler; filling it would paint over the text.
            NSRectFill(self.bounds());
            self.draw_numbers();
        }
    }
);

impl LineRuler {
    pub fn new(scroll: &NSScrollView, text: &NSTextView) -> Retained<Self> {
        let this = Self::alloc(scroll.mtm()).set_ivars(Cell::new(1));
        let this: Retained<Self> = unsafe {
            msg_send![super(this), initWithScrollView: scroll, orientation: NSRulerOrientation::VerticalRuler]
        };
        this.setClientView(Some(text));
        // No markers are placed, so give their space to the numbers.
        this.setReservedThicknessForMarkers(0.0);
        // macOS 14부터 뷰가 자기 영역 밖에도 그리므로, 반만 보이는 줄 번호가 아래 상태바에 겹칩니다.
        // 그 이전 macOS는 원래 잘라 그리며 이 메서드가 없습니다.
        if this.respondsToSelector(sel!(setClipsToBounds:)) {
            this.setClipsToBounds(true);
        }
        this
    }

    /// Numbers the page's lines from `first`; `lines` sizes the column for the largest number.
    pub fn show(&self, first: u64, lines: u64) {
        self.ivars().set(first);
        let digits = (first + lines).max(1).to_string().len() as f64;
        self.setRuleThickness(digits * 7.0 + 20.0);
        self.setNeedsDisplay(true);
    }

    fn draw_numbers(&self) {
        let Some(text) = self
            .clientView()
            .and_then(|view| view.downcast::<NSTextView>().ok())
        else {
            return;
        };
        let (Some(layout), Some(container)) = (unsafe { text.layoutManager() }, unsafe {
            text.textContainer()
        }) else {
            return;
        };
        let units: Vec<u16> = text.string().to_string().encode_utf16().collect();
        let visible = text.visibleRect();
        let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(visible, &container);
        let shown = unsafe {
            layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut())
        };
        let font = NSFont::monospacedDigitSystemFontOfSize_weight(FONT_SIZE, 0.0);
        let color = NSColor::secondaryLabelColor();
        let attrs = NSDictionary::<NSString, AnyObject>::from_slices(
            unsafe { &[NSFontAttributeName, NSForegroundColorAttributeName] },
            &[&*font as &AnyObject, &*color as &AnyObject],
        );
        let origin = text.textContainerOrigin().y;
        let edge = self.ruleThickness() - 8.0;
        let first = self.ivars().get();
        for (index, start) in line_starts(&units).into_iter().enumerate() {
            if start < shown.location || (start == units.len() && start > 0) {
                continue;
            }
            if start > shown.location + shown.length {
                break;
            }
            let glyph = layout.glyphIndexForCharacterAtIndex(start);
            let line = unsafe {
                layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
            };
            let top =
                self.convertPoint_fromView(NSPoint::new(0.0, line.origin.y + origin), Some(&text));
            let label = NSString::from_str(&(first + index as u64).to_string());
            // The dictionary holds an NSFont and an NSColor under their AppKit attribute keys.
            unsafe {
                let size = label.sizeWithAttributes(Some(&attrs));
                label.drawAtPoint_withAttributes(
                    NSPoint::new(
                        edge - size.width,
                        top.y + (line.size.height - size.height) / 2.0,
                    ),
                    Some(&attrs),
                );
            }
        }
    }
}

/// UTF-16 offsets where each line starts: the start, and after every line feed.
pub(super) fn line_starts(units: &[u16]) -> Vec<usize> {
    std::iter::once(0)
        .chain(
            units
                .iter()
                .enumerate()
                .filter(|&(_, &u)| u == u16::from(b'\n'))
                .map(|(i, _)| i + 1),
        )
        .collect()
}

/// The range of the line that holds UTF-16 offset `at`, without its line break.
pub(super) fn line_range(text: &NSString, at: usize) -> NSRange {
    let line = text.lineRangeForRange(NSRange::new(at.min(text.length()), 0));
    let content = text
        .substringWithRange(line)
        .to_string()
        .trim_end_matches(['\n', '\r'])
        .encode_utf16()
        .count();
    NSRange::new(line.location, content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_lines_after_each_line_feed() {
        let units: Vec<u16> = "a\n한글\r\n\nb".encode_utf16().collect();
        assert_eq!(line_starts(&units), vec![0, 2, 6, 7]);
        assert_eq!(line_starts(&[]), vec![0]);
    }

    #[test]
    fn selects_a_line_without_its_break() {
        let text = NSString::from_str("one\r\ntwo\nthree");
        assert_eq!(line_range(&text, 5), NSRange::new(5, 3));
        assert_eq!(line_range(&text, 10), NSRange::new(9, 5));
        assert_eq!(line_range(&text, 99), NSRange::new(9, 5));
    }
}
