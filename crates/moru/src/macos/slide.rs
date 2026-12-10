//! 왼쪽 사이드바를 ease-out으로 펴고 접습니다.
//! 사이드바 너비를 바꾸므로 오른쪽 화면이 함께 움직입니다.
use objc2::rc::Retained;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSLayoutConstraint, NSView, NSWorkspace};
use objc2_foundation::{NSObject, NSObjectProtocol, NSTimer};
use std::cell::{Cell, RefCell};
use std::time::Instant;

const DURATION: f64 = 0.25;
/// 평소의 너비 우선순위. 구분선을 끄는 우선순위(490)보다 낮아야 합니다.
pub(super) const RESTING_PRIORITY: f32 = 480.0;
/// 움직이는 동안에는 분할 화면의 다른 조건보다 우선합니다.
const MOVING_PRIORITY: f32 = 999.0;

pub(super) struct State {
    pane: Retained<NSView>,
    /// 사이드바의 최소 너비. 움직이는 동안에는 끕니다.
    minimum: Retained<NSLayoutConstraint>,
    width: Retained<NSLayoutConstraint>,
    open: Cell<bool>,
    /// 폈을 때의 너비.
    full: Cell<f64>,
    /// 시작 너비, 끝 너비, 시작 시각.
    motion: Cell<Option<(f64, f64, Instant)>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

define_class!(
    // NSObject에는 하위 클래스가 지켜야 할 조건이 없고, 타이머는 메인 스레드에서 부릅니다.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    pub(super) struct Slide;

    unsafe impl NSObjectProtocol for Slide {}

    impl Slide {
        #[unsafe(method(step:))]
        fn step_timer(&self, _: &NSTimer) {
            self.step();
        }
    }
);

impl Slide {
    /// `pane`은 숨겨져 있고 `width`는 폈을 때의 너비여야 합니다.
    pub fn new(
        mtm: MainThreadMarker,
        pane: Retained<NSView>,
        minimum: Retained<NSLayoutConstraint>,
        width: Retained<NSLayoutConstraint>,
    ) -> Retained<Self> {
        let full = width.constant();
        let this = Self::alloc(mtm).set_ivars(State {
            pane,
            minimum,
            width,
            open: Cell::new(false),
            full: Cell::new(full),
            motion: Cell::new(None),
            timer: RefCell::default(),
        });
        // NSObject의 지정 초기화 메서드는 인자가 없습니다.
        unsafe { msg_send![super(this), init] }
    }

    pub fn pane(&self) -> &NSView {
        &self.ivars().pane
    }

    /// 펴져 있거나 펴지는 중입니다.
    pub fn is_open(&self) -> bool {
        self.ivars().open.get()
    }

    pub fn open(&self) {
        let state = self.ivars();
        if state.open.replace(true) {
            return;
        }
        let from = if state.pane.isHidden() {
            0.0
        } else {
            state.pane.frame().size.width
        };
        self.animate(from, state.full.get());
    }

    pub fn close(&self) {
        let state = self.ivars();
        if !state.open.replace(false) {
            return;
        }
        let from = state.pane.frame().size.width;
        // 구분선을 끌어 바꾼 너비를 다음에도 씁니다. 움직이는 중의 너비는 남기지 않습니다.
        if state.motion.get().is_none() {
            state.full.set(from);
        }
        self.animate(from, 0.0);
    }

    /// 애니메이션 없이 바로 접습니다.
    pub fn dismiss(&self) {
        self.ivars().open.set(false);
        self.settle();
    }

    fn animate(&self, from: f64, to: f64) {
        let state = self.ivars();
        // 시스템의 "동작 줄이기"를 따릅니다.
        if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
            self.settle();
            return;
        }
        state.minimum.setActive(false);
        state.width.setConstant(from);
        state.width.setPriority(MOVING_PRIORITY);
        state.pane.setHidden(false);
        state.motion.set(Some((from, to, Instant::now())));
        let mut timer = state.timer.borrow_mut();
        if timer.is_none() {
            // 대상인 이 객체는 step:을 구현합니다.
            *timer = Some(unsafe {
                NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                    1.0 / 60.0,
                    self,
                    sel!(step:),
                    None,
                    true,
                )
            });
        }
    }

    fn step(&self) {
        let Some((from, to, started)) = self.ivars().motion.get() else {
            return;
        };
        let progress = (started.elapsed().as_secs_f64() / DURATION).min(1.0);
        self.ivars()
            .width
            .setConstant(from + (to - from) * ease_out(progress));
        if progress >= 1.0 {
            self.settle();
        }
    }

    /// 움직임을 끝내고 평소의 조건으로 돌립니다.
    fn settle(&self) {
        let state = self.ivars();
        state.motion.set(None);
        if let Some(timer) = state.timer.borrow_mut().take() {
            timer.invalidate();
        }
        state.pane.setHidden(!state.open.get());
        state.width.setPriority(RESTING_PRIORITY);
        state.width.setConstant(state.full.get());
        state.minimum.setActive(true);
    }
}

/// 빠르게 시작해 부드럽게 멈추는 3차 곡선.
fn ease_out(progress: f64) -> f64 {
    1.0 - (1.0 - progress).powi(3)
}

#[cfg(test)]
mod tests {
    use super::ease_out;

    #[test]
    fn eases_from_start_to_end() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        // 앞쪽 절반에서 더 많이 움직입니다.
        assert!(ease_out(0.5) > 0.8);
    }
}
