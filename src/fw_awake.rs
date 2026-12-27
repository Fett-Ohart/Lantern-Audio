// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Keeps the computer from going to sleep (or shutting down without
//! asking) while a firmware update runs.
//!
//! It asks the system's login manager (systemd-logind, on every desktop
//! Linux we support, SteamOS included) through its own `systemd-inhibit`
//! program, which holds the request until the program it runs ends. That
//! program is `cat` reading from us, so the request ends the moment we let
//! go, also if Lantern Audio itself stops. No root is needed: logind lets
//! the person at the computer do this. KDE, GNOME and the others follow it
//! and show who is keeping the computer awake.
//!
//! Without systemd-inhibit (systems without systemd) nothing is held and
//! the log says so; the update itself still asks the person, on screen, to
//! keep the device plugged in and Lantern Audio open.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// What is asked for, most first. Some systems refuse the lid and key
/// parts, so the update then settles for less.
const ASKS: [&str; 3] = ["sleep:idle:shutdown:handle-lid-switch:handle-suspend-key:handle-hibernate-key", "sleep:idle:shutdown", "sleep"];

/// How long a refusal can take to show.
const SETTLE: Duration = Duration::from_millis(400);

/// Held while the computer is kept awake. Dropping it lets go.
pub struct KeepAwake {
    child: Option<Child>,
    /// What was held (for the tests).
    #[cfg_attr(not(test), allow(dead_code))]
    pub what: Option<&'static str>,
}

impl KeepAwake {
    pub fn take(why: &str) -> KeepAwake {
        match find_program() {
            Some(p) => KeepAwake::with_program(&p, why),
            None => {
                log::warn!("systemd-inhibit isn't here, so the computer can't be kept awake during the update");
                KeepAwake { child: None, what: None }
            }
        }
    }

    pub fn with_program(program: &Path, why: &str) -> KeepAwake {
        for what in ASKS {
            let spawned = crate::fw_darling::on_its_own(&mut Command::new(program))
                .args([format!("--what={what}"), "--who=Lantern Audio".into(), format!("--why={why}"), "--mode=block".into(), "cat".into()])
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn();
            let mut child = match spawned {
                Ok(c) => c,
                Err(e) => {
                    log::warn!("couldn't keep the computer awake: {e}");
                    return KeepAwake { child: None, what: None };
                }
            };
            let from = Instant::now();
            let mut ended = None;
            while from.elapsed() < SETTLE {
                if let Ok(Some(status)) = child.try_wait() {
                    ended = Some(status);
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            match ended {
                None => {
                    log::info!("keeping the computer awake during the update ({what})");
                    return KeepAwake { child: Some(child), what: Some(what) };
                }
                Some(status) => {
                    let mut why_not = String::new();
                    if let Some(mut e) = child.stderr.take() {
                        let _ = e.read_to_string(&mut why_not);
                    }
                    log::warn!("the computer couldn't be kept awake with {what} ({status}): {}", why_not.trim());
                }
            }
        }
        KeepAwake { child: None, what: None }
    }

    pub fn holding(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            // Closing its input ends `cat`, and with it the request.
            drop(c.stdin.take());
            let from = Instant::now();
            while matches!(c.try_wait(), Ok(None)) && from.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn find_program() -> Option<PathBuf> {
    ["/usr/bin/systemd-inhibit", "/bin/systemd-inhibit"].into_iter().map(PathBuf::from).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for systemd-inhibit: notes its arguments, refuses the lid
    /// part, and otherwise holds until its input closes.
    fn fake(dir: &Path) -> PathBuf {
        let p = dir.join("systemd-inhibit");
        std::fs::write(
            &p,
            format!(
                "#!/bin/sh\necho \"$@\" >> {}/asked\ncase \"$1\" in *handle-lid-switch*) echo refused >&2; exit 1;; esac\nexec cat > /dev/null\n",
                dir.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn it_holds_while_kept_and_lets_go_when_dropped() {
        let dir = std::env::temp_dir().join(format!("lantern-awake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let prog = fake(&dir);
        let mut a = KeepAwake::with_program(&prog, "Updating");
        assert!(a.holding());
        assert_eq!(a.what, Some("sleep:idle:shutdown"), "settles for less when the lid part is refused");
        let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
        assert!(asked.contains("--who=Lantern Audio") && asked.contains("--mode=block") && asked.contains("--why=Updating"), "{asked}");
        let pid = a.child.as_ref().unwrap().id();
        drop(a);
        assert!(!Path::new(&format!("/proc/{pid}")).exists() || std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default().contains(") Z"), "let go");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_program_holds_nothing_and_doesnt_fail() {
        let mut a = KeepAwake::with_program(Path::new("/nothing/systemd-inhibit"), "x");
        assert!(!a.holding());
        assert_eq!(a.what, None);
    }
}
