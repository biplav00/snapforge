use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct ClickEvent {
    pub x: f64,
    pub y: f64,
    pub right_click: bool,
    pub timestamp: Instant,
}

#[derive(Clone, Default)]
pub struct ClickTracker {
    clicks: Arc<Mutex<Vec<ClickEvent>>>,
}

impl ClickTracker {
    pub fn new() -> Self {
        Self {
            clicks: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn add(&self, x: f64, y: f64, right_click: bool) {
        let event = ClickEvent {
            x,
            y,
            right_click,
            timestamp: Instant::now(),
        };
        if let Ok(mut clicks) = self.clicks.lock() {
            clicks.push(event);
            if clicks.len() > 64 {
                let drop = clicks.len() - 64;
                clicks.drain(0..drop);
            }
        }
    }

    #[cfg(test)]
    pub fn recent(&self, max_age_ms: u64) -> Vec<ClickEvent> {
        let mut out = Vec::new();
        self.recent_into(max_age_ms, &mut out);
        out
    }

    pub fn recent_into(&self, max_age_ms: u64, out: &mut Vec<ClickEvent>) {
        out.clear();
        let Ok(clicks) = self.clicks.lock() else {
            return;
        };
        let now = Instant::now();
        for c in clicks.iter() {
            if now.duration_since(c.timestamp).as_millis() <= max_age_ms as u128 {
                out.push(*c);
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub fn start(&self) -> Option<ClickTapHandle> {
        macos_tap::start(self.clone())
    }

    #[cfg(windows)]
    pub fn start(&self) -> Option<ClickTapHandle> {
        windows_hook::start(self.clone())
    }
}

#[cfg(target_os = "macos")]
pub use macos_tap::ClickTapHandle;

#[cfg(windows)]
pub use windows_hook::ClickTapHandle;

#[cfg(target_os = "macos")]
pub fn has_permission() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightListenEventAccess() -> bool;
    }
    // SAFETY: no arguments; available since macOS 10.15. It never prompts.
    unsafe { CGPreflightListenEventAccess() }
}

#[cfg(not(target_os = "macos"))]
pub fn has_permission() -> bool {
    true
}

#[cfg(target_os = "macos")]
pub fn request_permission() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGRequestListenEventAccess() -> bool;
    }
    // SAFETY: no arguments; available since macOS 10.15.
    unsafe { CGRequestListenEventAccess() }
}

#[cfg(not(target_os = "macos"))]
pub fn request_permission() -> bool {
    true
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug)]
struct ReenableLimiter {
    max: u32,
    window: Duration,
    last_disable: Option<Instant>,
    attempts_in_window: u32,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl ReenableLimiter {
    const fn new(max: u32, window: Duration) -> Self {
        Self {
            max,
            window,
            last_disable: None,
            attempts_in_window: 0,
        }
    }

    fn on_disable(&mut self, now: Instant) -> Option<u32> {
        let quiet = self
            .last_disable
            .is_none_or(|last| now.saturating_duration_since(last) > self.window);
        if quiet {
            self.attempts_in_window = 0;
        }
        self.last_disable = Some(now);
        self.attempts_in_window = self.attempts_in_window.saturating_add(1);
        (self.attempts_in_window <= self.max).then_some(self.attempts_in_window)
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn test_tracker_new_and_recent_empty() {
        let t = ClickTracker::new();
        let r = t.recent(1000);
        assert!(r.is_empty());
    }

    #[test]
    fn test_tracker_add_and_recent() {
        let t = ClickTracker::new();
        t.add(10.0, 20.0, false);
        let r = t.recent(10_000);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].x, 10.0);
        assert!(!r[0].right_click);
    }

    #[test]
    fn test_tracker_add_right_click() {
        let t = ClickTracker::new();
        t.add(5.0, 6.0, true);
        let r = t.recent(10_000);
        assert_eq!(r.len(), 1);
        assert!(r[0].right_click);
    }

    #[test]
    fn tracker_bounds_queue_at_64_under_flood() {
        let t = ClickTracker::new();
        for i in 0..500 {
            t.add(i as f64, 0.0, false);
        }
        let r = t.recent(u64::MAX);
        assert_eq!(r.len(), 64, "queue must be capped at 64 entries");
        assert_eq!(r.first().unwrap().x, 436.0);
        assert_eq!(r.last().unwrap().x, 499.0);
    }

    #[test]
    fn tracker_recent_zero_age_excludes_past_clicks() {
        let t = ClickTracker::new();
        t.add(1.0, 1.0, false);
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert!(
            t.recent(0).is_empty(),
            "0ms window should exclude a 2ms-old click"
        );
    }

    #[test]
    fn tracker_recent_into_reuses_and_clears_buffer() {
        let t = ClickTracker::new();
        t.add(7.0, 8.0, false);
        let mut buf = vec![ClickEvent {
            x: -1.0,
            y: -1.0,
            right_click: false,
            timestamp: Instant::now(),
        }];
        t.recent_into(10_000, &mut buf);
        assert_eq!(buf.len(), 1);
        assert_eq!(buf[0].x, 7.0, "stale entry should have been cleared");
    }

    #[test]
    fn reenable_limiter_caps_a_tight_burst() {
        let mut l = ReenableLimiter::new(5, Duration::from_secs(60));
        let t0 = Instant::now();
        for i in 1..=5 {
            assert_eq!(
                l.on_disable(t0 + Duration::from_millis(i * 10)),
                Some(i as u32)
            );
        }
        assert_eq!(l.on_disable(t0 + Duration::from_millis(100)), None);
        assert_eq!(l.on_disable(t0 + Duration::from_secs(30)), None);
    }

    #[test]
    fn reenable_limiter_resets_after_quiet_window() {
        let mut l = ReenableLimiter::new(5, Duration::from_secs(60));
        let t0 = Instant::now();
        for i in 0..50u64 {
            assert_eq!(l.on_disable(t0 + Duration::from_secs(i * 61)), Some(1));
        }
    }

    #[test]
    fn reenable_limiter_window_is_measured_from_last_disable() {
        let mut l = ReenableLimiter::new(2, Duration::from_secs(60));
        let t0 = Instant::now();
        assert_eq!(l.on_disable(t0), Some(1));
        assert_eq!(l.on_disable(t0 + Duration::from_secs(59)), Some(2));
        assert_eq!(l.on_disable(t0 + Duration::from_secs(118)), None);
        assert_eq!(l.on_disable(t0 + Duration::from_secs(179)), Some(1));
    }

    #[cfg(target_os = "macos")]
    #[ignore = "requires Input Monitoring permission and a live CGSession; not available in CI"]
    #[test]
    fn test_macos_tap_start_drop() {
        let t = ClickTracker::new();
        let h = t.start();
        drop(h);
    }
}

#[cfg(target_os = "macos")]
mod macos_tap {
    use super::{ClickTracker, ReenableLimiter};
    use std::ffi::c_void;
    use std::mem::ManuallyDrop;
    use std::ptr;
    use std::sync::mpsc;
    use std::sync::Arc;

    type CFMachPortRef = *mut c_void;
    type CFRunLoopSourceRef = *mut c_void;
    type CFRunLoopRef = *mut c_void;
    type CFStringRef = *const c_void;
    type CGEventRef = *mut c_void;
    type CGEventTapProxy = *mut c_void;
    type CGEventMask = u64;
    type CGEventType = u32;

    const KCG_HID_EVENT_TAP: u32 = 0;
    const KCG_TAIL_APPEND_EVENT_TAP: u32 = 1;
    const KCG_EVENT_TAP_OPTION_LISTEN_ONLY: u32 = 1;
    const KCG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
    const KCG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
    const KCG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
    const KCG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
    const MAX_REENABLE_ATTEMPTS: u32 = 5;
    const REENABLE_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

    #[repr(C)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    type CGEventTapCallBack = unsafe extern "C" fn(
        proxy: CGEventTapProxy,
        event_type: CGEventType,
        event: CGEventRef,
        user_info: *mut c_void,
    ) -> CGEventRef;

    extern "C" {
        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            events_of_interest: CGEventMask,
            callback: CGEventTapCallBack,
            user_info: *mut c_void,
        ) -> CFMachPortRef;
        fn CFMachPortCreateRunLoopSource(
            allocator: *const c_void,
            port: CFMachPortRef,
            order: isize,
        ) -> CFRunLoopSourceRef;
        fn CFRunLoopGetCurrent() -> CFRunLoopRef;
        fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
        fn CFRunLoopRemoveSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
        fn CFMachPortInvalidate(port: CFMachPortRef);
        fn CFRunLoopRunInMode(
            mode: CFStringRef,
            seconds: f64,
            return_after_source_handled: u8,
        ) -> i32;
        fn CFRunLoopStop(rl: CFRunLoopRef);
        fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
        fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
        fn CFRetain(cf: *const c_void) -> *const c_void;
        fn CFRelease(cf: *const c_void);
        static kCFRunLoopCommonModes: CFStringRef;
        static kCFRunLoopDefaultMode: CFStringRef;
    }

    #[derive(Copy, Clone)]
    struct SendableRunLoop(CFRunLoopRef);
    unsafe impl Send for SendableRunLoop {}
    unsafe impl Sync for SendableRunLoop {}

    pub struct ClickTapHandle {
        run_loop: SendableRunLoop,
        stop: Arc<std::sync::atomic::AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for ClickTapHandle {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::Release);
            unsafe {
                CFRunLoopStop(self.run_loop.0);
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
            unsafe { CFRelease(self.run_loop.0) };
        }
    }

    struct CallbackData {
        tracker: ClickTracker,
        tap: std::sync::atomic::AtomicPtr<c_void>,
        reenable: std::sync::Mutex<ReenableLimiter>,
        stop: Arc<std::sync::atomic::AtomicBool>,
    }

    unsafe extern "C" fn event_callback(
        _proxy: CGEventTapProxy,
        event_type: CGEventType,
        event: CGEventRef,
        user_info: *mut c_void,
    ) -> CGEventRef {
        if user_info.is_null() {
            return event;
        }
        let arc_ptr = user_info as *const Arc<CallbackData>;
        let data = ManuallyDrop::new(unsafe { std::ptr::read(arc_ptr) });

        if event_type == KCG_EVENT_TAP_DISABLED_BY_TIMEOUT
            || event_type == KCG_EVENT_TAP_DISABLED_BY_USER_INPUT
        {
            if data.stop.load(std::sync::atomic::Ordering::Acquire) {
                return event;
            }
            let tap = data.tap.load(std::sync::atomic::Ordering::SeqCst);
            if !tap.is_null() {
                let verdict = data
                    .reenable
                    .lock()
                    .ok()
                    .and_then(|mut l| l.on_disable(std::time::Instant::now()));
                if let Some(attempt) = verdict {
                    CGEventTapEnable(tap, true);
                    tracing::warn!(
                        "[clicks] event tap disabled (type 0x{:x}); re-enabled (attempt {} in window)",
                        event_type,
                        attempt
                    );
                } else {
                    tracing::error!(
                        "[clicks] event tap disabled (type 0x{:x}); giving up after {} re-enables \
                         within {:?} — Input Monitoring permission may have been revoked",
                        event_type,
                        MAX_REENABLE_ATTEMPTS,
                        REENABLE_WINDOW
                    );
                }
            }
            return event;
        }

        let loc = CGEventGetLocation(event);
        let right_click = event_type == KCG_EVENT_RIGHT_MOUSE_DOWN;
        data.tracker.add(loc.x, loc.y, right_click);
        event
    }

    enum SetupResult {
        Ok { run_loop: SendableRunLoop },
        Err,
    }

    pub fn start(tracker: ClickTracker) -> Option<ClickTapHandle> {
        let (tx, rx) = mpsc::sync_channel::<SetupResult>(1);
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop);

        let thread = std::thread::spawn(move || {
            let mask: CGEventMask =
                (1u64 << KCG_EVENT_LEFT_MOUSE_DOWN) | (1u64 << KCG_EVENT_RIGHT_MOUSE_DOWN);

            let data = Arc::new(CallbackData {
                tracker,
                tap: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
                reenable: std::sync::Mutex::new(ReenableLimiter::new(
                    MAX_REENABLE_ATTEMPTS,
                    REENABLE_WINDOW,
                )),
                stop: Arc::clone(&stop_worker),
            });
            let data_raw: *mut Arc<CallbackData> = Box::into_raw(Box::new(Arc::clone(&data)));

            let tap = unsafe {
                CGEventTapCreate(
                    KCG_HID_EVENT_TAP,
                    KCG_TAIL_APPEND_EVENT_TAP,
                    KCG_EVENT_TAP_OPTION_LISTEN_ONLY,
                    mask,
                    event_callback,
                    data_raw.cast::<c_void>(),
                )
            };

            if tap.is_null() {
                tracing::error!(
                    "[clicks] CGEventTapCreate failed — Input Monitoring permission required"
                );
                unsafe {
                    let _ = Box::from_raw(data_raw);
                }
                let _ = tx.send(SetupResult::Err);
                return;
            }

            data.tap.store(tap, std::sync::atomic::Ordering::SeqCst);

            let source = unsafe { CFMachPortCreateRunLoopSource(ptr::null(), tap, 0) };
            if source.is_null() {
                tracing::error!("[clicks] CFMachPortCreateRunLoopSource failed");
                unsafe {
                    data.tap
                        .store(ptr::null_mut(), std::sync::atomic::Ordering::SeqCst);
                    CFMachPortInvalidate(tap);
                    CFRelease(tap);
                    let _ = Box::from_raw(data_raw);
                }
                let _ = tx.send(SetupResult::Err);
                return;
            }
            let current_rl = unsafe { CFRunLoopGetCurrent() };
            unsafe {
                CFRunLoopAddSource(current_rl, source, kCFRunLoopCommonModes);
                CGEventTapEnable(tap, true);
                CFRetain(current_rl);
            }

            let _ = tx.send(SetupResult::Ok {
                run_loop: SendableRunLoop(current_rl),
            });

            while !stop_worker.load(std::sync::atomic::Ordering::Acquire) {
                unsafe {
                    CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.1, 1);
                }
            }

            unsafe {
                CGEventTapEnable(tap, false);
                CFRunLoopRemoveSource(current_rl, source, kCFRunLoopCommonModes);
                CFMachPortInvalidate(tap);
                CFRelease(source);
                CFRelease(tap);
                let _ = Box::from_raw(data_raw);
            }

            drop(data);
        });

        if let Ok(SetupResult::Ok { run_loop }) = rx.recv() {
            Some(ClickTapHandle {
                run_loop,
                stop,
                thread: Some(thread),
            })
        } else {
            let _ = thread.join();
            None
        }
    }
}

#[cfg(windows)]
mod windows_hook {
    use super::ClickTracker;
    use std::cell::RefCell;
    use std::sync::mpsc;
    use std::thread::JoinHandle;
    use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
        UnhookWindowsHookEx, HC_ACTION, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, WH_MOUSE_LL,
        WM_LBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_USER,
    };

    thread_local! {
        static TRACKER: RefCell<Option<ClickTracker>> = const { RefCell::new(None) };
    }

    pub struct ClickTapHandle {
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for ClickTapHandle {
        fn drop(&mut self) {
            let Some(thread) = self.thread.take() else {
                return;
            };
            // SAFETY: the thread is not joined yet, so its id cannot belong to another thread,
            // and it made its message queue before `start` returned. No pointers are passed.
            let posted =
                unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            match posted {
                Ok(()) => {
                    let _ = thread.join();
                }
                Err(e) => tracing::error!("[clicks] could not stop the mouse hook: {e}"),
            }
        }
    }

    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let message = u32::try_from(wparam.0).unwrap_or_default();
        if code.cast_unsigned() == HC_ACTION && matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
            // SAFETY: for HC_ACTION the system passes a valid MSLLHOOKSTRUCT for this call.
            let point = unsafe { (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt };
            TRACKER.with_borrow(|tracker| {
                if let Some(tracker) = tracker {
                    tracker.add(
                        f64::from(point.x),
                        f64::from(point.y),
                        message == WM_RBUTTONDOWN,
                    );
                }
            });
        }
        // SAFETY: the arguments are passed on unchanged, so the click reaches its target.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    pub fn start(tracker: ClickTracker) -> Option<ClickTapHandle> {
        let (ready, started) = mpsc::sync_channel::<windows::core::Result<u32>>(1);
        let thread = std::thread::spawn(move || {
            TRACKER.set(Some(tracker));
            let mut message = MSG::default();
            // SAFETY: `message` is a valid MSG. The call creates this thread's message queue.
            let _ = unsafe { PeekMessageW(&raw mut message, None, WM_USER, WM_USER, PM_NOREMOVE) };
            // SAFETY: a null name returns the handle of the running program, which holds
            // `mouse_proc` and stays loaded.
            let hook = unsafe { GetModuleHandleW(None) }.and_then(|module| {
                // SAFETY: `mouse_proc` has the HOOKPROC signature and lives as long as the program.
                unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(HINSTANCE(module.0)), 0)
                }
            });
            let hook = match hook {
                Ok(hook) => hook,
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            // SAFETY: no arguments.
            let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
            // SAFETY: `message` is a valid MSG. 0 means WM_QUIT and -1 an error; both end the loop.
            while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {}
            // SAFETY: `hook` came from SetWindowsHookExW and is removed only here.
            if let Err(e) = unsafe { UnhookWindowsHookEx(hook) } {
                tracing::error!("[clicks] could not remove the mouse hook: {e}");
            }
        });
        match started.recv() {
            Ok(Ok(thread_id)) => Some(ClickTapHandle {
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                tracing::error!("[clicks] could not install the mouse hook: {e}");
                let _ = thread.join();
                None
            }
            Err(_) => None,
        }
    }
}
