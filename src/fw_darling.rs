// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//
// Firmware updater: runs Beacn's Mac app inside our own Darling copy, with
// nothing on the person's screen and no root. Everything it makes lives in
// the updater's work folder, which is deleted afterwards:
//
//   <work>/darling-home    HOME for the session
//   <work>/darling-prefix  Darling's Mac file system (DPREFIX)
//   <work>/darling-tmp     TMPDIR
//   <work>/darling.log     Darling's own output, for a bug report while it runs
//                          (kept, cleaned of names, after a failed update)
//
// Once the update says writing has begun (the `writing` flag given at the
// start), the session never stops Beacn's app: stopping it, or dropping
// the session, first waits for the app to end by itself, however long
// that takes. Cutting it off halfway could leave the device without
// working firmware.
//
// The screen is a hidden X server (Xvfb) of its own; the person's DISPLAY and
// WAYLAND_DISPLAY are never passed on, so no window can show up for them.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Why a hidden session couldn't start.
#[derive(Debug, PartialEq)]
pub enum StartError {
    /// The kit has no `bin/darling`.
    NoDarling,
    /// No hidden screen program (Xvfb) in the kit or on the system.
    NoHiddenScreen,
    /// The hidden screen didn't come up.
    HiddenScreen(String),
    /// Darling or Beacn's app didn't start.
    Launch(String),
}

/// Starts a program in a session of its own, away from the terminal Lantern
/// Audio may have been started in: Ctrl+C there, or closing it, reaches every
/// program of the terminal, and would end Beacn's app in the middle of an
/// update.
pub fn on_its_own(c: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt;
    unsafe extern "C" {
        fn setsid() -> i32;
    }
    // SAFETY: only `setsid`, which may be called between fork and exec.
    unsafe {
        c.pre_exec(|| {
            setsid();
            Ok(())
        })
    }
}

/// The hidden screen: an Xvfb that only this session uses.
struct HiddenScreen {
    child: Child,
    display: String,
}

/// Where the hidden screen program is.
#[derive(Debug, PartialEq)]
struct ScreenProgram {
    program: PathBuf,
    /// The kit's own copy brings its libraries and keyboard data (most
    /// desktops don't have Xvfb installed).
    libs: Option<PathBuf>,
    xkb: Option<PathBuf>,
}

impl HiddenScreen {
    fn find(kit: &Path) -> Option<ScreenProgram> {
        let ours = kit.join("xvfb");
        if ours.join("bin/Xvfb").is_file() {
            return Some(ScreenProgram {
                program: ours.join("bin/Xvfb"),
                libs: Some(ours.join("lib")).filter(|d| d.is_dir()),
                xkb: Some(ours.join("share/xkb")).filter(|d| d.is_dir()),
            });
        }
        for dir in ["/usr/bin", "/usr/local/bin", "/bin"] {
            let p = Path::new(dir).join("Xvfb");
            if p.is_file() {
                return Some(ScreenProgram { program: p, libs: None, xkb: None });
            }
        }
        None
    }

    fn start(screen: &ScreenProgram, work: &Path, size: (u32, u32)) -> Result<HiddenScreen, StartError> {
        // -displayfd 1: Xvfb picks a free display number and writes it on
        // its standard output once it is ready.
        let mut cmd = Command::new(&screen.program);
        cmd.args(["-displayfd", "1", "-screen", "0", &format!("{}x{}x24", size.0, size.1), "-nolisten", "tcp", "-noreset"]);
        if let Some(xkb) = &screen.xkb {
            cmd.arg("-xkbdir").arg(xkb);
        }
        cmd.env_clear();
        if let Some(libs) = &screen.libs {
            cmd.env("LD_LIBRARY_PATH", libs);
        }
        let mut child = on_its_own(&mut cmd)
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", work.join("darling-home"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| StartError::HiddenScreen(e.to_string()))?;
        let out = child.stdout.take().expect("piped");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(out).read_line(&mut line);
            let _ = tx.send(line);
        });
        match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(line) if line.trim().parse::<u32>().is_ok() => {
                Ok(HiddenScreen { child, display: format!(":{}", line.trim()) })
            }
            other => {
                let _ = child.kill();
                let _ = child.wait();
                Err(StartError::HiddenScreen(format!("{other:?}")))
            }
        }
    }
}

impl Drop for HiddenScreen {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How long Darling gets to shut down by itself.
const SHUTDOWN_WITHIN: Duration = Duration::from_secs(15);

/// Darling running Beacn's app on a hidden screen. Dropping it stops
/// everything it started.
pub struct HiddenSession {
    darling: PathBuf,
    work: PathBuf,
    app: Option<Child>,
    screen: Option<HiddenScreen>,
    writing: Arc<AtomicBool>,
}

impl HiddenSession {
    /// Starts Darling with Beacn's app (`program` is the app's executable,
    /// `BEACN.app/Contents/MacOS/<name>`), all inside `work`.
    pub fn start(kit: &Path, work: &Path, program: &Path, writing: Arc<AtomicBool>) -> Result<HiddenSession, StartError> {
        Self::start_sized(kit, work, program, writing, (1280, 800))
    }

    /// The same with a hidden screen of a given size.
    pub fn start_sized(kit: &Path, work: &Path, program: &Path, writing: Arc<AtomicBool>, size: (u32, u32)) -> Result<HiddenSession, StartError> {
        let darling = kit.join("bin/darling");
        if !darling.is_file() {
            return Err(StartError::NoDarling);
        }
        let xvfb = HiddenScreen::find(kit).ok_or(StartError::NoHiddenScreen)?;
        for d in ["darling-home", "darling-prefix", "darling-tmp"] {
            fs::create_dir_all(work.join(d)).map_err(|e| StartError::Launch(e.to_string()))?;
        }
        let screen = HiddenScreen::start(&xvfb, work, size)?;
        let mut session = HiddenSession { darling, work: work.to_path_buf(), app: None, screen: Some(screen), writing };
        let log = fs::File::create(work.join("darling.log")).map_err(|e| StartError::Launch(e.to_string()))?;
        let log2 = log.try_clone().map_err(|e| StartError::Launch(e.to_string()))?;
        let child = on_its_own(&mut session.command())
            .arg(program)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(log2)
            .spawn()
            .map_err(|e| StartError::Launch(e.to_string()))?;
        session.app = Some(child);
        Ok(session)
    }

    /// The display number of the hidden screen (for driving the app).
    pub fn display(&self) -> &str {
        self.screen.as_ref().map(|s| s.display.as_str()).unwrap_or("")
    }

    /// A command for the `darling` launcher with this session's settings
    /// and nothing else from Lantern's own environment.
    fn command(&self) -> Command {
        let mut c = Command::new(&self.darling);
        c.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.work.join("darling-home"))
            .env("DPREFIX", self.work.join("darling-prefix"))
            .env("TMPDIR", self.work.join("darling-tmp"))
            .env("DARLING_NONROOT", "1")
            .env("DISPLAY", self.display())
            .env("LANG", "C.UTF-8");
        if let Ok(user) = std::env::var("USER") {
            c.env("USER", &user).env("LOGNAME", &user);
        }
        c
    }

    /// True while Beacn's app is still running.
    pub fn running(&mut self) -> bool {
        match self.app.as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => false,
        }
    }

    /// Darling's own output so far (stays in the work folder).
    #[cfg(test)]
    pub fn log(&self) -> String {
        fs::read_to_string(self.work.join("darling.log")).unwrap_or_default()
    }

    /// True once the update has started writing to the device.
    pub fn writing(&self) -> bool {
        self.writing.load(Ordering::SeqCst)
    }

    /// While writing: wait for Beacn's app to end by itself, with no time
    /// limit. `on_slow` is called once after `slow`, so the window can say
    /// it's taking longer than usual. Does nothing before writing begins.
    pub fn wait_while_writing(&mut self, slow: Duration, on_slow: &dyn Fn()) {
        if !self.writing() {
            return;
        }
        let from = Instant::now();
        let mut told = false;
        while self.running() {
            if !told && from.elapsed() >= slow {
                told = true;
                on_slow();
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Stops the app, Darling and the hidden screen, and makes sure no
    /// process of this session is left. Returns how many leftovers had to
    /// be stopped by force (0 when Darling shut down cleanly). Once writing
    /// has begun it first waits for Beacn's app to end by itself.
    pub fn stop(&mut self) -> usize {
        if self.writing() {
            log::info!("waiting for Beacn's app to finish before stopping the helper");
            self.wait_while_writing(Duration::MAX, &|| {});
        }
        // Darling's own shutdown, with a time limit: if Darling itself is
        // frozen it would wait forever, and the leftovers are stopped below
        // anyway.
        if let Ok(mut c) = self.command().arg("shutdown").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            let deadline = Instant::now() + SHUTDOWN_WITHIN;
            while matches!(c.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(mut c) = self.app.take() {
            let deadline = Instant::now() + Duration::from_secs(10);
            while matches!(c.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        let forced = stop_leftovers(&self.work.join("darling-prefix"));
        self.screen = None;
        forced
    }
}

impl Drop for HiddenSession {
    fn drop(&mut self) {
        if self.app.is_some() || self.screen.is_some() {
            self.stop();
        }
    }
}

/// Our processes whose environment names `prefix` as DPREFIX: anything the
/// session started (darlingserver, the app and its helpers).
pub fn session_processes(prefix: &Path) -> Vec<u32> {
    let want = format!("DPREFIX={}", prefix.display());
    let me = std::process::id();
    let mut found = Vec::new();
    let Ok(dir) = fs::read_dir("/proc") else { return found };
    for entry in dir.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else { continue };
        if pid == me {
            continue;
        }
        // Only processes we are allowed to read, which means our own.
        let Ok(env) = fs::read(entry.path().join("environ")) else { continue };
        if env.split(|b| *b == 0).any(|v| v == want.as_bytes()) {
            found.push(pid);
        }
    }
    found
}

fn stop_leftovers(prefix: &Path) -> usize {
    let mut forced = 0;
    for round in 0..3 {
        let left = session_processes(prefix);
        if left.is_empty() {
            break;
        }
        let signal = if round == 0 { "-TERM" } else { "-KILL" };
        for pid in &left {
            let _ = Command::new("kill").args([signal, &pid.to_string()]).stderr(Stdio::null()).status();
        }
        forced = forced.max(left.len());
        std::thread::sleep(Duration::from_millis(500));
    }
    forced
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ctrl+C goes to the whole group of a terminal's programs.
    #[test]
    fn a_program_on_its_own_isnt_in_our_group() {
        let mut c = on_its_own(Command::new("sleep").arg("30")).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let stat = fs::read_to_string(format!("/proc/{}/stat", c.id())).unwrap();
        let after: Vec<&str> = stat.rsplit(')').next().unwrap().split_whitespace().collect();
        // After the name: state, parent, group, session.
        assert_eq!((after[2], after[3]), (c.id().to_string().as_str(), c.id().to_string().as_str()));
        let _ = c.kill();
        let _ = c.wait();
    }

    #[test]
    fn a_kit_without_darling_is_refused() {
        let work = std::env::temp_dir().join(format!("lantern-fw-darling-{}", std::process::id()));
        let kit = work.join("kit");
        fs::create_dir_all(&kit).unwrap();
        let r = HiddenSession::start(&kit, &work, Path::new("/nothing"), Arc::default());
        assert!(matches!(r, Err(StartError::NoDarling)));
        fs::remove_dir_all(&work).unwrap();
    }

    #[test]
    fn the_kits_own_hidden_screen_comes_first_with_its_libraries() {
        let kit = std::env::temp_dir().join(format!("lantern-fw-screen-{}", std::process::id()));
        fs::create_dir_all(kit.join("xvfb/bin")).unwrap();
        fs::create_dir_all(kit.join("xvfb/lib")).unwrap();
        fs::create_dir_all(kit.join("xvfb/share/xkb")).unwrap();
        fs::write(kit.join("xvfb/bin/Xvfb"), b"").unwrap();
        let found = HiddenScreen::find(&kit).unwrap();
        assert_eq!(found.program, kit.join("xvfb/bin/Xvfb"));
        assert_eq!(found.libs, Some(kit.join("xvfb/lib")));
        assert_eq!(found.xkb, Some(kit.join("xvfb/share/xkb")));
        fs::remove_dir_all(&kit).unwrap();
    }

    /// A pretend `darling` whose "app" takes a few seconds and says when it
    /// has finished; `darling shutdown` just ends.
    fn slow_kit(dir: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let kit = dir.join("kit");
        fs::create_dir_all(kit.join("bin")).unwrap();
        let d = kit.join("bin/darling");
        fs::write(&d, "#!/bin/sh\nif [ \"$1\" = shutdown ]; then kill \"$(cat \"$HOME/app.pid\")\" 2>/dev/null; exit 0; fi\necho $$ > \"$HOME/app.pid\"\nsleep 2 &\nwait $!\necho finished by itself\n").unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        kit
    }

    #[test]
    fn once_writing_begins_stopping_waits_for_beacns_app_to_finish() {
        if HiddenScreen::find(Path::new("/nothing")).is_none() {
            eprintln!("no Xvfb here, so this test can't run");
            return;
        }
        let dir = std::env::temp_dir().join(format!("lantern-fw-writing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let kit = slow_kit(&dir);
        // Before writing: stopping cuts the app off at once.
        let work = dir.join("before");
        let mut s = HiddenSession::start(&kit, &work, Path::new("/app"), Arc::default()).unwrap();
        let from = Instant::now();
        s.stop();
        assert!(from.elapsed() < Duration::from_millis(1800), "{:?}", from.elapsed());
        assert!(!s.log().contains("finished by itself"));
        // Once writing: dropping the session (an early return, a `?`) waits
        // for the app to end by itself.
        let work = dir.join("writing");
        let writing = Arc::new(AtomicBool::new(false));
        let s = HiddenSession::start(&kit, &work, Path::new("/app"), writing.clone()).unwrap();
        writing.store(true, Ordering::SeqCst);
        drop(s);
        let log = fs::read_to_string(work.join("darling.log")).unwrap();
        assert!(log.contains("finished by itself"), "{log}");
        assert!(session_processes(&work.join("darling-prefix")).is_empty());
        // And the window can hear when it's slow.
        let work = dir.join("slow");
        let writing = Arc::new(AtomicBool::new(true));
        let mut s = HiddenSession::start(&kit, &work, Path::new("/app"), writing).unwrap();
        let told = std::cell::Cell::new(false);
        s.wait_while_writing(Duration::from_millis(500), &|| told.set(true));
        assert!(told.get() && !s.running());
        drop(s);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn leftovers_are_found_by_their_prefix_only() {
        let prefix = std::env::temp_dir().join(format!("lantern-fw-prefix-{}", std::process::id()));
        let mut c = Command::new("sleep").arg("30").env("DPREFIX", &prefix).spawn().unwrap();
        let other = Command::new("sleep").arg("30").env("DPREFIX", "/somewhere/else").spawn().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(session_processes(&prefix), vec![c.id()]);
        assert_eq!(stop_leftovers(&prefix), 1);
        let _ = c.wait();
        assert!(session_processes(&prefix).is_empty());
        let mut other = other;
        let _ = other.kill();
        let _ = other.wait();
    }

    /// Runs Beacn's real Mac app in our Darling for a short while, on a
    /// hidden screen, then stops it and checks nothing is left. Needs
    /// LANTERN_TEST_DARLING_KIT (an installed Darling) and
    /// LANTERN_TEST_BEACN_APP (an unpacked BEACN.app), so it is not part of
    /// the normal test run.
    #[test]
    #[ignore]
    fn beacn_app_runs_hidden_and_leaves_nothing() {
        let kit = PathBuf::from(std::env::var("LANTERN_TEST_DARLING_KIT").unwrap());
        let app = PathBuf::from(std::env::var("LANTERN_TEST_BEACN_APP").unwrap());
        let plist = fs::read_to_string(app.join("Contents/Info.plist")).unwrap();
        let exe = crate::fw_unpack::plist_string(&plist, "CFBundleExecutable").unwrap();
        let work = std::env::temp_dir().join(format!("lantern-fw-run-{}", std::process::id()));
        fs::create_dir_all(&work).unwrap();
        let started = Instant::now();
        let mut s = HiddenSession::start(&kit, &work, &app.join("Contents/MacOS").join(exe), Arc::default()).unwrap();
        assert!(s.display().starts_with(':'));
        assert_ne!(Some(s.display().to_string()), std::env::var("DISPLAY").ok(), "never the person's screen");
        std::thread::sleep(Duration::from_secs(40));
        assert!(s.running(), "Beacn's app should still be running:\n{}", s.log());
        let prefix = work.join("darling-prefix");
        assert!(!session_processes(&prefix).is_empty());
        let forced = s.stop();
        eprintln!("ran {:?}, leftovers stopped by force: {forced}", started.elapsed());
        assert!(session_processes(&prefix).is_empty());
        drop(s);
        fs::remove_dir_all(&work).unwrap();
        assert!(!work.exists());
    }
}
