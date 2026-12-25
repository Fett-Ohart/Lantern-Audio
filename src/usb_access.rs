// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The one-click "Allow Lantern Audio to use your Beacn gear" button
//! (stage 8).
//!
//! Linux keeps USB devices locked to apps until a rule says otherwise.
//! Distro packages install our rule themselves; the AppImage can't, so the
//! app offers a button. It asks for the person's password through the
//! desktop's normal prompt (polkit, via `pkexec`) and writes one fixed file,
//! `/etc/udev/rules.d/70-lantern-audio-beacn.rules`, with the same content
//! as `packaging/udev/70-lantern-audio-beacn.rules`: Beacn's USB vendor id
//! only, built into the app. Nothing the person types or that comes from a
//! device ever reaches the command run as admin. Settings can remove it again.
//!
//! On SteamOS the Desktop Mode user has no password by default, so the
//! prompt can't work; the app then explains how to set one in System
//! Settings, with no terminal.
//!
//! In the self-test the commands go to a pretend admin and a pretend root
//! folder, never to the real system.

use std::path::{Path, PathBuf};

/// The rule, exactly as shipped in `packaging/udev`.
pub const RULE: &str = include_str!("../packaging/udev/70-lantern-audio-beacn.rules");
/// Where the button puts it.
pub const RULE_PATH: &str = "etc/udev/rules.d/70-lantern-audio-beacn.rules";
/// Where distro packages put it.
pub const PACKAGE_RULE_PATHS: [&str; 2] = ["usr/lib/udev/rules.d/70-lantern-audio-beacn.rules", "lib/udev/rules.d/70-lantern-audio-beacn.rules"];
/// Beacn's USB vendor id, as udev writes it.
pub const VENDOR: &str = "33ae";

/// Is the rule in place, and who put it there?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installed {
    /// Nothing found: the button is offered when a device can't be opened.
    No,
    /// The button put it in /etc (Settings can remove it).
    ByUs,
    /// A distro package put it in place (removed with the package).
    ByPackage,
}

impl Installed {
    pub fn as_str(self) -> &'static str {
        match self {
            Installed::No => "no",
            Installed::ByUs => "app",
            Installed::ByPackage => "package",
        }
    }
}

/// Look under `root` ("/" normally) for the rule.
pub fn installed(root: &Path) -> Installed {
    if PACKAGE_RULE_PATHS.iter().any(|p| root.join(p).is_file()) {
        return Installed::ByPackage;
    }
    if root.join(RULE_PATH).is_file() {
        return Installed::ByUs;
    }
    Installed::No
}

/// The script run as admin to add the rule. Fixed text: it holds the rule
/// itself and nothing from outside. `root` is "/" for real; the self-test
/// passes a pretend folder.
pub fn install_script(root: &Path) -> String {
    let file = root.join(RULE_PATH);
    let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
    format!(
        "set -e\numask 022\nmkdir -p '{dir}'\ncat > '{file}' <<'LANTERN_RULE_END'\n{rule}LANTERN_RULE_END\n{reload}",
        dir = dir.display(),
        file = file.display(),
        rule = RULE,
        reload = reload_lines(root),
    )
}

/// The script run as admin to take the rule out again.
pub fn remove_script(root: &Path) -> String {
    format!("set -e\nrm -f '{}'\n{}", root.join(RULE_PATH).display(), reload_lines(root))
}

fn reload_lines(root: &Path) -> String {
    if root == Path::new("/") {
        // Reload the rules and apply them to Beacn gear that's already
        // plugged in. A failed trigger isn't fatal: replugging also works.
        format!(
            "udevadm control --reload-rules || true\nudevadm trigger --subsystem-match=usb --attr-match=idVendor={VENDOR} || true\n"
        )
    } else {
        String::new()
    }
}

/// How asking for the password went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The person closed the password box.
    Cancelled,
    /// The password was wrong, the person isn't allowed, or the prompt
    /// couldn't start (on SteamOS: no password set yet).
    NotAllowed,
    /// No `pkexec` on this system.
    NoPrompt,
    /// The script ran but failed.
    Failed,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Done => "done",
            Outcome::Cancelled => "cancelled",
            Outcome::NotAllowed => "notallowed",
            Outcome::NoPrompt => "noprompt",
            Outcome::Failed => "failed",
        }
    }
}

/// pkexec's exit codes: 126 when the person dismissed the prompt, 127 when
/// they weren't allowed or couldn't be asked.
pub fn outcome_of(code: Option<i32>) -> Outcome {
    match code {
        Some(0) => Outcome::Done,
        Some(126) => Outcome::Cancelled,
        Some(127) => Outcome::NotAllowed,
        _ => Outcome::Failed,
    }
}

/// Run `script` as admin through the desktop's password prompt.
pub fn run_as_admin(script: &str) -> Outcome {
    let Some(pkexec) = find_pkexec() else { return Outcome::NoPrompt };
    // A fixed shell and a fixed script; no environment is passed through
    // (pkexec clears it anyway).
    match std::process::Command::new(pkexec).arg("/bin/sh").arg("-c").arg(script).status() {
        Ok(st) => outcome_of(st.code()),
        Err(e) => {
            log::warn!("couldn't start the password prompt: {e}");
            Outcome::NoPrompt
        }
    }
}

fn find_pkexec() -> Option<PathBuf> {
    // Only the system's own copies, never one from the PATH a stranger
    // could have changed.
    ["/usr/bin/pkexec", "/bin/pkexec"].iter().map(PathBuf::from).find(|p| p.is_file())
}

/// The self-test's pretend admin: runs the script with the plain shell, as
/// the person, against a pretend root folder.
pub fn run_pretend(script: &str, answer: &str) -> Outcome {
    match answer {
        "cancel" => Outcome::Cancelled,
        "notallowed" => Outcome::NotAllowed,
        "noprompt" => Outcome::NoPrompt,
        _ => match std::process::Command::new("/bin/sh").arg("-c").arg(script).status() {
            Ok(st) => outcome_of(st.code()),
            Err(_) => Outcome::Failed,
        },
    }
}

/// True on SteamOS, where the Desktop Mode user has no password by default.
pub fn is_steamos(os_release: &str) -> bool {
    os_release.lines().any(|l| {
        let l = l.trim();
        l == "ID=steamos" || l == "ID=\"steamos\"" || (l.starts_with("ID_LIKE=") && l.contains("steamos"))
    })
}

/// What to tell the person after asking, in plain words.
pub fn message(outcome: Outcome, removing: bool, steamos: bool) -> String {
    match outcome {
        Outcome::Done if removing => "Removed. On systems that need it, Lantern Audio can't open your Beacn gear again until you allow it.".into(),
        Outcome::Done => "Done. Lantern Audio can now use your Beacn gear. If it doesn't show up by itself, unplug it and plug it back in.".into(),
        // SteamOS sets no password for you, so the box can open with
        // nothing to type in it, and many people then press Cancel.
        Outcome::Cancelled if steamos => "Nothing was changed. Press the button again when you're ready. If you haven't set a password on SteamOS yet, the box needs one: open System Settings, go to Users, pick your user and choose Change Password.".into(),
        Outcome::NotAllowed if steamos => "Nothing was changed. SteamOS doesn't set a password for you, and the password box needs one. Open System Settings, go to Users, pick your user and choose Change Password. Then press the button again.".into(),
        Outcome::Cancelled => "Nothing was changed. Press the button again when you're ready.".into(),
        Outcome::NotAllowed => "The password box couldn't open, your password wasn't accepted, or this user isn't allowed to make changes. Nothing was changed. You can try again, or ask the person who looks after this computer.".into(),
        Outcome::NoPrompt if removing => "This system has no password prompt for apps (polkit), so Lantern Audio can't remove the rule itself.".into(),
        Outcome::NoPrompt => "This system has no password prompt for apps (polkit), so Lantern Audio can't add the rule itself. Installing Lantern Audio from your system's app store or a package adds it instead.".into(),
        Outcome::Failed if removing => "Something went wrong while removing the rule, so it may still be there. Please try again, or send a bug report.".into(),
        Outcome::Failed => "Something went wrong while adding the rule, so nothing may have changed. Please try again, or send a bug report.".into(),
    }
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// "no", "app" (added with the button) or "package".
        #[qproperty(QString, installed)]
        /// True while the password box is up.
        #[qproperty(bool, asking)]
        /// The last outcome ("" before any), see `Outcome`.
        #[qproperty(QString, outcome)]
        /// What to tell the person about it.
        #[qproperty(QString, note)]
        #[qproperty(bool, steamos)]
        type UsbAccess = super::UsbAccessRust;

        /// Add the rule (asks for the password).
        #[qinvokable]
        fn allow(self: Pin<&mut UsbAccess>);

        /// Take the rule out again (asks for the password).
        #[qinvokable]
        fn remove(self: Pin<&mut UsbAccess>);

        /// Look again whether the rule is there.
        #[qinvokable]
        fn check(self: Pin<&mut UsbAccess>);

        /// The words a device shows when it can't be opened for lack of
        /// permission, so the window knows when to offer the button.
        #[qinvokable]
        fn permission_problem(self: &UsbAccess) -> QString;

        /// Self-test only: how the pretend password box answers next
        /// ("ok", "cancel", "notallowed", "noprompt") and whether to act as
        /// SteamOS.
        #[qinvokable]
        fn pretend(self: Pin<&mut UsbAccess>, answer: &QString, steamos: bool);

        /// Self-test only: the pretend root folder's rule file, or "".
        #[qinvokable]
        fn pretend_rule(self: &UsbAccess) -> QString;
    }

    impl cxx_qt::Threading for UsbAccess {}
}

use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

pub struct UsbAccessRust {
    installed: QString,
    asking: bool,
    outcome: QString,
    note: QString,
    steamos: bool,
    root: PathBuf,
    pretend: Option<String>,
}

fn selftest() -> bool {
    std::env::var_os("LANTERN_SELFTEST").is_some()
}

impl Default for UsbAccessRust {
    fn default() -> Self {
        let (root, pretend, steamos) = if selftest() {
            let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
            (base.join("pretend-root"), Some("ok".to_string()), false)
        } else {
            let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
            (PathBuf::from("/"), None, is_steamos(&os))
        };
        let inst = installed(&root);
        Self {
            installed: QString::from(inst.as_str()),
            asking: false,
            outcome: QString::default(),
            note: QString::default(),
            steamos,
            root,
            pretend,
        }
    }
}

impl qobject::UsbAccess {
    fn start(mut self: Pin<&mut Self>, removing: bool) {
        if *self.asking() {
            return;
        }
        let root = self.rust().root.clone();
        let script = if removing { remove_script(&root) } else { install_script(&root) };
        let pretend = self.rust().pretend.clone();
        let steamos = *self.steamos();
        self.as_mut().set_asking(true);
        self.as_mut().set_outcome(QString::default());
        self.as_mut().set_note(QString::default());
        let qt = self.qt_thread();
        let spawned = std::thread::Builder::new().name("lantern-usb-access".into()).spawn(move || {
            let outcome = match &pretend {
                Some(answer) => run_pretend(&script, answer),
                None => run_as_admin(&script),
            };
            let _ = qt.queue(move |mut me| {
                me.as_mut().set_asking(false);
                me.as_mut().set_outcome(QString::from(outcome.as_str()));
                me.as_mut().set_note(QString::from(&crate::lang::t(&message(outcome, removing, steamos))));
                me.as_mut().check();
            });
        });
        if let Err(e) = spawned {
            log::warn!("couldn't start asking for the password: {e}");
            self.as_mut().set_asking(false);
            self.as_mut().set_outcome(QString::from(Outcome::Failed.as_str()));
            self.as_mut().set_note(QString::from(&crate::lang::t(&message(Outcome::Failed, removing, steamos))));
        }
    }

    pub fn allow(self: Pin<&mut Self>) {
        self.start(false);
    }

    pub fn remove(self: Pin<&mut Self>) {
        // Only the copy the button added; a package's rule goes with the package.
        if installed(&self.rust().root) == Installed::ByUs {
            self.start(true);
        } else {
            // Taken away some other way since it was last looked at: show
            // what's there now rather than a button that does nothing.
            self.check();
        }
    }

    pub fn check(mut self: Pin<&mut Self>) {
        let now = installed(&self.rust().root);
        self.as_mut().set_installed(QString::from(now.as_str()));
    }

    pub fn permission_problem(&self) -> QString {
        QString::from(crate::usb_backend::PROBLEM_PERMISSION)
    }

    pub fn pretend(mut self: Pin<&mut Self>, answer: &QString, steamos: bool) {
        if !selftest() {
            return;
        }
        // SAFETY: UsbAccessRust is Unpin; only the Qt side needs a stable address.
        unsafe { self.as_mut().rust_mut().get_unchecked_mut() }.pretend = Some(answer.to_string());
        self.as_mut().set_steamos(steamos);
    }

    pub fn pretend_rule(&self) -> QString {
        if !selftest() {
            return QString::default();
        }
        QString::from(&std::fs::read_to_string(self.rust().root.join(RULE_PATH)).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-usb-access-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_rule_only_names_beacn_gear() {
        let lines: Vec<&str> = RULE.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).collect();
        assert_eq!(lines, vec![r#"SUBSYSTEM=="usb", ATTRS{idVendor}=="33ae", TAG+="uaccess""#]);
    }

    #[test]
    fn the_admin_script_is_fixed_and_holds_the_rule_word_for_word() {
        let s = install_script(Path::new("/"));
        assert!(s.contains(RULE));
        assert!(s.contains("'/etc/udev/rules.d/70-lantern-audio-beacn.rules'"));
        assert!(s.contains("udevadm trigger --subsystem-match=usb --attr-match=idVendor=33ae"));
        // The quoted heredoc stops the shell reading anything in the rule.
        assert!(s.contains("<<'LANTERN_RULE_END'"));
        assert!(!RULE.contains("LANTERN_RULE_END") && !RULE.contains('\''));
        let r = remove_script(Path::new("/"));
        assert!(r.starts_with("set -e\nrm -f '/etc/udev/rules.d/70-lantern-audio-beacn.rules'\n"));
    }

    #[test]
    fn adding_and_removing_the_rule_works_in_a_pretend_root() {
        let root = tmp("root");
        assert_eq!(installed(&root), Installed::No);
        assert_eq!(run_pretend(&install_script(&root), "ok"), Outcome::Done);
        assert_eq!(std::fs::read_to_string(root.join(RULE_PATH)).unwrap(), RULE);
        assert_eq!(installed(&root), Installed::ByUs);
        assert_eq!(run_pretend(&remove_script(&root), "ok"), Outcome::Done);
        assert_eq!(installed(&root), Installed::No);
        std::fs::create_dir_all(root.join("usr/lib/udev/rules.d")).unwrap();
        std::fs::write(root.join(PACKAGE_RULE_PATHS[0]), RULE).unwrap();
        assert_eq!(installed(&root), Installed::ByPackage);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_prompt_s_answers_become_plain_words() {
        assert_eq!(outcome_of(Some(0)), Outcome::Done);
        assert_eq!(outcome_of(Some(126)), Outcome::Cancelled);
        assert_eq!(outcome_of(Some(127)), Outcome::NotAllowed);
        assert_eq!(outcome_of(Some(1)), Outcome::Failed);
        assert_eq!(outcome_of(None), Outcome::Failed);
        assert!(message(Outcome::NotAllowed, false, true).contains("System Settings, go to Users"));
        assert!(!message(Outcome::NotAllowed, false, false).contains("SteamOS"));
        assert!(message(Outcome::Cancelled, false, false).starts_with("Nothing was changed"));
        // On SteamOS most people press Cancel at a box they can't fill.
        assert!(message(Outcome::Cancelled, false, true).contains("System Settings, go to Users"));
        assert!(!message(Outcome::Cancelled, false, false).contains("SteamOS"));
    }

    #[test]
    fn removing_gets_its_own_words() {
        for o in [Outcome::Done, Outcome::NoPrompt, Outcome::Failed] {
            let m = message(o, true, false);
            assert!(!m.contains("add"), "{o:?} while removing: {m}");
        }
        assert!(message(Outcome::NoPrompt, true, false).contains("can't remove the rule itself"));
        assert!(message(Outcome::Failed, true, false).contains("it may still be there"));
        assert!(message(Outcome::NoPrompt, false, false).contains("can't add the rule itself"));
        assert!(message(Outcome::Failed, false, false).contains("while adding the rule"));
    }

    #[test]
    fn steamos_is_spotted_from_os_release() {
        assert!(is_steamos("NAME=\"SteamOS\"\nID=steamos\nID_LIKE=arch\n"));
        assert!(!is_steamos("NAME=\"Linux Mint\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n"));
        assert!(!is_steamos("NAME=Arch\nID=arch\n"));
    }
}
