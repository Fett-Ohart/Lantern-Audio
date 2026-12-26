// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Shows the updater's hidden screen in a window of the person's own desktop
//! and passes their mouse on to it, so that they can press the buttons of
//! Beacn's app themselves. The app can't sit on their desktop directly: with
//! a desktop's window manager its question windows don't take clicks inside
//! Darling.
//!
//! Only the mouse goes through, never a key: in Beacn's update window Escape
//! means Continue.

use std::ffi::{CString, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

type Display = c_void;

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
}

macro_rules! api {
    ($($lib:literal { $($name:ident($($t:ty),*) $(-> $r:ty)?;)* })*) => {
        #[allow(non_snake_case)]
        struct Api { $($($name: unsafe extern "C" fn($($t),*) $(-> $r)?,)*)* }
        impl Api {
            fn load() -> Result<Api, String> {
                $(
                    // SAFETY: plain libraries that do nothing on loading.
                    let lib = unsafe { dlopen($lib.as_ptr(), 2) };
                    if lib.is_null() { return Err(format!("{} is missing", $lib.to_string_lossy())); }
                    $(
                        let c = CString::new(stringify!($name)).unwrap();
                        // SAFETY: `lib` is open and `c` ends in a zero.
                        let $name = unsafe { dlsym(lib, c.as_ptr()) };
                        if $name.is_null() { return Err(format!("{} is missing", stringify!($name))); }
                    )*
                )*
                Ok(Api { $($($name: {
                    // SAFETY: the types are the libraries' documented ones.
                    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($t),*) $(-> $r)?>($name) }
                },)*)* })
            }
        }
    };
}

api! {
    c"libX11.so.6" {
        XOpenDisplay(*const c_char) -> *mut Display;
        XCloseDisplay(*mut Display) -> c_int;
        XDefaultRootWindow(*mut Display) -> c_ulong;
        XCreateSimpleWindow(*mut Display, c_ulong, c_int, c_int, c_uint, c_uint, c_uint, c_ulong, c_ulong) -> c_ulong;
        XStoreName(*mut Display, c_ulong, *const c_char) -> c_int;
        XSelectInput(*mut Display, c_ulong, c_long) -> c_int;
        XMapWindow(*mut Display, c_ulong) -> c_int;
        XInternAtom(*mut Display, *const c_char, c_int) -> c_ulong;
        XSetWMProtocols(*mut Display, c_ulong, *mut c_ulong, c_int) -> c_int;
        XDefaultScreen(*mut Display) -> c_int;
        XDefaultGC(*mut Display, c_int) -> *mut c_void;
        XDefaultDepth(*mut Display, c_int) -> c_int;
        XPending(*mut Display) -> c_int;
        XNextEvent(*mut Display, *mut c_long) -> c_int;
        XGetImage(*mut Display, c_ulong, c_int, c_int, c_uint, c_uint, c_ulong, c_int) -> *mut c_void;
        XPutImage(*mut Display, c_ulong, *mut c_void, *mut c_void, c_int, c_int, c_int, c_int, c_uint, c_uint) -> c_int;
        XDestroyImage(*mut c_void) -> c_int;
        XFlush(*mut Display) -> c_int;
        XSetIOErrorHandler(Option<unsafe extern "C" fn(*mut Display) -> c_int>) -> *mut c_void;
        XSetIOErrorExitHandler(*mut Display, Option<unsafe extern "C" fn(*mut Display, *mut c_void)>, *mut c_void);
        XSetErrorHandler(Option<unsafe extern "C" fn(*mut Display, *mut c_void) -> c_int>) -> *mut c_void;
    }
    c"libXcomposite.so.1" {
        XCompositeRedirectSubwindows(*mut Display, c_ulong, c_int);
    }
    c"libXtst.so.6" {
        XTestFakeMotionEvent(*mut Display, c_int, c_int, c_int, c_ulong) -> c_int;
        XTestFakeButtonEvent(*mut Display, c_uint, c_int, c_ulong) -> c_int;
    }
}

const BUTTON_PRESS: c_int = 4;
const BUTTON_RELEASE: c_int = 5;
const MOTION: c_int = 6;
const CLIENT_MESSAGE: c_int = 33;
/// ButtonPress, ButtonRelease and PointerMotion.
const WANTED: c_long = 1 << 2 | 1 << 3 | 1 << 6;
/// Between two pictures.
const EVERY: Duration = Duration::from_millis(70);

/// XEvent is 24 longs; the parts of it that are read here.
#[repr(C)]
struct Mouse {
    kind: c_int,
    serial: c_ulong,
    sent: c_int,
    display: *mut Display,
    window: c_ulong,
    root: c_ulong,
    child: c_ulong,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    button: c_uint,
}

#[repr(C)]
struct Message {
    kind: c_int,
    serial: c_ulong,
    sent: c_int,
    display: *mut Display,
    window: c_ulong,
    what: c_ulong,
    format: c_int,
    data: [c_long; 5],
}

/// Set when the window or a screen is gone, so that `Mirror` stops there and
/// can be opened again. One mirror at a time is all there is.
static LOST: AtomicBool = AtomicBool::new(false);

/// XErrorEvent up to its error code.
#[repr(C)]
struct Mistake {
    kind: c_int,
    display: *mut Display,
    resource: c_ulong,
    serial: c_ulong,
    code: u8,
}

// Xlib ends the whole program on any error, such as a window somebody else
// closed or a screen that went away. Beacn's app may be writing then, and
// this program has to stay to look after it.
unsafe extern "C" fn carry_on(_: *mut Display, e: *mut c_void) -> c_int {
    // SAFETY: Xlib hands over an XErrorEvent. 3 is BadWindow, 9 BadDrawable.
    if !e.is_null() && matches!(unsafe { (*(e as *const Mistake)).code }, 3 | 9) {
        LOST.store(true, Ordering::SeqCst);
    }
    0
}
unsafe extern "C" fn screen_gone(_: *mut Display) -> c_int {
    LOST.store(true, Ordering::SeqCst);
    0
}
unsafe extern "C" fn stay(_: *mut Display, _: *mut c_void) {
    LOST.store(true, Ordering::SeqCst);
}

pub struct Mirror {
    api: Api,
    inside: *mut Display,
    outside: *mut Display,
    window: c_ulong,
    close: c_ulong,
    size: (c_uint, c_uint),
    drawn: Option<Instant>,
}

impl Mirror {
    /// Checks that everything a mirror needs is here, before anything starts.
    pub fn possible() -> Result<(), String> {
        let api = Api::load()?;
        // SAFETY: a null name means the person's own DISPLAY.
        let d = unsafe { (api.XOpenDisplay)(std::ptr::null()) };
        if d.is_null() {
            return Err("the desktop's screen didn't open".into());
        }
        // SAFETY: just opened, and not used again.
        unsafe { (api.XCloseDisplay)(d) };
        Ok(())
    }

    /// Opens the window. `hidden` is the hidden screen's name (":5"), `size`
    /// its size.
    pub fn open(hidden: &str, size: (u32, u32), title: &str) -> Result<Mirror, String> {
        let api = Api::load()?;
        let hidden = CString::new(hidden).map_err(|e| e.to_string())?;
        // SAFETY: plain Xlib calls on displays opened here; the pointers
        // handed in live for the call.
        unsafe {
            LOST.store(false, Ordering::SeqCst);
            (api.XSetErrorHandler)(Some(carry_on));
            (api.XSetIOErrorHandler)(Some(screen_gone));
            let inside = (api.XOpenDisplay)(hidden.as_ptr());
            if inside.is_null() {
                return Err("the hidden screen didn't open".into());
            }
            let outside = (api.XOpenDisplay)(std::ptr::null());
            if outside.is_null() {
                (api.XCloseDisplay)(inside);
                return Err("the desktop's screen didn't open".into());
            }
            for d in [inside, outside] {
                (api.XSetIOErrorExitHandler)(d, Some(stay), std::ptr::null_mut());
            }
            // Every window there keeps its whole picture (0: the screen still
            // draws them by itself). Beacn's app doesn't always paint again
            // what another of its windows uncovers, and a question that was
            // answered would seem to stay.
            (api.XCompositeRedirectSubwindows)(inside, (api.XDefaultRootWindow)(inside), 0);
            (api.XFlush)(inside);
            let window = (api.XCreateSimpleWindow)(outside, (api.XDefaultRootWindow)(outside), 0, 0, size.0, size.1, 0, 0, 0);
            let close = (api.XInternAtom)(outside, c"WM_DELETE_WINDOW".as_ptr(), 0);
            (api.XSetWMProtocols)(outside, window, &mut { close }, 1);
            (api.XSelectInput)(outside, window, WANTED);
            let m = Mirror { api, inside, outside, window, close, size, drawn: None };
            m.title(title);
            (m.api.XMapWindow)(outside, window);
            // Both must hold a pixel in the same way.
            if (m.api.XDefaultDepth)(outside, (m.api.XDefaultScreen)(outside)) != 24 {
                return Err("the desktop's screen doesn't have 24-bit colors".into());
            }
            Ok(m)
        }
    }

    /// The window was closed by force, or one of the screens is gone. This
    /// mirror is of no more use then; another may be opened.
    pub fn lost(&self) -> bool {
        LOST.load(Ordering::SeqCst)
    }

    pub fn title(&self, title: &str) {
        let t = CString::new(title).unwrap_or_default();
        // SAFETY: our own window; the text lives for the call.
        unsafe {
            (self.api.XStoreName)(self.outside, self.window, t.as_ptr());
            (self.api.XFlush)(self.outside);
        }
    }

    /// Passes the mouse on and draws a new picture when one is due. Says
    /// true when the person asked to close the window; it stays open.
    pub fn turn(&mut self) -> bool {
        let mut closing = false;
        if self.lost() {
            return false;
        }
        // SAFETY: events are read into room for a whole XEvent and looked at
        // as the kind they say they are; pictures are freed after drawing.
        unsafe {
            while (self.api.XPending)(self.outside) > 0 {
                let mut e: [c_long; 24] = [0; 24];
                (self.api.XNextEvent)(self.outside, e.as_mut_ptr());
                let kind = *(e.as_ptr() as *const c_int);
                match kind {
                    MOTION | BUTTON_PRESS | BUTTON_RELEASE => {
                        let m = &*(e.as_ptr() as *const Mouse);
                        (self.api.XTestFakeMotionEvent)(self.inside, 0, m.x, m.y, 0);
                        if kind != MOTION && (1..=5).contains(&m.button) {
                            (self.api.XTestFakeButtonEvent)(self.inside, m.button, (kind == BUTTON_PRESS) as c_int, 0);
                        }
                    }
                    CLIENT_MESSAGE => {
                        let m = &*(e.as_ptr() as *const Message);
                        closing |= m.data[0] as c_ulong == self.close;
                    }
                    _ => {}
                }
            }
            (self.api.XFlush)(self.inside);
            if self.drawn.is_none_or(|d| d.elapsed() >= EVERY) {
                self.drawn = Some(Instant::now());
                let (w, h) = self.size;
                // 2: ZPixmap.
                let image = (self.api.XGetImage)(self.inside, (self.api.XDefaultRootWindow)(self.inside), 0, 0, w, h, c_ulong::MAX, 2);
                if !image.is_null() {
                    let gc = (self.api.XDefaultGC)(self.outside, (self.api.XDefaultScreen)(self.outside));
                    (self.api.XPutImage)(self.outside, self.window, gc, image, 0, 0, 0, 0, w, h);
                    (self.api.XDestroyImage)(image);
                    (self.api.XFlush)(self.outside);
                }
            }
        }
        closing
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        // SAFETY: both were opened by `open` and are used by nothing else.
        unsafe {
            (self.api.XCloseDisplay)(self.outside);
            (self.api.XCloseDisplay)(self.inside);
        }
    }
}
