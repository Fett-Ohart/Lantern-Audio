// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! One copy of Lantern Audio at a time.
//!
//! With close and minimize going to the tray, the app keeps running with no
//! window showing. If you then open it again from the app menu, a second
//! copy would start next to the hidden one. Instead the new copy asks the
//! running one to show its window, then exits.
//!
//! The two copies talk over a small socket file in the user's runtime
//! folder (`$XDG_RUNTIME_DIR/lantern-audio.sock`), readable only by them.
//! Without a runtime folder it goes in a private folder of its own in /tmp
//! (`/tmp/lantern-audio-<uid>`, closed to everyone else).
//!
//! The socket is taken before Qt starts (`claim_early`), so two copies
//! opened at nearly the same moment can't both get going; the window then
//! starts answering on it (`listen`).

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, answer)]
        type AppInstance = super::AppInstanceRust;

        /// Start answering other copies. Call once, when the window is up.
        #[qinvokable]
        fn listen(self: Pin<&mut AppInstance>);

        /// Another program asked for something (`lantern-audio do`, see
        /// src/remote.rs), as JSON. The window does it and puts what came of
        /// it in `answer`: "ok", "ok <text>" or "no <why>", before it
        /// returns.
        #[qsignal]
        fn asked(self: Pin<&mut AppInstance>, act: &QString);

        /// Another copy was opened: show the window.
        #[qsignal]
        fn show_requested(self: Pin<&mut AppInstance>);
    }

    impl cxx_qt::Threading for AppInstance {}
}

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::io::{BufRead, BufReader, Read, Write};
use crate::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The socket this copy took before Qt started, waiting for the window's
/// `listen`.
/// This copy answers for Lantern Audio (its socket is the one there).
static SERVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CLAIMED: Mutex<Option<UnixListener>> = Mutex::new(None);

/// The folder used when there's no runtime folder (rare). It's named by
/// the user's number (uid), not $USER, so two users never share it even
/// when USER isn't set; a shared one would be refused to the second user
/// (see `private_dir`), who'd then lose single-copy.
fn fallback_dir() -> PathBuf {
    let who = match crate::unix::my_uid() {
        Ok(me) => me.to_string(),
        Err(_) => std::env::var("USER").unwrap_or_else(|_| "user".into()),
    };
    std::env::temp_dir().join(format!("lantern-audio-{who}"))
}

/// Where the socket lives. LANTERN_INSTANCE_SOCKET overrides it (the tests
/// and the self-test use their own so they never touch a real running copy).
pub fn socket_path() -> PathBuf {
    if let Some(p) = std::env::var_os("LANTERN_INSTANCE_SOCKET") {
        return PathBuf::from(p);
    }
    // No runtime folder (rare): fall back to a private per-user folder in
    // /tmp (see `private_dir`).
    // The runtime folder only when it's really this user's own and closed
    // to others: set to a shared folder by mistake (sudo -E, a script),
    // another user could take the socket first.
    let dir = runtime_dir().unwrap_or_else(fallback_dir);
    dir.join("lantern-audio.sock")
}

/// This user's runtime folder (`$XDG_RUNTIME_DIR`), empty again after
/// logging out, when it's really theirs and closed to others.
pub(crate) fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute() && is_private(p))
}

/// A real folder (not a link), owned by this user, that nobody else can
/// get into. Only looked at, never changed.
fn is_private(dir: &Path) -> bool {
    use crate::unix::fs::{MetadataExt, PermissionsExt};
    let Ok(me) = crate::unix::my_uid() else { return false };
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_dir() && m.uid() == me && m.permissions().mode() & 0o077 == 0)
}

/// Make sure a folder is private: a real folder (not a link), owned by this
/// user and closed to everyone else (0700). It's made that way if it's
/// missing, and closed if it's this user's own but open to others (older
/// versions made it 0755). A link, or a folder owned by someone else, is
/// refused, because another user could have made it to listen in or to
/// stop the app from starting.
pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    use crate::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let refuse = |why: &str| Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{}: {why}", dir.display())));
    let m = std::fs::symlink_metadata(dir)?;
    if !m.file_type().is_dir() {
        return refuse("not a folder");
    }
    // This process's user, without an extra library: /proc/self belongs to it.
    let me = crate::unix::my_uid()?;
    if m.uid() != me {
        return refuse("belongs to another user");
    }
    if m.permissions().mode() & 0o777 != 0o700 {
        // Close it through an open handle, after checking that the handle
        // is the very folder looked at above, so a link swapped in between
        // can't redirect the change.
        let f = std::fs::File::open(dir)?;
        let fm = f.metadata()?;
        if fm.dev() != m.dev() || fm.ino() != m.ino() || !fm.is_dir() || fm.uid() != me {
            return refuse("changed while being checked");
        }
        f.set_permissions(std::fs::Permissions::from_mode(0o700))?;
        if std::fs::symlink_metadata(dir)?.permissions().mode() & 0o777 != 0o700 {
            return refuse("open to other users");
        }
    }
    Ok(())
}

/// The /tmp fallback folder must be private before the socket in it is
/// trusted. The runtime folder (and a test's own path) is left as it is.
fn check_folder(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(dir) if dir == fallback_dir() => private_dir(dir),
        _ => Ok(()),
    }
}

/// Whether another copy is running (without asking it to do anything).
pub fn is_running(path: &Path) -> bool {
    check_folder(path).is_ok() && UnixStream::connect(path).is_ok()
}

/// Ask a running copy to show its window. True if one answered.
pub fn ask_running_copy_to_show(path: &Path) -> bool {
    if check_folder(path).is_err() {
        return false;
    }
    let Ok(mut s) = UnixStream::connect(path) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    // On Wayland the desktop hands the new copy a token that lets a window
    // come to the front; pass it on so the running copy's window can.
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok().filter(|t| usable_token(t));
    let ask = match token {
        Some(t) => format!("show {t}\n"),
        None => "show\n".to_string(),
    };
    if s.write_all(ask.as_bytes()).is_err() {
        return false;
    }
    let mut answer = String::new();
    BufReader::new(s).read_line(&mut answer).is_ok() && answer.trim() == "ok"
}

/// Send a running copy one line and give back its answer, or None when no
/// copy answered.
pub fn ask(path: &Path, line: &str) -> Option<String> {
    check_folder(path).ok()?;
    let mut s = UnixStream::connect(path).ok()?;
    // Longer than the other side ever takes over the one before.
    let _ = s.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    s.write_all(line.as_bytes()).ok()?;
    let mut answer = String::new();
    BufReader::new(s.take(64 * 1024)).read_line(&mut answer).ok()?;
    answer.ends_with('\n').then_some(answer)
}

/// Take the socket for this copy. A file left behind by a copy that crashed
/// is cleared first; a live copy's socket is never taken over.
pub fn claim(path: &Path) -> std::io::Result<UnixListener> {
    check_folder(path)?;
    if path.exists() {
        if UnixStream::connect(path).is_ok() {
            return Err(std::io::Error::new(std::io::ErrorKind::AddrInUse, "another copy is running"));
        }
        std::fs::remove_file(path)?;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let l = UnixListener::bind(path)?;
    use crate::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(l)
}

/// PawOS has no sockets in files, only a file that says where to knock, and
/// two copies opened within a second or two would both find none yet. So
/// there the first copy holds a lock with a name as long as it lives; the
/// system takes it back even after a crash.
///
/// True: this is the only copy. False: another one is, and was asked to show
/// its window (`show`), however long it still needs to start.
#[cfg(windows)]
pub fn only_copy(path: &Path, show: bool) -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(security: *const c_void, owned: i32, name: *const u16) -> *mut c_void;
        fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
    }
    let name: Vec<u16> = format!("Local\\{}", path.to_string_lossy().to_lowercase().replace('\\', "/")).encode_utf16().chain([0]).collect();
    // SAFETY: a name with its end; the handle is kept until the program ends.
    let lock = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if lock.is_null() {
        log::warn!("no lock for a single copy: {}", std::io::Error::last_os_error());
        return !ask_running_copy_to_show(path);
    }
    let asked = std::time::Instant::now();
    loop {
        // Free, or left by a copy that is gone (0x80).
        // SAFETY: the handle from above.
        if matches!(unsafe { WaitForSingleObject(lock, 0) }, 0 | 0x80) {
            // Whatever the file says is old, and someone else may have that
            // port by now.
            let _ = std::fs::remove_file(path);
            return true;
        }
        if !show || ask_running_copy_to_show(path) || asked.elapsed() > Duration::from_secs(300) {
            return false;
        }
        // It's still starting, or just closing: then it's our turn.
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Take the socket before Qt starts and keep it for the window's `listen`.
/// Fails with `AddrInUse` when another copy already has it.
pub fn claim_early(path: &Path) -> std::io::Result<()> {
    let l = claim(path)?;
    *CLAIMED.lock().unwrap_or_else(|p| p.into_inner()) = Some(l);
    Ok(())
}

/// On the way out: the next copy is the one to answer. Only this copy's own
/// socket goes, never one that was there before it.
pub fn let_go(path: &Path) {
    if SERVING.load(std::sync::atomic::Ordering::SeqCst) {
        let _ = std::fs::remove_file(path);
    }
}

/// A desktop's activation token: plain printable text of a sensible length.
fn usable_token(t: &str) -> bool {
    !t.is_empty() && t.len() <= 256 && t.bytes().all(|b| b.is_ascii_graphic())
}

/// Read one request: "show", or "show" and the desktop's activation token.
fn parse_request(line: &str) -> Option<Option<String>> {
    let line = line.trim();
    if line == "show" {
        return Some(None);
    }
    let token = line.strip_prefix("show ")?;
    Some(usable_token(token).then(|| token.to_string()))
}

/// Whether the program on the other end has hung up.
fn gone(conn: &UnixStream) -> bool {
    let _ = conn.set_nonblocking(true);
    let mut c = conn;
    let r = c.read(&mut [0u8; 1]);
    let _ = conn.set_nonblocking(false);
    matches!(r, Ok(0))
}

/// Answer other copies until the app exits. Calls `on_show` for each
/// "show" request, with the desktop's activation token when one came, and
/// `on_do` for each checked `lantern-audio do` request, which gives the
/// answer; anything else is ignored.
pub fn serve(listener: UnixListener, on_show: impl Fn(Option<String>) + Send + 'static, on_do: impl Fn(String, Option<UnixStream>) -> String + Send + 'static) {
    SERVING.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            let ok = BufReader::new((&conn).take(1024)).read_line(&mut line).is_ok();
            if let Some(token) = ok.then(|| parse_request(&line)).flatten() {
                on_show(token);
                let _ = conn.write_all(b"ok\n");
            } else if let Some(act) = ok.then(|| crate::remote::from_line(&line)).flatten() {
                if gone(&conn) {
                    // It gave up waiting its turn and was told so.
                    continue;
                }
                let answer = act.map_or_else(|why| format!("no {why}"), |a| on_do(a.to_string(), conn.try_clone().ok()));
                // One line, whatever it holds.
                let answer: String = answer.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
                let _ = conn.set_write_timeout(Some(Duration::from_secs(2)));
                let _ = conn.write_all(format!("{answer}\n").as_bytes());
            }
        }
    });
}

unsafe extern "C" {
    fn lantern_set_activation_token(token: *const std::ffi::c_char);
}

#[derive(Default)]
pub struct AppInstanceRust {
    listening: bool,
    answer: QString,
}

impl qobject::AppInstance {
    pub fn listen(mut self: Pin<&mut Self>) {
        if self.rust().listening {
            return;
        }
        let path = socket_path();
        // Normally the socket was taken before Qt started; the self-test
        // takes its own here.
        let early = CLAIMED.lock().unwrap_or_else(|p| p.into_inner()).take();
        match early.map_or_else(|| claim(&path), Ok) {
            Ok(listener) => {
                self.as_mut().rust_mut().get_mut().listening = true;
                let qt = self.qt_thread();
                let ui = self.qt_thread();
                let on_do = move |act: String, from: Option<UnixStream>| {
                    let (tx, rx) = std::sync::mpsc::channel();
                    // Told "try again", so it must not happen later too: a
                    // toggle done twice is a mic switched back on.
                    let waiting = Arc::new(Mutex::new(true));
                    let still = waiting.clone();
                    let _ = ui.queue(move |mut me| {
                        let still = still.lock().unwrap_or_else(|p| p.into_inner());
                        if !*still || from.as_ref().is_some_and(gone) {
                            return;
                        }
                        me.as_mut().set_answer(QString::default());
                        me.as_mut().asked(&QString::from(&act));
                        let _ = tx.send(me.answer().to_string());
                    });
                    // The window may be busy; the asking program waits a little longer.
                    let answer = rx.recv_timeout(Duration::from_secs(4)).or_else(|_| {
                        // Waits for one being done right now, whose answer
                        // is then there.
                        *waiting.lock().unwrap_or_else(|p| p.into_inner()) = false;
                        rx.try_recv()
                    });
                    match answer {
                        Ok(a) if !a.is_empty() => a,
                        _ => "no Lantern Audio is busy. Try again in a moment.".to_string(),
                    }
                };
                let on_show = move |token: Option<String>| {
                    let _ = qt.queue(move |me| {
                        if let Some(t) = token.and_then(|t| std::ffi::CString::new(t).ok()) {
                            // SAFETY: a plain C string, copied by the callee.
                            unsafe { lantern_set_activation_token(t.as_ptr()) };
                        }
                        me.show_requested()
                    });
                };
                serve(listener, on_show, on_do);
            }
            Err(e) => log::warn!("couldn't set up {}: {e}", path.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn sock(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-inst-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("lantern-audio.sock")
    }

    #[test]
    fn nobody_answers_when_no_copy_runs() {
        assert!(!ask_running_copy_to_show(&sock("none")));
    }

    #[test]
    fn a_second_copy_asks_the_first_to_show() {
        let p = sock("show");
        let (tx, rx) = mpsc::channel();
        serve(claim(&p).unwrap(), move |_| tx.send(()).unwrap(), |_, _| String::new());
        assert!(ask_running_copy_to_show(&p));
        rx.recv_timeout(Duration::from_secs(2)).expect("first copy was asked to show");
        assert!(ask_running_copy_to_show(&p), "works more than once");
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn the_desktops_raise_permission_is_passed_on_only_when_it_looks_right() {
        assert_eq!(parse_request("show\n"), Some(None));
        assert_eq!(parse_request("show abc_123:x\n"), Some(Some("abc_123:x".into())));
        assert_eq!(parse_request("show two words\n"), Some(None), "still shows, without the odd token");
        assert_eq!(parse_request(&format!("show {}", "a".repeat(300))), Some(None));
        assert_eq!(parse_request("quit\n"), None);
        assert_eq!(parse_request("shown\n"), None);
    }

    #[test]
    fn a_live_copy_is_never_taken_over() {
        let p = sock("live");
        let _first = claim(&p).unwrap();
        let e = claim(&p).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse);
    }

    #[test]
    fn a_file_left_by_a_crashed_copy_is_cleared() {
        let p = sock("stale");
        drop(claim(&p).unwrap()); // the listener goes, the file stays
        assert!(p.exists());
        assert!(!ask_running_copy_to_show(&p));
        let (tx, rx) = mpsc::channel();
        serve(claim(&p).unwrap(), move |_| tx.send(()).unwrap(), |_, _| String::new());
        assert!(ask_running_copy_to_show(&p));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn the_socket_is_private() {
        use crate::unix::fs::PermissionsExt;
        let p = sock("perm");
        let _l = claim(&p).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn the_fallback_folder_is_named_by_uid() {
        use crate::unix::fs::MetadataExt;
        // Two users without USER set must not share one folder.
        let uid = std::fs::metadata("/proc/self").unwrap().uid();
        assert_eq!(fallback_dir(), std::env::temp_dir().join(format!("lantern-audio-{uid}")));
    }

    #[test]
    fn the_fallback_folder_must_be_private() {
        use crate::unix::fs::{MetadataExt, PermissionsExt};
        let d = std::env::temp_dir().join(format!("lantern-inst-{}-private", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        private_dir(&d).unwrap();
        assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700, "made closed to others");
        private_dir(&d).unwrap();
        // One of this user's own that others can read (as older versions
        // made it) is closed, not refused.
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&d).unwrap();
        assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700, "closed to others");
        // A link to a folder is refused, even a private one, and the
        // folder behind it is left as it is.
        let link = d.with_extension("link");
        let _ = std::fs::remove_file(&link);
        crate::unix::fs::symlink(&d, &link).unwrap();
        assert!(private_dir(&link).is_err());
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(private_dir(&link).is_err());
        assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o755, "not changed through a link");
        let _ = std::fs::remove_file(&link);
        // A plain file is refused.
        let f = d.with_extension("file");
        std::fs::write(&f, "").unwrap();
        assert!(private_dir(&f).is_err());
        let _ = std::fs::remove_file(&f);
        // Someone else's folder is refused and left as it is: as root, one
        // handed to another user; otherwise one root owns.
        if std::fs::metadata("/proc/self").unwrap().uid() == 0 {
            let other = d.with_extension("other");
            let _ = std::fs::remove_dir_all(&other);
            std::fs::create_dir(&other).unwrap();
            std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o755)).unwrap();
            crate::unix::fs::chown(&other, Some(65534), Some(65534)).unwrap();
            assert!(private_dir(&other).is_err(), "another user's folder is refused");
            assert_eq!(std::fs::metadata(&other).unwrap().permissions().mode() & 0o777, 0o755);
            let _ = std::fs::remove_dir_all(&other);
        } else {
            assert!(private_dir(Path::new("/usr")).is_err(), "another user's folder is refused");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_socket_taken_early_shuts_out_a_second_copy() {
        let p = sock("early");
        let first = claim(&p).unwrap();
        assert_eq!(claim(&p).unwrap_err().kind(), std::io::ErrorKind::AddrInUse, "before anyone answers on it");
        drop(first);
    }

    #[test]
    fn other_programs_get_an_answer_to_what_they_ask() {
        let p = sock("do");
        serve(claim(&p).unwrap(), |_| {}, |act, _| if act.contains("swap") { "no There's\nno other device.".into() } else { "ok".into() });
        let ask = |w: &[&str]| ask(&p, &crate::remote::to_line(&w.iter().map(|w| w.to_string()).collect::<Vec<_>>())).unwrap();
        assert_eq!(ask(&["mic", "mute"]), "ok\n");
        assert_eq!(ask(&["swap"]), "no There's no other device.\n", "always one line");
        assert!(ask(&["phantom", "on"]).starts_with("no "), "checked on this side too");
        assert!(super::ask(&p, "rm -rf /\n").is_none(), "anything else gets no answer");
    }

    #[test]
    fn a_program_that_gave_up_waiting_isnt_answered_later() {
        let p = sock("gaveup");
        let done = Arc::new(Mutex::new(Vec::new()));
        let log = done.clone();
        serve(claim(&p).unwrap(), |_| {}, move |act, _| {
            std::thread::sleep(Duration::from_millis(300));
            log.lock().unwrap().push(act);
            "ok".into()
        });
        let line = |w: &str| crate::remote::to_line(&["mic".to_string(), w.to_string()]);
        let first = { let (p, l) = (p.clone(), line("mute")); std::thread::spawn(move || super::ask(&p, &l)) };
        std::thread::sleep(Duration::from_millis(100));
        // Asks while the first is being done, then hangs up.
        let mut s = UnixStream::connect(&p).unwrap();
        s.write_all(line("toggle").as_bytes()).unwrap();
        drop(s);
        assert_eq!(first.join().unwrap().as_deref(), Some("ok\n"));
        assert_eq!(super::ask(&p, &line("unmute")).as_deref(), Some("ok\n"));
        let done = done.lock().unwrap();
        assert!(done.len() == 2 && !done.iter().any(|a| a.contains("toggle")), "{done:?}");
    }

    #[test]
    fn junk_requests_are_ignored() {
        let p = sock("junk");
        let (tx, rx) = mpsc::channel();
        serve(claim(&p).unwrap(), move |_| tx.send(()).unwrap(), |_, _| String::new());
        let mut s = UnixStream::connect(&p).unwrap();
        s.write_all(b"rm -rf /\n").unwrap();
        drop(s);
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }

    /// A runtime folder others can get into is passed over for the private
    /// one in /tmp.
    #[test]
    fn a_shared_runtime_folder_is_never_used_for_the_socket() {
        use crate::unix::fs::PermissionsExt;
        let shared = std::env::temp_dir().join(format!("lantern-shared-rt-{}", std::process::id()));
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(!is_private(&shared));
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(is_private(&shared));
        let link = shared.with_extension("link");
        let _ = std::fs::remove_file(&link);
        crate::unix::fs::symlink(&shared, &link).unwrap();
        assert!(!is_private(&link), "a link isn't the folder itself");
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir_all(&shared);
    }
}
