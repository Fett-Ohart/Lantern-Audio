// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The updater's hidden screen: takes pictures of it, presses a button there,
//! and shows it in a window of the person's own desktop. That window can pass
//! their mouse on, so that they can press the buttons of Beacn's app
//! themselves. The app can't sit on their desktop directly: with
//! a desktop's window manager its question windows don't take clicks inside
//! Darling.
//!
//! Only the mouse goes through, never a key: in Beacn's update window Escape
//! means Continue.

use std::ffi::{CString, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::time::{Duration, Instant};

type Display = c_void;

#[cfg_attr(not(windows), link(name = "dl"))]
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
        XSync(*mut Display, c_int) -> c_int;
        XPutImage(*mut Display, c_ulong, *mut c_void, *mut c_void, c_int, c_int, c_int, c_int, c_uint, c_uint) -> c_int;
        XDestroyImage(*mut c_void) -> c_int;
        XFlush(*mut Display) -> c_int;
        XSetIOErrorHandler(Option<unsafe extern "C" fn(*mut Display) -> c_int>) -> *mut c_void;
        XSetIOErrorExitHandler(*mut Display, Option<unsafe extern "C" fn(*mut Display, *mut c_void)>, *mut c_void);
        XSetErrorHandler(Option<OnError>) -> Option<OnError>;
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
/// The person's window alone was closed by force; the hidden screen is fine.
static WINDOW_LOST: AtomicBool = AtomicBool::new(false);
/// The two connections made here. Lantern's own window lives in the same
/// program, and what goes wrong there is none of this one's business.
/// What was told about errors before us.
static BEFORE: std::sync::Mutex<Option<OnError>> = std::sync::Mutex::new(None);
type OnError = unsafe extern "C" fn(*mut Display, *mut c_void) -> c_int;
static INSIDE: AtomicPtr<Display> = AtomicPtr::new(std::ptr::null_mut());
static OUTSIDE: AtomicPtr<Display> = AtomicPtr::new(std::ptr::null_mut());

fn gone(d: *mut Display) {
    if d == INSIDE.load(Ordering::SeqCst) {
        LOST.store(true, Ordering::SeqCst);
    } else if d == OUTSIDE.load(Ordering::SeqCst) {
        WINDOW_LOST.store(true, Ordering::SeqCst);
    }
}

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
unsafe extern "C" fn carry_on(d: *mut Display, e: *mut c_void) -> c_int {
    if d != INSIDE.load(Ordering::SeqCst) && d != OUTSIDE.load(Ordering::SeqCst) {
        // Somebody else's, such as screen sharing's or Qt's.
        let before = *BEFORE.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the handler that was there before, with its own arguments.
        return before.map_or(0, |h| unsafe { h(d, e) });
    }
    // SAFETY: Xlib hands over an XErrorEvent. 3 is BadWindow, 9 BadDrawable.
    if !e.is_null() && matches!(unsafe { (*(e as *const Mistake)).code }, 3 | 9) {
        gone(d);
    }
    0
}
unsafe extern "C" fn screen_gone(d: *mut Display) -> c_int {
    gone(d);
    0
}
unsafe extern "C" fn stay(d: *mut Display, _: *mut c_void) {
    gone(d);
}

/// XImage up to its line length, as Xlib documents it.
#[repr(C)]
struct Image {
    width: c_int,
    height: c_int,
    xoffset: c_int,
    format: c_int,
    data: *const u8,
    byte_order: c_int,
    bitmap_unit: c_int,
    bitmap_bit_order: c_int,
    bitmap_pad: c_int,
    depth: c_int,
    bytes_per_line: c_int,
    bits_per_pixel: c_int,
}

/// A picture of the hidden screen, three bytes (red, green, blue) a pixel.
#[derive(Clone, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

/// The person's window, and what they did in it since the last look.
struct Shown {
    display: *mut Display,
    window: c_ulong,
    close: c_ulong,
    drawn: Option<Instant>,
}

/// What `turn` found.
#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub struct Did {
    /// They asked to close the window; it stays open until `hide`.
    pub closing: bool,
    /// They pressed a mouse button in it, and it was passed on.
    pub pressed: bool,
}

pub struct Mirror {
    api: Api,
    inside: *mut Display,
    size: (c_uint, c_uint),
    shown: Option<Shown>,
}

impl Mirror {
    /// Checks that the hidden screen can be looked at, before anything starts.
    pub fn can_look() -> Result<(), String> {
        Api::load().map(drop)
    }

    /// Checks that everything a window needs is here too.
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

    /// Looks at the hidden screen `hidden` (":5") of this size. Shows
    /// nothing yet.
    pub fn look(hidden: &str, size: (u32, u32)) -> Result<Mirror, String> {
        let api = Api::load()?;
        let hidden = CString::new(hidden).map_err(|e| e.to_string())?;
        // SAFETY: plain Xlib calls on a display opened here; the pointers
        // handed in live for the call.
        unsafe {
            let old = (api.XSetErrorHandler)(Some(carry_on));
            if old.is_some_and(|h| h as usize != carry_on as *const () as usize) {
                *BEFORE.lock().unwrap_or_else(|e| e.into_inner()) = old;
            }
            (api.XSetIOErrorHandler)(Some(screen_gone));
            let inside = (api.XOpenDisplay)(hidden.as_ptr());
            if inside.is_null() {
                return Err("the hidden screen didn't open".into());
            }
            INSIDE.store(inside, Ordering::SeqCst);
            LOST.store(false, Ordering::SeqCst);
            (api.XSetIOErrorExitHandler)(inside, Some(stay), std::ptr::null_mut());
            // Every window there keeps its whole picture (0: the screen still
            // draws them by itself). Beacn's app doesn't always paint again
            // what another of its windows uncovers, and a question that was
            // answered would seem to stay.
            (api.XCompositeRedirectSubwindows)(inside, (api.XDefaultRootWindow)(inside), 0);
            (api.XFlush)(inside);
            Ok(Mirror { api, inside, size, shown: None })
        }
    }

    /// The same with the window open.
    pub fn open(hidden: &str, size: (u32, u32), title: &str) -> Result<Mirror, String> {
        let mut m = Mirror::look(hidden, size)?;
        m.show(title)?;
        Ok(m)
    }

    /// Opens the person's window, if it isn't open.
    pub fn show(&mut self, title: &str) -> Result<(), String> {
        if self.shown.is_some() {
            self.title(title);
            return Ok(());
        }
        let api = &self.api;
        // SAFETY: as in `look`.
        unsafe {
            let outside = (api.XOpenDisplay)(std::ptr::null());
            if outside.is_null() {
                return Err("the desktop's screen didn't open".into());
            }
            // Both must hold a pixel in the same way.
            if (api.XDefaultDepth)(outside, (api.XDefaultScreen)(outside)) != 24 {
                (api.XCloseDisplay)(outside);
                return Err("the desktop's screen doesn't have 24-bit colors".into());
            }
            OUTSIDE.store(outside, Ordering::SeqCst);
            WINDOW_LOST.store(false, Ordering::SeqCst);
            (api.XSetIOErrorExitHandler)(outside, Some(stay), std::ptr::null_mut());
            let (w, h) = self.size;
            let window = (api.XCreateSimpleWindow)(outside, (api.XDefaultRootWindow)(outside), 0, 0, w, h, 0, 0, 0);
            let close = (api.XInternAtom)(outside, c"WM_DELETE_WINDOW".as_ptr(), 0);
            (api.XSetWMProtocols)(outside, window, &mut { close }, 1);
            (api.XSelectInput)(outside, window, WANTED);
            self.shown = Some(Shown { display: outside, window, close, drawn: None });
            self.title(title);
            (self.api.XMapWindow)(outside, window);
            (self.api.XFlush)(outside);
        }
        Ok(())
    }

    /// Closes the person's window; the hidden screen goes on.
    pub fn hide(&mut self) {
        if let Some(s) = self.shown.take() {
            // SAFETY: opened by `show` and used by nothing else.
            unsafe { (self.api.XCloseDisplay)(s.display) };
            OUTSIDE.store(std::ptr::null_mut(), Ordering::SeqCst);
        }
    }

    pub fn is_shown(&self) -> bool {
        self.shown.is_some()
    }

    /// The hidden screen is gone, or the person's window was closed by
    /// force.
    pub fn lost(&self) -> bool {
        self.screen_lost() || self.window_lost()
    }

    pub fn screen_lost(&self) -> bool {
        LOST.load(Ordering::SeqCst)
    }

    pub fn window_lost(&self) -> bool {
        self.shown.is_some() && WINDOW_LOST.load(Ordering::SeqCst)
    }

    pub fn title(&self, title: &str) {
        let Some(s) = &self.shown else { return };
        let t = CString::new(title).unwrap_or_default();
        // SAFETY: our own window; the text lives for the call.
        unsafe {
            (self.api.XStoreName)(s.display, s.window, t.as_ptr());
            (self.api.XFlush)(s.display);
        }
    }

    /// The hidden screen as it is now.
    pub fn picture(&self) -> Option<Picture> {
        if self.screen_lost() {
            return None;
        }
        let (w, h) = self.size;
        // SAFETY: the image is ours until it's destroyed, and its data holds
        // `height` lines of `bytes_per_line`.
        unsafe {
            let raw = (self.api.XGetImage)(self.inside, (self.api.XDefaultRootWindow)(self.inside), 0, 0, w, h, c_ulong::MAX, 2);
            if raw.is_null() {
                return None;
            }
            let i = &*(raw as *const Image);
            // Blue, green, red and one unused byte, as every PC has it.
            let ok = i.bits_per_pixel == 32 && i.byte_order == 0 && !i.data.is_null() && i.bytes_per_line >= i.width * 4;
            let p = ok.then(|| {
                let (width, height, line) = (i.width as usize, i.height as usize, i.bytes_per_line as usize);
                let all = std::slice::from_raw_parts(i.data, line * height);
                let mut rgb = Vec::with_capacity(width * height * 3);
                for row in all.chunks_exact(line) {
                    for px in row[..width * 4].chunks_exact(4) {
                        rgb.extend_from_slice(&[px[2], px[1], px[0]]);
                    }
                }
                Picture { width, height, rgb }
            });
            (self.api.XDestroyImage)(raw);
            p
        }
    }

    /// One press of the left mouse button at a place on the hidden screen.
    pub fn press(&self, x: i32, y: i32) {
        // SAFETY: plain calls on our own connection.
        unsafe {
            (self.api.XTestFakeMotionEvent)(self.inside, 0, x, y, 0);
            (self.api.XSync)(self.inside, 0);
            std::thread::sleep(Duration::from_millis(250));
            (self.api.XTestFakeButtonEvent)(self.inside, 1, 1, 0);
            (self.api.XSync)(self.inside, 0);
            std::thread::sleep(Duration::from_millis(80));
            (self.api.XTestFakeButtonEvent)(self.inside, 1, 0, 0);
            (self.api.XSync)(self.inside, 0);
            // A button counts only if the mouse is still on it when the app
            // gets around to the release.
            std::thread::sleep(Duration::from_millis(700));
            // Away from every button, so none is lit up in the next picture.
            (self.api.XTestFakeMotionEvent)(self.inside, 0, self.size.0 as c_int - 1, self.size.1 as c_int - 1, 0);
            (self.api.XSync)(self.inside, 0);
        }
    }

    /// Draws a new picture in the person's window when one is due, and
    /// passes their mouse on if `pass` says so. `before_press` runs right
    /// before a press of theirs reaches Beacn's app.
    pub fn turn(&mut self, pass: bool, before_press: &mut dyn FnMut()) -> Did {
        let mut did = Did::default();
        if self.lost() {
            return did;
        }
        let (w, h) = self.size;
        let Some(s) = &mut self.shown else { return did };
        // SAFETY: events are read into room for a whole XEvent and looked at
        // as the kind they say they are; pictures are freed after drawing.
        unsafe {
            while (self.api.XPending)(s.display) > 0 {
                let mut e: [c_long; 24] = [0; 24];
                (self.api.XNextEvent)(s.display, e.as_mut_ptr());
                let kind = *(e.as_ptr() as *const c_int);
                match kind {
                    MOTION | BUTTON_PRESS | BUTTON_RELEASE if pass => {
                        let m = &*(e.as_ptr() as *const Mouse);
                        if kind == BUTTON_PRESS {
                            before_press();
                            did.pressed = true;
                        }
                        (self.api.XTestFakeMotionEvent)(self.inside, 0, m.x, m.y, 0);
                        if kind != MOTION && (1..=5).contains(&m.button) {
                            (self.api.XTestFakeButtonEvent)(self.inside, m.button, (kind == BUTTON_PRESS) as c_int, 0);
                        }
                    }
                    CLIENT_MESSAGE => {
                        let m = &*(e.as_ptr() as *const Message);
                        did.closing |= m.data[0] as c_ulong == s.close;
                    }
                    _ => {}
                }
            }
            (self.api.XFlush)(self.inside);
            if s.drawn.is_none_or(|d| d.elapsed() >= EVERY) {
                s.drawn = Some(Instant::now());
                // 2: ZPixmap.
                let image = (self.api.XGetImage)(self.inside, (self.api.XDefaultRootWindow)(self.inside), 0, 0, w, h, c_ulong::MAX, 2);
                if !image.is_null() {
                    let gc = (self.api.XDefaultGC)(s.display, (self.api.XDefaultScreen)(s.display));
                    (self.api.XPutImage)(s.display, s.window, gc, image, 0, 0, 0, 0, w, h);
                    (self.api.XDestroyImage)(image);
                    (self.api.XFlush)(s.display);
                }
            }
        }
        did
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        self.hide();
        // SAFETY: opened by `look` and used by nothing else.
        unsafe { (self.api.XCloseDisplay)(self.inside) };
        INSIDE.store(std::ptr::null_mut(), Ordering::SeqCst);
    }
}
