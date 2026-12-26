// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Files in Lantern Link: passing the window's presses to the core, and the
//! core's words to the window. The files themselves are all in
//! crates/lantern-link/src/files.rs. See docs/FILES.md.
//!
//! The same as the Lantern Link app's app/src/engine/files.rs, on this app's
//! own list of PCs: a repair in one belongs in the other too.

use super::*;
use lantern_link::files::{self, SaveTo, Side};
use std::collections::HashSet;

/// What this PC knows about files beyond the core.
#[derive(Default)]
pub(super) struct FilesHere {
    /// The usual place (None: this PC has no Downloads folder to speak of).
    usual: Option<PathBuf>,
    /// The folder the person picked for all files, or "" for the usual one.
    folder: String,
    /// The folder picked for just these files: from which PC, which files,
    /// where, and what `folder` was before.
    other: HashMap<LinkId, (u64, PathBuf, String)>,
    /// Files whose names the person asked to see though something is shown.
    seen: HashSet<(LinkId, u64)>,
}

impl FilesHere {
    pub(super) fn new(usual: Option<PathBuf>, folder: String, kept: Option<FilesKept>, link: &mut UdpLink) -> FilesHere {
        let kept = kept.unwrap_or_default();
        link.keep_files(kept.files);
        FilesHere { usual, folder, ..kept.here }
    }
}

/// Files on their way, from a Link that ends to the next one, which starts at
/// once (this PC got a new name, say).
#[derive(Default)]
pub struct FilesKept {
    files: files::Files,
    here: FilesHere,
}

/// One direction, as the window reads it. `batch` is text: it's larger than
/// the numbers in the window can hold.
fn side(s: Option<Side>) -> Value {
    s.map_or(Value::Null, |s| {
        json!({
            "state": s.state,
            "title": s.title,
            "detail": s.detail,
            "part": (s.part * 1000.0).floor() / 1000.0,
            "batch": s.batch.to_string(),
            // There's something to show in the file manager.
            "saved": s.state == "done" && s.file.is_some(),
        })
    })
}

/// A file or folder as the desktop names it: an address or a whole path.
fn path_of(t: &str) -> Option<PathBuf> {
    files::path_from_url(t).or_else(|| Some(PathBuf::from(t)).filter(|p| p.is_absolute()))
}

/// A folder in words, for a sentence.
fn in_words(folder: &Path) -> String {
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned());
    // A whole disk has no name of its own.
    let name = name.unwrap_or_else(|| folder.display().to_string());
    format!("the folder \"{name}\"")
}

const USUAL: &str = "the folder \"Lantern Link\" in your Downloads";

/// The folder for files, as it's saved: "" for the usual one, else its whole
/// path. `None` for anything that isn't a folder's address or path.
pub fn files_folder_from(picked: &str) -> Option<String> {
    match picked {
        "" => Some(String::new()),
        f => path_of(f).and_then(|p| p.to_str().map(String::from)),
    }
}

/// That folder in words, for the question.
pub fn files_where(folder: &str) -> String {
    match folder {
        "" => USUAL.into(),
        own => in_words(Path::new(own)),
    }
}

impl LiveState {
    /// Where files go when nothing else is picked for them.
    fn files_save_to(&self) -> Option<SaveTo> {
        let own = &self.files.folder;
        if own.is_empty() {
            return Some(SaveTo { folder: self.files.usual.clone()?, make: true });
        }
        Some(SaveTo { folder: own.into(), make: false })
    }

    /// Files from this PC, with no names in the words while this PC shows a
    /// screen, a window or a camera to anyone; and whether that's so.
    fn files_into(&self, id: LinkId) -> (Option<Side>, bool) {
        let side = self.link.files(id).1;
        let hide = self.video.shows() && side.as_ref().is_some_and(|s| !self.files.seen.contains(&(id, s.batch)));
        if !hide {
            return (side, false);
        }
        let plain = self.link.files_unnamed(id).1;
        let hidden = plain != side;
        (plain, hidden)
    }

    /// Something is shown anew: names are hidden anew.
    pub(super) fn files_hide_names(&mut self) {
        self.files.seen.clear();
    }

    pub(super) fn files_snapshot(&self, pc: &SavedPc) -> Value {
        let id = pc.id();
        let takes = self.link.peer_takes_files(id);
        let (into, hidden) = self.files_into(id);
        let folder = into.as_ref().and_then(|s| s.folder.clone());
        let picked = into
            .as_ref()
            .is_some_and(|s| self.files.other.get(&id).is_some_and(|o| o.0 == s.batch) && matches!(s.state, "going" | "done"));
        let mut into = side(into);
        if into.is_object() {
            // Its names aren't said, and Show would say them.
            into["hidden"] = json!(hidden);
            // The person picked a folder just now, which can be kept.
            into["picked"] = json!(picked);
            into["always"] = json!(picked && folder.as_deref().and_then(Path::to_str) == Some(self.files.folder.as_str()));
            into["where"] = json!(match folder {
                Some(f) if Some(&f) == self.files.usual.as_ref() => USUAL.into(),
                Some(_) if hidden => "the folder you picked".into(),
                Some(f) => in_words(&f),
                None => String::new(),
            });
        }
        json!({
            "can": takes == Some(true),
            // It's there, with a Lantern program from before files.
            "old": takes == Some(false),
            "out": side(self.link.files(id).0),
            "report": self.files_report(id),
            "into": into,
        })
    }

    /// For Report a problem (app_report.rs): how files stand, with no names.
    fn files_report(&self, id: LinkId) -> String {
        let (out, into) = self.link.files(id);
        let line = |what: &str, s: Option<Side>| s.map_or(String::new(), |s| format!("; files {what} it: {}, {:.0}% done", s.state, s.part * 100.0));
        line("to", out) + &line("from", into)
    }

    /// Offer files, as the desktop's addresses for them or as paths. "" when
    /// they're being looked at, else why not.
    fn files_send(&mut self, id: LinkId, list: &[String]) -> String {
        match list.iter().map(|t| path_of(t)).collect::<Option<Vec<_>>>() {
            Some(paths) => self.link.send_files(id, paths).err().unwrap_or_default(),
            None => "Only files on this PC can be sent. Save it here first.".into(),
        }
    }

    /// Save the files that `batch` asks about, in `folder` when one was
    /// picked for them ("" when not), or say no.
    fn files_answer(&mut self, id: LinkId, batch: &str, yes: bool, folder: &str) -> bool {
        let to = match folder {
            "" => self.files_save_to(),
            f => path_of(f).map(|folder| SaveTo { folder, make: false }),
        };
        let Ok(batch) = batch.parse() else { return false };
        if yes && to.is_none() {
            return false;
        }
        let picked = to.clone().filter(|_| !folder.is_empty());
        let done = self.link.answer_files(id, batch, to.filter(|_| yes));
        if done {
            self.files.other.remove(&id);
            if let Some(p) = picked {
                self.files.other.insert(id, (batch, p.folder, self.files.folder.clone()));
            }
        }
        done
    }

    /// Put files in the folder just picked from now on, or not after all.
    fn files_always(&mut self, id: LinkId, on: bool) -> bool {
        let now = self.files.folder.clone();
        let Some((_, folder, before)) = self.files.other.get_mut(&id) else { return false };
        // A folder whose name isn't text can't be kept.
        let Some(folder) = folder.to_str() else { return false };
        // Another one may have been picked for all meanwhile.
        if now != folder {
            *before = now;
        }
        self.files.folder = match on {
            true => folder,
            false if before == folder => "",
            false => before.as_str(),
        }
        .to_string();
        true
    }

    /// Say the names of these files, though something is being shown.
    fn files_reveal(&mut self, id: LinkId, batch: &str) -> bool {
        match self.link.files(id).1.filter(|s| s.batch.to_string() == batch) {
            Some(s) => {
                self.files.seen.insert((id, s.batch));
                true
            }
            None => false,
        }
    }
}

impl LinkLive {
    /// This Link ends and another starts at once: its files, to go on there.
    /// Its thread stops first, or it would tell the other PC that it knows of
    /// no files.
    pub fn files_for_the_next(&mut self) -> FilesKept {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.with(|s| {
            s.coming_back = true;
            FilesKept { files: s.link.take_files(), here: std::mem::take(&mut s.files) }
        })
    }

    /// Offer files to a paired PC, as the desktop's addresses for them or as
    /// paths. "" when they're being looked at, else why not.
    pub fn files_send(&self, id: &str, list: &[String]) -> String {
        self.with(|s| match Self::id_of(s, id) {
            Some(id) => s.files_send(id, list),
            None => "That PC isn't paired any more.".into(),
        })
    }

    /// Save the files that `batch` asks about (in `folder`, or "" for the
    /// usual place), or say no. False when that question isn't there.
    pub fn files_answer(&self, id: &str, batch: &str, yes: bool, folder: &str) -> bool {
        self.with(|s| Self::id_of(s, id).is_some_and(|id| s.files_answer(id, batch, yes, folder)))
    }

    /// Stop files from ("in") or to ("out") a paired PC, or put the last word
    /// about them away.
    pub fn files_stop(&self, id: &str, way: &str) -> bool {
        self.with(|s| {
            let Some(id) = Self::id_of(s, id).filter(|_| matches!(way, "in" | "out")) else { return false };
            s.link.stop_files(id, way == "out");
            true
        })
    }

    /// Open the folder the files from a paired PC were saved in. Not while
    /// Link is held: a disk may sleep, and sound waits for that.
    pub fn files_show(&self, id: &str) -> bool {
        let side = self.with(|s| Self::id_of(s, id).and_then(|id| s.link.files(id).1));
        side.is_some_and(|s| files::show_saved(&s))
    }

    /// Keep the folder just picked for all files from now on, or not after
    /// all.
    pub fn files_always(&self, id: &str, on: bool) -> bool {
        self.with(|s| Self::id_of(s, id).is_some_and(|id| s.files_always(id, on)))
    }

    pub fn files_reveal(&self, id: &str, batch: &str) -> bool {
        self.with(|s| Self::id_of(s, id).is_some_and(|id| s.files_reveal(id, batch)))
    }

    /// The folder for all files from other PCs, as `files_folder_from` gives
    /// it.
    pub fn set_files_folder(&self, folder: &str) {
        self.with(|s| s.files.folder = folder.to_string())
    }

    pub fn files_folder(&self) -> String {
        self.with(|s| s.files.folder.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Heard, Pc, fake, free_port, pair, wait, wait_up_to};
    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    struct Two {
        a: Pc,
        b: Pc,
        /// What each calls the other.
        a_id: String,
        b_id: String,
        b_key: [u8; KEY_LEN],
        dir: PathBuf,
    }
    impl Drop for Two {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn part(p: &Pc, way: &str) -> Value {
        p.live.snapshot()["pcs"][0]["files"][way].clone()
    }

    fn start(name: &str, dir: &Path, key: &[u8; KEY_LEN], me: u16, other: u16, files_kept: Option<FilesKept>) -> LinkLive {
        // (The folder stays with the PC, whatever it's called.)
        let to = if name == "Gaming PC" { name } else { "Stream PC" };
        let start = Start { video: crate::video::pretend(), files_to: Some(dir.join(to)), files_kept, ..Start::default() };
        let at = vec![SocketAddr::from(([127, 0, 0, 1], other))];
        let list = Some(dir.join(format!("{to}.json")));
        LinkLive::start_with(name, &format!("127.0.0.1:{me}"), NoiseLock::from_secret(key).unwrap(), at, list, fake(&Heard::default()), start).unwrap()
    }

    /// Two paired PCs that can show a pretend camera, a folder for each, and
    /// a file of `size` bytes.
    fn with_file(tag: &str, size: u32) -> (Two, String) {
        let dir = std::env::temp_dir().join(format!("lantern-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("own")).unwrap();
        let (pa, pb) = (free_port(), free_port());
        let key = || *NoiseLock::generate().unwrap().secret();
        let b_key = key();
        let a = Pc { live: start("Gaming PC", &dir, &key(), pa, pb, None), heard: Heard::default(), port: pa };
        let b = Pc { live: start("Stream PC", &dir, &b_key, pb, pa, None), heard: Heard::default(), port: pb };
        let (a_id, b_id) = pair(&a, &b);
        assert!(wait(|| a.live.snapshot()["pcs"][0]["files"]["can"] == true), "files are possible");
        let f = dir.join("a photo.jpg");
        std::fs::write(&f, (0..size).map(|i| (i ^ (i >> 9)) as u8).collect::<Vec<_>>()).unwrap();
        (Two { a, b, a_id, b_id, b_key, dir }, f.to_str().unwrap().to_string())
    }

    impl Two {
        /// Offer `f` and wait for the question there. Gives its batch.
        fn ask(&self, f: &str) -> String {
            assert_eq!(self.a.live.files_send(&self.b_id, &[f.to_string()]), "");
            assert!(wait(|| part(&self.b, "into")["state"] == "asking"));
            part(&self.b, "into")["batch"].as_str().unwrap().to_string()
        }
        fn done(&self) -> bool {
            wait_up_to(LONG, || part(&self.b, "into")["state"] == "done" && part(&self.a, "out")["state"] == "done")
        }
    }

    #[test]
    fn a_file_goes_over_once_the_other_pc_says_yes() {
        let (t, f) = with_file("yes", 5_000_000);
        let q = t.ask(&format!("file://{}", f.replace(' ', "%20")));
        assert_eq!(part(&t.b, "into")["title"], "Gaming PC wants to send you \"a photo.jpg\"");
        for other in ["1", "", "x"] {
            assert!(!t.b.live.files_answer(&t.a_id, other, true, ""), "another question's answer isn't this one's");
        }
        assert!(!t.dir.join("Stream PC").exists(), "nothing before the yes");
        assert!(t.b.live.files_answer(&t.a_id, &q, true, ""));
        assert!(t.done());
        assert_eq!((&part(&t.b, "into")["saved"], &part(&t.b, "into")["where"]), (&json!(true), &json!(USUAL)));
        assert_eq!(std::fs::read(t.dir.join("Stream PC/a photo.jpg")).unwrap(), std::fs::read(&f).unwrap());
        let report = t.b.live.snapshot()["pcs"][0]["files"]["report"].to_string();
        assert!(report.contains("files from it: done") && !report.contains("photo"), "{report}");
        assert!(!t.b.live.files_stop(&t.a_id, "both"));
        assert!(t.b.live.files_stop(&t.a_id, "in"), "OK puts it away");
        assert_eq!(part(&t.b, "into"), Value::Null);
    }

    #[test]
    fn closing_or_switching_off_leaves_nothing_half() {
        for off in [true, false] {
            let (mut t, f) = with_file(if off { "off" } else { "close" }, 60_000_000);
            let q = t.ask(&f);
            assert!(t.b.live.files_answer(&t.a_id, &q, true, ""));
            assert!(wait(|| part(&t.b, "into")["part"].as_f64().is_some_and(|p| p > 0.02)), "it starts");
            if off {
                t.b.live.set_way(&t.a_id, Way::Off).unwrap();
            } else {
                t.b = Pc { live: super::super::tests::one("Stream PC", None, "b.json").live, heard: Heard::default(), port: 0 };
            }
            assert!(wait(|| std::fs::read_dir(t.dir.join("Stream PC")).unwrap().next().is_none()), "nothing half is left");
            assert!(wait(|| part(&t.a, "out")["state"] == "failed"), "the sender knows");
        }
    }

    #[test]
    fn a_new_name_halfway_doesnt_stop_it() {
        let (mut t, f) = with_file("again", 20_000_000);
        let q = t.ask(&f);
        assert!(t.b.live.files_answer(&t.a_id, &q, true, ""));
        assert!(wait(|| part(&t.b, "into")["part"].as_f64().is_some_and(|p| p > 0.05)), "it starts");
        let kept = t.b.live.files_for_the_next();
        t.b.live = super::super::tests::one("Nobody", None, "x.json").live;
        t.b.live = start("Other name", &t.dir, &t.b_key, t.b.port, t.a.port, Some(kept));
        assert!(t.done(), "{} {}", part(&t.b, "into"), part(&t.a, "out"));
        assert_eq!(std::fs::read(t.dir.join("Stream PC/a photo.jpg")).unwrap(), std::fs::read(&f).unwrap());
    }

    #[test]
    fn a_picked_folder_is_used_once_or_kept() {
        let (t, f) = with_file("where", 1000);
        let own = t.dir.join("own").to_str().unwrap().to_string();
        assert!(!t.b.live.files_always(&t.a_id, true), "nothing was picked");
        let q = t.ask(&f);
        assert!(!t.b.live.files_answer(&t.a_id, &q, true, "somewhere"));
        assert!(t.b.live.files_answer(&t.a_id, &q, true, &format!("file://{own}")));
        assert!(t.done() && Path::new(&own).join("a photo.jpg").exists());
        let i = part(&t.b, "into");
        assert_eq!((&i["picked"], &i["always"], &i["where"]), (&json!(true), &json!(false), &json!("the folder \"own\"")));
        assert_eq!(t.b.live.files_folder(), "");
        // The switch keeps it, and gives it up again.
        for on in [true, false, true] {
            assert!(t.b.live.files_always(&t.a_id, on));
            assert_eq!(part(&t.b, "into")["always"], on);
            assert_eq!(t.b.live.files_folder(), if on { &own } else { "" });
        }
        // Off goes back to what was picked for all meanwhile.
        t.b.live.set_files_folder("/meanwhile");
        for (on, want) in [(true, own.as_str()), (false, "/meanwhile"), (true, &own)] {
            assert!(t.b.live.files_always(&t.a_id, on));
            assert_eq!(t.b.live.files_folder(), want);
        }
        // The next ones go there without asking where.
        let q = t.ask(&f);
        assert!(t.b.live.files_answer(&t.a_id, &q, true, ""));
        assert!(t.done() && Path::new(&own).join("a photo (2).jpg").exists());
        assert_eq!(part(&t.b, "into")["picked"], false);
    }

    #[test]
    fn names_are_hidden_while_something_is_shown() {
        let (t, f) = with_file("hidden", 1000);
        let secret = |p: &Pc| part(p, "into").to_string().contains("photo");
        let q = t.ask(&f);
        assert!(secret(&t.b));
        assert!(wait(|| t.b.live.video_things()["ready"] == true));
        let show = || assert_eq!(t.b.live.video_start(&t.a_id, "camera", "c1"), "");
        show();
        assert!(!secret(&t.b) && part(&t.b, "into")["hidden"] == true, "{}", part(&t.b, "into"));
        // Show is for exactly these files, until something is shown anew.
        assert!(!t.b.live.files_reveal(&t.a_id, "1") && !secret(&t.b));
        assert!(t.b.live.files_reveal(&t.a_id, &q) && secret(&t.b));
        show();
        assert!(!secret(&t.b));
        assert!(t.b.live.files_answer(&t.a_id, &q, true, ""));
        assert!(t.done() && !secret(&t.b));
        t.b.live.video_stop(&t.a_id);
        assert!(secret(&t.b));
    }

    #[test]
    fn only_files_on_this_pc_can_be_sent() {
        let (t, f) = with_file("no", 10);
        let send = |l: &[&str]| t.a.live.files_send(&t.b_id, &l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(send(&["https://example.com/a.jpg"]).contains("Save it here first"));
        assert!(send(&["a.jpg"]).contains("Save it here first"));
        assert!(send(&[]).contains("Pick at least one"));
        // A folder is said a moment later, once it was looked at.
        assert_eq!(send(&[Path::new(&f).parent().unwrap().to_str().unwrap()]), "");
        assert!(wait(|| part(&t.a, "out")["title"].as_str().is_some_and(|t| t.contains(".zip"))));
        assert_ne!(t.a.live.files_send("00", &[f]), "", "a PC it doesn't know");
    }

    #[test]
    fn the_saved_folder_is_a_whole_path() {
        for (given, want) in [("", Some("")), ("/a/b c", Some("/a/b c")), ("file:///a/b%20c", Some("/a/b c")), ("b", None), ("https://x.y/z", None)] {
            assert_eq!(files_folder_from(given).as_deref(), want, "{given}");
        }
        assert_eq!((files_where(""), files_where("/a/Trip")), (USUAL.to_string(), "the folder \"Trip\"".to_string()));
    }
}
