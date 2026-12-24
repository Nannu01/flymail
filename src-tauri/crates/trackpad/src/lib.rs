//! Tells when the fingers touch and leave the trackpad.
//!
//! A web page only gets `wheel` events: when they stop, the fingers may still be there, and
//! when they go on it may be just momentum. A swipe that runs an action must know the
//! difference (`docs/UI_SPEC.md` §4.3). `AppKit` does, through the phase of each event.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fingers {
    /// A gesture begins.
    Down,
    /// It ended: whatever scrolling still comes is momentum.
    Up,
    /// The system took it over.
    Cancelled,
}

/// Calls `on_change` for every gesture over the windows of this app, from now to its end.
/// Must run on the main thread; elsewhere than on macOS it does nothing.
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "AppKit's event monitor has no safe wrapper")]
pub fn watch(on_change: impl Fn(Fingers) + 'static) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventPhase};

    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event that lives as long as this call.
        let phase = unsafe { event.as_ref() }.phase();
        if phase.intersects(NSEventPhase::Began | NSEventPhase::MayBegin) {
            on_change(Fingers::Down);
        } else if phase.contains(NSEventPhase::Ended) {
            on_change(Fingers::Up);
        } else if phase.contains(NSEventPhase::Cancelled) {
            on_change(Fingers::Cancelled);
        }
        // The event goes on to the window, unchanged.
        event.as_ptr()
    });
    // SAFETY: the block returns the very event it received, as AppKit expects.
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::ScrollWheel, &handler)
    };
    // It lasts as long as the app: dropping it would leave the monitor without its handle.
    std::mem::forget(monitor);
}

#[cfg(not(target_os = "macos"))]
pub fn watch(_on_change: impl Fn(Fingers) + 'static) {}
