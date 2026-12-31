// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! `lantern-audio put-back`: the computer's sound as it was before Lantern
//! Audio, for when it's removed. A package's remove script runs it with
//! `everyone`, as root, before it takes the program away (never for an
//! update): the devices Lantern Audio made sit in each person's own home
//! folder, so each person's part is done as that person, not as root.
//! What they set up in Lantern Audio stays, for if they come back.

use crate::sound_graph::{self as sg, Change, Tools};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Lantern's device file, inside a home folder.
const DEVICE_FILE: &str = ".config/pipewire/pipewire.conf.d/50-lantern-audio.conf";
/// Its entry for starting at login: a program of its own accord, which would
/// be left behind for someone who never turned the devices on.
const LOGIN_FILE: &str = ".config/autostart/lantern-audio.desktop";
/// The most one person's part may take.
const PATIENCE: Duration = Duration::from_secs(45);

/// People with a home folder of their own, from /etc/passwd: name, number
/// and home.
fn people(passwd: &str) -> Vec<(String, u32, PathBuf)> {
    passwd
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            let (name, uid, home) = (*f.first()?, f.get(2)?.parse().ok()?, Path::new(*f.get(5)?));
            let person = (1000..65534).contains(&uid) && home.is_absolute() && home != Path::new("/") && !name.starts_with('-');
            person.then(|| (name.to_owned(), uid, home.to_owned()))
        })
        .collect()
}

/// The people (by number) who have the installed program `me` open. (After an
/// update the old one can still run; its file counts as deleted then.)
fn has_it_open(me: &Path) -> Vec<u32> {
    let Ok(all) = std::fs::read_dir("/proc") else { return Vec::new() };
    all.flatten()
        .filter(|e| std::fs::read_link(e.path().join("exe")).is_ok_and(|x| crate::autostart::undeleted(x) == me))
        .filter(|e| e.file_name().to_str() != Some(&std::process::id().to_string()))
        .filter_map(|e| std::fs::metadata(e.path()).ok())
        .map(|m| crate::unix::fs::MetadataExt::uid(&m))
        .collect()
}

/// Whether a process runs a program called lantern-audio, in whatever way it
/// was started (inside an AppImage the process has another name).
fn is_lantern(exe: &Path) -> bool {
    exe.file_name().is_some_and(|n| n == "lantern-audio")
}

/// Whether this person uses another copy than the installed one, `me` (an
/// AppImage): it's open, or it's what starts at login. Their sound is that
/// copy's, and stays.
fn uses_another(me: &Path, uid: u32, home: &Path) -> bool {
    let same = |p: &Path| p == me || p.canonicalize().is_ok_and(|p| p == me);
    let entry = std::fs::read_to_string(home.join(LOGIN_FILE)).ok().and_then(|t| crate::autostart::exec_target(&t));
    if entry.is_some_and(|p| p.is_file() && !same(&p)) {
        return true;
    }
    let Ok(all) = std::fs::read_dir("/proc") else { return false };
    all.flatten()
        .filter(|e| std::fs::metadata(e.path()).is_ok_and(|m| crate::unix::fs::MetadataExt::uid(&m) == uid))
        .filter_map(|e| std::fs::read_link(e.path().join("exe")).ok())
        .map(crate::autostart::undeleted)
        .any(|x| is_lantern(&x) && !same(&x))
}

/// As root: everyone on this computer who has Lantern Audio's devices, has
/// it start at login, or has it open.
fn everyone() {
    let Ok(me) = std::env::current_exe() else { return };
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    let open = has_it_open(&me);
    for (name, uid, home) in people(&passwd) {
        if !open.contains(&uid) && ![DEVICE_FILE, LOGIN_FILE].iter().any(|f| home.join(f).exists()) {
            continue;
        }
        if !open.contains(&uid) && uses_another(&me, uid, &home) {
            continue;
        }
        // (That person's session, if there is one: the sound to restart.)
        let run = format!("/run/user/{uid}");
        // (In a session of its own and with nothing to type into, so a
        // person's own programs never get at the terminal of whoever
        // removes the package.)
        let mut c = Command::new("setsid");
        c.args(["--wait", "runuser", "-u", &name, "--"]).arg(&me).arg("put-back");
        c.stdin(std::process::Stdio::null());
        c.env_clear().env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").env("HOME", &home).env("USER", &name).current_dir("/");
        if Path::new(&run).is_dir() {
            c.env("XDG_RUNTIME_DIR", &run).env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={run}/bus"));
        }
        let done = c.spawn().is_ok_and(|mut child| {
            let from = Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(s)) => break s.success(),
                    Ok(None) if from.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(100)),
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break false;
                    }
                }
            }
        });
        if !done {
            eprintln!("Lantern Audio couldn't put one person's sound back. They can delete the file ~/{DEVICE_FILE} and log in again.");
        }
    }
}

/// End the running copies of this program. (The settings are written down as
/// they change, so nothing is lost.)
#[cfg(windows)]
fn close_running() {
    #[repr(C)]
    struct Entry {
        size: u32,
        usage: u32,
        id: u32,
        heap: usize,
        module: u32,
        threads: u32,
        parent: u32,
        base: i32,
        flags: u32,
        file: [u16; 260],
    }
    type Handle = *mut std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(what: u32, id: u32) -> Handle;
        fn Process32FirstW(all: Handle, entry: *mut Entry) -> i32;
        fn Process32NextW(all: Handle, entry: *mut Entry) -> i32;
        fn OpenProcess(access: u32, inherit: i32, id: u32) -> Handle;
        fn QueryFullProcessImageNameW(process: Handle, flags: u32, name: *mut u16, len: *mut u32) -> i32;
        fn TerminateProcess(process: Handle, code: u32) -> i32;
        fn WaitForSingleObject(what: Handle, ms: u32) -> u32;
        fn CloseHandle(what: Handle) -> i32;
    }
    let Ok(me) = std::env::current_exe() else { return };
    // SAFETY: plain system calls on a list and on programs opened and closed
    // here; every buffer is as long as it says.
    unsafe {
        let all = CreateToolhelp32Snapshot(2, 0);
        if all.is_null() || all as isize == -1 {
            return;
        }
        let mut e: Entry = std::mem::zeroed();
        e.size = size_of::<Entry>() as u32;
        let mut more = Process32FirstW(all, &raw mut e);
        while more != 0 {
            // (To end it, wait for it and ask its name.)
            let p = if e.id == std::process::id() { std::ptr::null_mut() } else { OpenProcess(0x10_1001, 0, e.id) };
            if !p.is_null() {
                let (mut name, mut len) = ([0u16; 1024], 1024);
                if QueryFullProcessImageNameW(p, 0, name.as_mut_ptr(), &raw mut len) != 0
                    && String::from_utf16_lossy(&name[..len as usize]).eq_ignore_ascii_case(&me.to_string_lossy())
                    && TerminateProcess(p, 0) != 0
                {
                    WaitForSingleObject(p, 5000);
                }
                CloseHandle(p);
            }
            more = Process32NextW(all, &raw mut e);
        }
        CloseHandle(all);
    }
}

/// End this person's running Lantern Audio, or it would keep its devices.
#[cfg(not(windows))]
fn close_running() {
    let uid = |p: &Path| std::fs::metadata(p).map(|m| crate::unix::fs::MetadataExt::uid(&m)).ok();
    let (me, mine) = (std::process::id(), uid(Path::new("/proc/self")));
    let running = || -> Vec<u32> {
        let Ok(all) = std::fs::read_dir("/proc") else { return Vec::new() };
        all.flatten()
            .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
            .filter(|p| *p != me)
            .filter(|p| {
                let d = PathBuf::from(format!("/proc/{p}"));
                uid(&d) == mine && std::fs::read_link(d.join("exe")).is_ok_and(|x| is_lantern(&crate::autostart::undeleted(x)))
            })
            .collect()
    };
    let there = running();
    if there.is_empty() {
        return;
    }
    let ids: Vec<String> = there.iter().map(u32::to_string).collect();
    let _ = Command::new("kill").args(&ids).status();
    let from = Instant::now();
    while !running().is_empty() && from.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The changes that give the default output and mic back, for what's kept
/// in sound.json. (None for one the person has picked themselves since.)
fn defaults(g: &sg::Graph, saved: &sg::SoundSaved) -> Vec<Change> {
    let ours = |now: &Option<String>| now.as_ref().is_some_and(|n| n.starts_with(crate::pw_config::PREFIX));
    let mut out = Vec::new();
    if ours(&g.configured_default) {
        out.push(Change::Default(saved.previous_default.clone().or_else(|| saved.usual_output.clone())));
    }
    if ours(&g.configured_mic) {
        out.push(Change::DefaultMic(saved.previous_mic.clone()));
    }
    out
}

/// Whether the mic is muted in Lantern's mixer for anyone else (or Main Out,
/// which takes it along). That mute goes away with Lantern's own mics.
fn muted_in_mixer(m: &sg::Mixer) -> bool {
    let quiet = |i: usize, which: usize| m.quiet.get(i).is_some_and(|q| q.as_bytes().get(which) == Some(&b'1'));
    m.stream_muted.get(1) == Some(&true) || (0..3).any(|w| quiet(1, w)) || quiet(0, 0) || quiet(0, 2)
}

/// One person's own part.
fn mine() -> Result<(), String> {
    close_running();
    let _ = crate::autostart::set(false);
    let file = crate::pw_config::config_path().ok_or("there's no settings folder")?;
    if !file.exists() {
        return Ok(());
    }
    let session = std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| Path::new(&d).is_dir());
    let mut tools = sg::Real::default();
    if let Some(path) = sg::sound_path().filter(|p| p.exists()) {
        let mut saved = sg::load(&path);
        // (Not logged in: their default goes to another output by itself once
        // Lantern's is gone. What it was stays written down.)
        let mut back = session;
        if session && let Ok(text) = tools.dump() {
            for c in defaults(&sg::parse(&text), &saved) {
                if let Err(e) = tools.apply(&c) {
                    log::warn!("{}: {e}", c.kind());
                    back = false;
                }
            }
            // Muted only in the mixer: the mic itself takes that over.
            if !saved.mic_muted && muted_in_mixer(&saved.mixer) {
                for c in sg::plan_mic_mute(&sg::parse(&text), true, false) {
                    match tools.apply(&c) {
                        Ok(_) => saved.mic_muted = true,
                        Err(e) => log::warn!("{}: {e}", c.kind()),
                    }
                }
                if saved.mic_muted {
                    let _ = sg::store(&path, &saved);
                }
            }
            // (WirePlumber writes its choice down a moment later.)
            std::thread::sleep(Duration::from_millis(1500));
        } else {
            back = false;
        }
        // (Written down as put back only if it was.)
        if back {
            (saved.default_outputs, saved.default_mic, saved.outputs_wait) = (false, false, false);
            let _ = sg::store(&path, &saved);
        }
    }
    // (Never unmuted by itself: that would put a mic live.)
    if let Some(saved) = sg::sound_path().filter(|p| p.exists()).map(|p| sg::load(&p)) {
        if saved.mic_muted {
            println!("Your mic is still muted, the way you left it. You can unmute it in your computer's sound settings.");
        } else if muted_in_mixer(&saved.mixer) {
            println!("Your mic was muted in Lantern's mixer. That mute ends now, so other programs can hear your mic.");
        }
    }
    crate::app_settings::ask_about_sound_again();
    crate::pw_config::remove_at(&file).map_err(|e| e.to_string())?;
    // (Everything is put back by now; without the restart it's heard at the
    // next login.)
    if session && let Err(e) = tools.restart() {
        log::warn!("restarting the sound: {e}");
        println!("Log out and in again to finish.");
    }
    Ok(())
}

pub fn run(who: Option<&str>) -> i32 {
    if who == Some("everyone") {
        everyone();
        return 0;
    }
    match mine() {
        Ok(()) => {
            println!("Your computer's sound is as it was before Lantern Audio.");
            0
        }
        Err(e) => {
            eprintln!("Lantern Audio couldn't put your sound back: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_with_a_home_are_visited() {
        let p = people("root:x:0:0:root:/root:/bin/bash\nann:x:1000:1000:Ann,,,:/home/ann:/bin/bash\n-x:x:1001:1001::/home/x:/bin/sh\nnobody:x:65534:65534::/nonexistent:/usr/sbin/nologin\nbob:x:1002:1002::/data/bob:/bin/zsh\nbroken\nslash:x:1003:1003::/:/bin/sh\n");
        assert_eq!(p, [("ann".into(), 1000, "/home/ann".into()), ("bob".into(), 1002, PathBuf::from("/data/bob"))]);
    }

    #[test]
    fn someone_with_an_appimage_keeps_their_sound() {
        let home = std::env::temp_dir().join(format!("lantern-another-{}", std::process::id()));
        let entry = home.join(LOGIN_FILE);
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        let (me, image) = (home.join("lantern-audio"), home.join("Lantern Audio.AppImage"));
        std::fs::write(&me, "").unwrap();
        std::fs::write(&image, "").unwrap();
        // (A number nobody has: no process is theirs.)
        let another = || uses_another(&me, 4_000_000_000, &home);
        assert!(!another(), "no entry");
        std::fs::write(&entry, crate::autostart::entry(&me).unwrap()).unwrap();
        assert!(!another(), "the installed one");
        std::fs::write(&entry, crate::autostart::entry(&image).unwrap()).unwrap();
        assert!(another());
        std::fs::remove_file(&image).unwrap();
        assert!(!another(), "an AppImage that's gone");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_mute_made_in_the_mixer_is_noticed() {
        let mut m = sg::Mixer::default();
        assert!(!muted_in_mixer(&m));
        m.stream_muted[1] = true;
        assert!(muted_in_mixer(&m));
        for (i, q, yes) in [(1, "0010", true), (1, "0001", false), (0, "0010", true), (0, "0100", false), (2, "1000", false)] {
            let mut m = sg::Mixer::default();
            m.quiet[i] = q.into();
            assert_eq!(muted_in_mixer(&m), yes, "{i} {q}");
        }
    }

    #[test]
    fn the_defaults_go_back_unless_the_person_changed_them() {
        let saved = sg::SoundSaved { previous_default: Some("alsa_output.headset".into()), ..Default::default() };
        let mut g = sg::Graph { configured_default: Some("lantern_audio.channel.system".into()), ..Default::default() };
        assert_eq!(defaults(&g, &saved), [Change::Default(Some("alsa_output.headset".into()))]);
        g.configured_default = Some("alsa_output.speakers".into());
        assert_eq!(defaults(&g, &saved), []);
        g.configured_mic = Some("lantern_audio.mic.voicechat".into());
        assert_eq!(defaults(&g, &saved), [Change::DefaultMic(None)]);
    }
}
