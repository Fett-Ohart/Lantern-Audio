// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! "Start Lantern Audio when I log in": a desktop entry in the person's own
//! autostart folder (`$XDG_CONFIG_HOME/autostart`, usually
//! `~/.config/autostart`), the standard place KDE, GNOME and the other
//! desktops look. It lives in the person's home folder, so it needs no
//! password and survives SteamOS updates. Started that way, Lantern Audio
//! waits in the tray and puts the active profile on devices as they're
//! plugged in.
//!
//! Off by default. The file itself is the setting: turning it off removes
//! the file.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The file's name. Desktops match autostart entries by name, so a
/// system-wide entry of the same name (from a distro package, later) is
/// replaced by the person's own choice here.
pub const FILE_NAME: &str = "lantern-audio.desktop";
/// Marks the entry as ours.
const MARK: &str = "X-Lantern-Audio-Login=true";

pub mod msg {
    pub const NOT_WRITTEN: &str = "Lantern Audio couldn't add itself to your login programs. Check that your home folder has free space.";
    pub const NOT_REMOVED: &str = "Lantern Audio couldn't take itself out of your login programs.";
    pub const NO_PROGRAM: &str = "Lantern Audio couldn't tell where it's installed, so it can't start itself at login.";
}

/// `~/.config/autostart/lantern-audio.desktop`.
pub fn autostart_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()).map(|h| h.join(".config")))?;
    Some(base.join("autostart").join(FILE_NAME))
}

/// The program to start at login. An AppImage runs from a folder that is
/// gone after it quits, so its own file (`$APPIMAGE`) is used instead.
pub fn program() -> Option<PathBuf> {
    program_from(std::env::current_exe().ok(), std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR"))
}

/// `program`, with the running file and the environment passed in.
/// `$APPIMAGE` is only believed when this program runs from inside
/// `$APPDIR`, the AppImage's own folder: other AppImages pass both to the
/// programs they start, so a copy installed normally but started from
/// another AppImage would otherwise point the login entry at that one.
fn program_from(exe: Option<PathBuf>, appimage: Option<OsString>, appdir: Option<OsString>) -> Option<PathBuf> {
    let exe = exe.map(undeleted).filter(|p| p.is_absolute());
    let inside = appdir
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .is_some_and(|d| exe.as_ref().is_some_and(|e| e.starts_with(&d)));
    let appimage = appimage.filter(|_| inside).map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file());
    // Inside an AppImage whose file was moved or deleted there is no
    // program to start: the running file lives in a folder that's gone
    // once it quits, so it's never used instead.
    if inside { appimage } else { exe }
}

/// The running file's path without the " (deleted)" Linux adds once the
/// file was replaced while running (a package upgrade, say). The new copy
/// is at the plain path. A file really named that way is kept as it is.
pub(crate) fn undeleted(exe: PathBuf) -> PathBuf {
    match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(plain) if !exe.exists() => PathBuf::from(plain),
        _ => exe,
    }
}

/// Quote a path for a desktop entry's `Exec=` line. The quoting rules
/// apply on top of the file's own backslash escapes, so a backslash needs
/// four, and `"`, `` ` `` and `$` need two before them. `%` is doubled.
/// Paths with line breaks or other control characters are refused.
pub fn exec_quote(path: &Path) -> Option<String> {
    let s = path.to_str()?;
    if s.chars().any(char::is_control) {
        return None;
    }
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    Some(out)
}

/// The desktop entry that starts `program` hidden in the tray.
pub fn entry(program: &Path) -> Option<String> {
    let exec = exec_quote(program)?;
    Some(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Lantern Audio\n\
         Comment=Keeps your audio gear's settings and waits in the tray\n\
         Exec={exec} login\n\
         Icon=io.github.fett_ohart.LanternAudio\n\
         Terminal=false\n\
         NoDisplay=true\n\
         X-GNOME-Autostart-enabled=true\n\
         X-KDE-autostart-phase=2\n\
         {MARK}\n"
    ))
}

/// Whether the entry is there and the desktop hasn't turned it off.
pub fn is_on_at(path: &Path) -> bool {
    path.is_file() && !std::fs::read_to_string(path).is_ok_and(|t| disabled(&t))
}

/// Whether a desktop's own login settings turned the entry off. Xfce, LXQt
/// and KDE write `Hidden=true`; GNOME and Cinnamon write
/// `X-GNOME-Autostart-enabled=false`. Either one is the person's choice.
pub fn disabled(text: &str) -> bool {
    text.lines().filter_map(|l| l.split_once('=')).any(|(k, v)| {
        let (k, v) = (k.trim(), v.trim());
        (k == "Hidden" && v.eq_ignore_ascii_case("true"))
            || (k == "X-GNOME-Autostart-enabled" && v.eq_ignore_ascii_case("false"))
    })
}

/// The program an entry of ours starts: the reverse of `exec_quote`.
pub(crate) fn exec_target(text: &str) -> Option<PathBuf> {
    let line = text.lines().find_map(|l| l.strip_prefix("Exec="))?;
    let quoted = line.strip_suffix(" login")?.strip_prefix('"')?.strip_suffix('"')?;
    // The file's own escapes first (`\\` is one backslash), then the
    // Exec quoting (`\` before a character keeps it), then `%%`.
    let unescape = |s: &str| {
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            out.push(if c == '\\' { it.next()? } else { c });
        }
        Some(out)
    };
    let path = unescape(&unescape(quoted)?)?.replace("%%", "%");
    Some(PathBuf::from(path))
}

/// Add or remove the entry.
pub fn set_at(path: &Path, on: bool, program: Option<&Path>) -> Result<(), &'static str> {
    if !on {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(msg::NOT_REMOVED),
        };
    }
    let text = entry(program.ok_or(msg::NO_PROGRAM)?).ok_or(msg::NO_PROGRAM)?;
    write_whole(path, &text).map_err(|_| msg::NOT_WRITTEN)
}

/// Keep the entry up to date. If the program it starts is gone (an
/// AppImage that was moved, say), point it at this copy; otherwise it keeps
/// starting the copy it starts now, and only the rest of the entry (its
/// icon, say) is brought up to date. Entries that aren't ours, and entries
/// the desktop turned off, are left alone.
pub fn refresh_at(path: &Path, program: Option<&Path>) {
    let Ok(old) = std::fs::read_to_string(path) else { return };
    if !old.contains(MARK) || disabled(&old) {
        return;
    }
    let target = exec_target(&old).filter(|t| t.is_absolute() && t.is_file());
    let Some(new) = target.as_deref().or(program).and_then(entry) else { return };
    if old != new && write_whole(path, &new).is_err() {
        log::warn!("couldn't update the login entry");
    }
}

fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    crate::profiles::write_new(path, text.as_bytes(), None)
}

#[cfg(windows)]
pub use paw::{is_on, refresh, set};

/// PawOS starts what's named in the person's own part of the registry.
#[cfg(windows)]
mod paw {
    use super::{msg, program};
    type Key = *mut std::ffi::c_void;
    const USER: Key = 0x8000_0001_u32 as i32 as isize as Key;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(key: Key, sub: *const u16, name: *const u16, kinds: u32, kind: *mut u32, data: *mut u16, len: *mut u32) -> i32;
        fn RegSetKeyValueW(key: Key, sub: *const u16, name: *const u16, kind: u32, data: *const u16, len: u32) -> i32;
        fn RegDeleteKeyValueW(key: Key, sub: *const u16, name: *const u16) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn place() -> (Vec<u16>, Vec<u16>) {
        (wide(r"Software\Microsoft\Windows\CurrentVersion\Run"), wide("Lantern Audio"))
    }

    pub fn is_on() -> bool {
        let (sub, name) = place();
        // SAFETY: strings that end with a zero; only asks if it's there.
        unsafe { RegGetValueW(USER, sub.as_ptr(), name.as_ptr(), 2, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) == 0 }
    }
    pub fn set(on: bool) -> Result<(), &'static str> {
        let (sub, name) = place();
        if !on {
            // SAFETY: as above.
            let e = unsafe { RegDeleteKeyValueW(USER, sub.as_ptr(), name.as_ptr()) };
            // (2: it wasn't there.)
            return if e == 0 || e == 2 { Ok(()) } else { Err(msg::NOT_REMOVED) };
        }
        let run = wide(&format!("\"{}\" login", program().and_then(|p| p.to_str().map(String::from)).ok_or(msg::NO_PROGRAM)?));
        // SAFETY: as above, and the text is as long as it says.
        let e = unsafe { RegSetKeyValueW(USER, sub.as_ptr(), name.as_ptr(), 1, run.as_ptr(), run.len() as u32 * 2) };
        if e == 0 { Ok(()) } else { Err(msg::NOT_WRITTEN) }
    }
    /// It starts this copy, wherever that is now.
    pub fn refresh() {
        if is_on() && set(true).is_err() {
            log::warn!("couldn't update the login entry");
        }
    }
}

/// The same, for the person's own autostart folder.
#[cfg(not(windows))]
pub fn is_on() -> bool {
    autostart_path().is_some_and(|p| is_on_at(&p))
}

#[cfg(not(windows))]
pub fn set(on: bool) -> Result<(), &'static str> {
    let path = autostart_path().ok_or(if on { msg::NOT_WRITTEN } else { msg::NOT_REMOVED })?;
    set_at(&path, on, program().as_deref())
}

#[cfg(not(windows))]
pub fn refresh() {
    if let Some(path) = autostart_path() {
        refresh_at(&path, program().as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-autostart-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("autostart").join(FILE_NAME)
    }

    #[test]
    fn quoting_follows_the_desktop_entry_rules() {
        assert_eq!(exec_quote(Path::new("/usr/bin/lantern-audio")).unwrap(), "\"/usr/bin/lantern-audio\"");
        assert_eq!(exec_quote(Path::new("/home/a b/Lantern Audio.AppImage")).unwrap(), "\"/home/a b/Lantern Audio.AppImage\"");
        assert_eq!(exec_quote(Path::new("/x/$HOME/`a`/\"q\"")).unwrap(), "\"/x/\\\\$HOME/\\\\`a\\\\`/\\\\\"q\\\\\"\"");
        assert_eq!(exec_quote(Path::new("/x/back\\slash")).unwrap(), "\"/x/back\\\\\\\\slash\"");
        assert_eq!(exec_quote(Path::new("/x/100%")).unwrap(), "\"/x/100%%\"");
        assert!(exec_quote(Path::new("/x/line\nbreak")).is_none());
        assert!(exec_quote(Path::new("/x/tab\there")).is_none());
    }

    #[test]
    fn the_entry_starts_hidden_and_is_marked_as_ours() {
        let e = entry(Path::new("/opt/Lantern Audio.AppImage")).unwrap();
        assert!(e.starts_with("[Desktop Entry]\n"));
        assert!(e.contains("\nExec=\"/opt/Lantern Audio.AppImage\" login\n"));
        assert!(e.contains("\nTerminal=false\n"));
        assert!(e.contains(MARK));
        assert_eq!(e.lines().filter(|l| l.starts_with("Exec=")).count(), 1);
        // The same icon name the packages install and the main entry uses.
        let main = include_str!("../packaging/linux/io.github.fett_ohart.LanternAudio.desktop");
        let icon = main.lines().find(|l| l.starts_with("Icon=")).unwrap();
        assert!(e.lines().any(|l| l == icon), "{icon}");
    }

    #[test]
    fn turning_it_on_and_off() {
        let p = tmp("onoff");
        assert!(!is_on_at(&p));
        set_at(&p, true, Some(Path::new("/usr/bin/lantern-audio"))).unwrap();
        assert!(is_on_at(&p));
        assert!(std::fs::read_to_string(&p).unwrap().contains("Exec=\"/usr/bin/lantern-audio\" login"));
        assert!(!p.with_extension("desktop.tmp").exists());
        set_at(&p, false, None).unwrap();
        assert!(!is_on_at(&p));
        // Off twice is fine.
        set_at(&p, false, None).unwrap();
        // No program known: says so, writes nothing.
        assert_eq!(set_at(&p, true, None), Err(msg::NO_PROGRAM));
        assert!(!is_on_at(&p));
    }

    #[test]
    fn appimage_is_only_believed_from_inside_its_own_folder() {
        let dir = std::env::temp_dir().join(format!("lantern-autostart-{}-appimage", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("Lantern.AppImage");
        std::fs::write(&image, "").unwrap();
        let os = |p: &Path| Some(p.as_os_str().to_owned());
        let mount = Path::new("/tmp/.mount_LanternXyz");
        let inner = mount.join("usr/bin/lantern-audio");
        // Run from inside the AppImage: its own file.
        assert_eq!(program_from(Some(inner.clone()), os(&image), os(mount)), Some(image.clone()));
        // An installed copy started from another AppImage, which passed its
        // own APPIMAGE and APPDIR on: the installed copy.
        let installed = PathBuf::from("/usr/bin/lantern-audio");
        assert_eq!(program_from(Some(installed.clone()), os(&image), os(mount)), Some(installed.clone()));
        // APPIMAGE with no APPDIR: not believed.
        assert_eq!(program_from(Some(inner.clone()), os(&image), None), Some(inner.clone()));
        // Inside, but the AppImage file was moved or deleted: nothing to
        // start (the running file's folder is gone once it quits), so the
        // switch says it can't, rather than writing the mount path.
        assert_eq!(program_from(Some(inner.clone()), os(&dir.join("gone.AppImage")), os(mount)), None);
        let deleted = mount.join("usr/bin/lantern-audio (deleted)");
        assert_eq!(program_from(Some(deleted), None, os(mount)), None);
        let p = dir.join("autostart").join("lantern-audio.desktop");
        assert_eq!(set_at(&p, true, program_from(Some(inner.clone()), os(&dir.join("gone.AppImage")), os(mount)).as_deref()), Err(msg::NO_PROGRAM));
        assert!(!p.exists());
        // A prefix of the folder's name isn't inside it.
        let beside = PathBuf::from("/tmp/.mount_LanternXyzOther/usr/bin/lantern-audio");
        assert_eq!(program_from(Some(beside.clone()), os(&image), os(mount)), Some(beside));
        // Relative paths are never used.
        assert_eq!(program_from(Some(PathBuf::from("lantern-audio")), os(&image), os(Path::new("."))), None);
        assert_eq!(program_from(Some(inner.clone()), Some("Lantern.AppImage".into()), os(mount)), None);
        assert_eq!(program_from(None, os(&image), os(mount)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_program_replaced_while_running_is_started_from_its_plain_path() {
        // After a package upgrade the running file reads as "... (deleted)".
        let gone = PathBuf::from("/nonexistent-lantern/usr/bin/lantern-audio (deleted)");
        assert_eq!(program_from(Some(gone), None, None), Some(PathBuf::from("/nonexistent-lantern/usr/bin/lantern-audio")));
        let e = entry(&program_from(Some(PathBuf::from("/usr/bin/lantern-audio (deleted)")), None, None).unwrap()).unwrap();
        assert!(e.contains("\nExec=\"/usr/bin/lantern-audio\" login\n"), "{e}");
        // A file that really has that name is left alone.
        let dir = std::env::temp_dir().join(format!("lantern-autostart-{}-deleted", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let odd = dir.join("lantern-audio (deleted)");
        std::fs::write(&odd, "").unwrap();
        assert_eq!(program_from(Some(odd.clone()), None, None), Some(odd));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_entry_the_desktop_turned_off_stays_off() {
        for off in ["Hidden=true\n", "X-GNOME-Autostart-enabled=false\n", "Hidden = True\n"] {
            let p = tmp("desktop-off");
            set_at(&p, true, Some(Path::new("/usr/bin/lantern-audio"))).unwrap();
            let text = std::fs::read_to_string(&p).unwrap().replace("X-GNOME-Autostart-enabled=true\n", "") + off;
            std::fs::write(&p, &text).unwrap();
            assert!(!is_on_at(&p), "{off}");
            refresh_at(&p, Some(Path::new("/new/lantern-audio")));
            assert_eq!(std::fs::read_to_string(&p).unwrap(), text, "{off}");
            // Turning the switch on here turns it back on.
            set_at(&p, true, Some(Path::new("/usr/bin/lantern-audio"))).unwrap();
            assert!(is_on_at(&p));
        }
        assert!(!disabled(&entry(Path::new("/usr/bin/lantern-audio")).unwrap()));
    }

    #[test]
    fn the_entry_keeps_starting_a_copy_that_is_still_there() {
        let dir = std::env::temp_dir().join(format!("lantern-autostart-{}-keep", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("odd $name \"q\" 100% back\\slash.AppImage");
        std::fs::write(&first, "").unwrap();
        let p = dir.join("autostart").join(FILE_NAME);
        set_at(&p, true, Some(&first)).unwrap();
        assert_eq!(exec_target(&std::fs::read_to_string(&p).unwrap()).as_deref(), Some(first.as_path()));
        // Another copy starts: the entry still starts the first one.
        refresh_at(&p, Some(Path::new("/usr/bin/lantern-audio")));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), entry(&first).unwrap());
        // An older entry of ours with an old icon is brought up to date,
        // still starting the first copy.
        let old_icon = entry(&first).unwrap().replace("Icon=io.github.fett_ohart.LanternAudio", "Icon=lantern-audio");
        std::fs::write(&p, &old_icon).unwrap();
        refresh_at(&p, Some(Path::new("/usr/bin/lantern-audio")));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), entry(&first).unwrap());
        // Once the first copy is gone, it follows the one that ran.
        std::fs::remove_file(&first).unwrap();
        refresh_at(&p, Some(Path::new("/usr/bin/lantern-audio")));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), entry(Path::new("/usr/bin/lantern-audio")).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_moved_program_is_followed_but_other_entries_are_left_alone() {
        let p = tmp("refresh");
        set_at(&p, true, Some(Path::new("/old/Lantern.AppImage"))).unwrap();
        refresh_at(&p, Some(Path::new("/new/Lantern.AppImage")));
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(t.contains("/new/Lantern.AppImage") && !t.contains("/old/"));
        std::fs::write(&p, "[Desktop Entry]\nExec=something-else\n").unwrap();
        refresh_at(&p, Some(Path::new("/new/Lantern.AppImage")));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "[Desktop Entry]\nExec=something-else\n");
        // Nothing there: nothing is made.
        let q = tmp("none");
        refresh_at(&q, Some(Path::new("/new/Lantern.AppImage")));
        assert!(!q.exists());
    }
}
