// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Unpacking for the firmware updater.
//!
//! Two kinds of download are opened here, both read with our own code:
//!
//! - an Apple installer package (`.pkg`, a "xar" archive): its table of
//!   contents is zlib-packed XML, and the part we want (`BEACN.pkg/Payload`)
//!   is a gzip-packed "cpio" archive (the old portable "odc" kind);
//! - the update helper kit, which we pack ourselves the same way (gzip-packed
//!   cpio), so one reader serves both.
//!
//! Only the files under one chosen folder are written out (for Beacn's
//! package, `Applications/BEACN.app`); everything else is read past and
//! dropped. Every name is checked before anything is written: no absolute
//! paths, no `..`, no links that point outside the folder, nothing that
//! makes a file run as another user. The total size and file count are
//! capped so a broken or hostile download can't fill the disk.
//!
//! Nothing here looks inside Beacn's program; it only copies files out of
//! the installer the way the Mac's own installer would.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};

/// What can go wrong while unpacking.
#[derive(Debug, PartialEq)]
pub enum UnpackError {
    /// The file isn't what it should be (wrong kind, damaged, or a name
    /// that tries to escape the folder).
    NotExpected(String),
    /// More than [`Limits`] allows.
    TooBig,
    /// The wanted folder wasn't in the download.
    Missing(String),
    /// Reading or writing failed (disk full, permissions).
    Io(String),
    /// Stopped on request.
    Cancelled,
}

impl From<io::Error> for UnpackError {
    fn from(e: io::Error) -> Self {
        // A file that ends early or doesn't decompress is a damaged
        // download, not a problem writing to the disk.
        match e.kind() {
            io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof => {
                UnpackError::NotExpected(format!("damaged: {e}"))
            }
            _ => UnpackError::Io(e.to_string()),
        }
    }
}

impl std::fmt::Display for UnpackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UnpackError::NotExpected(why) => write!(f, "unexpected file: {why}"),
            UnpackError::TooBig => write!(f, "too big"),
            UnpackError::Missing(what) => write!(f, "{what} wasn't in the download"),
            UnpackError::Io(e) => write!(f, "{e}"),
            UnpackError::Cancelled => write!(f, "cancelled"),
        }
    }
}

/// Caps on what one unpack may write.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_bytes: u64,
    pub max_files: usize,
    /// Links that start with "/" are kept. Only for our own helper kit,
    /// whose checksum is built in: Darling's guest system has links such as
    /// dev -> /Volumes/SystemRoot/dev that only mean something inside
    /// Darling. Nothing is ever written through a link either way.
    pub guest_links: bool,
}

impl Limits {
    /// Beacn's app is about 92 MB in a few dozen files today.
    pub const BEACN_APP: Limits = Limits { max_bytes: 512 << 20, max_files: 5_000, guest_links: false };
    /// The helper kit.
    pub const KIT: Limits = Limits { max_bytes: 2 << 30, max_files: 200_000, guest_links: true };
}

// ---------------------------------------------------------------- xar ------

const XAR_MAGIC: u32 = 0x7861_7221; // "xar!"

/// Where one file's bytes sit in a xar archive.
#[derive(Clone, Debug, PartialEq)]
pub struct XarEntry {
    pub path: String,
    /// Offset from the start of the heap.
    pub offset: u64,
    /// Bytes stored in the archive.
    pub length: u64,
    /// Bytes once unpacked.
    pub size: u64,
    /// "application/octet-stream" (stored as is) or "application/x-gzip"
    /// (zlib).
    pub encoding: String,
}

/// The xar header and table of contents.
#[derive(Debug)]
pub struct Xar {
    pub heap_start: u64,
    pub files: Vec<XarEntry>,
}

/// Read a xar archive's table of contents.
pub fn read_xar<R: Read + Seek>(r: &mut R) -> Result<Xar, UnpackError> {
    let mut h = [0u8; 28];
    r.seek(SeekFrom::Start(0))?;
    r.read_exact(&mut h).map_err(|_| UnpackError::NotExpected("too short to be an installer".into()))?;
    let magic = u32::from_be_bytes(h[0..4].try_into().unwrap());
    if magic != XAR_MAGIC {
        return Err(UnpackError::NotExpected("not an installer package".into()));
    }
    let header_size = u16::from_be_bytes(h[4..6].try_into().unwrap()) as u64;
    let toc_packed = u64::from_be_bytes(h[8..16].try_into().unwrap());
    let toc_size = u64::from_be_bytes(h[16..24].try_into().unwrap());
    if header_size < 28 || toc_packed == 0 || toc_packed > 16 << 20 || toc_size > 64 << 20 {
        return Err(UnpackError::NotExpected("installer header out of range".into()));
    }
    r.seek(SeekFrom::Start(header_size))?;
    let mut packed = vec![0u8; toc_packed as usize];
    r.read_exact(&mut packed).map_err(|_| UnpackError::NotExpected("installer cut short".into()))?;
    let mut xml = String::new();
    flate2::read::ZlibDecoder::new(&packed[..])
        .take(toc_size + 1)
        .read_to_string(&mut xml)
        .map_err(|_| UnpackError::NotExpected("installer contents list is damaged".into()))?;
    if xml.len() as u64 != toc_size {
        return Err(UnpackError::NotExpected("installer contents list is the wrong size".into()));
    }
    Ok(Xar { heap_start: header_size + toc_packed, files: parse_toc(&xml)? })
}

/// Pull the file entries out of the table of contents. Only what's needed
/// is read: each `<file>`'s `<name>` and its own `<data>` block. Extended
/// attribute blocks (`<ea>`) have offsets of their own and are skipped.
fn parse_toc(xml: &str) -> Result<Vec<XarEntry>, UnpackError> {
    #[derive(Default)]
    struct Frame {
        name: String,
        offset: Option<u64>,
        length: Option<u64>,
        size: Option<u64>,
        encoding: Option<String>,
        /// Entries found inside this one (a folder), named relative to it.
        /// A folder's own name may come after its contents, so paths are
        /// finished only when the folder closes.
        inner: Vec<XarEntry>,
    }
    let bad = || UnpackError::NotExpected("installer contents list is damaged".into());
    let mut out = Vec::new();
    let mut files: Vec<Frame> = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        let text = &rest[..lt];
        rest = &rest[lt + 1..];
        let gt = rest.find('>').ok_or_else(bad)?;
        let tag = &rest[..gt];
        rest = &rest[gt + 1..];
        // The text before this tag belongs to the innermost open element.
        if let (Some(f), Some(open)) = (files.last_mut(), tags.last()) {
            let parent = tags.len().checked_sub(2).map(|i| tags[i].as_str());
            let text = unescape(text.trim());
            match (open.as_str(), parent) {
                ("name", Some("file")) => f.name = text,
                ("offset", Some("data")) if in_own_data(&tags) => f.offset = text.parse().ok(),
                ("length", Some("data")) if in_own_data(&tags) => f.length = text.parse().ok(),
                ("size", Some("data")) if in_own_data(&tags) => f.size = text.parse().ok(),
                _ => {}
            }
        }
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim();
            if tags.pop().as_deref() != Some(name) {
                return Err(bad());
            }
            if name == "file" {
                let f = files.pop().ok_or_else(bad)?;
                if f.name.is_empty() || f.name.contains('/') {
                    return Err(bad());
                }
                let mut done = Vec::new();
                if let (Some(offset), Some(length)) = (f.offset, f.length) {
                    done.push(XarEntry {
                        path: f.name.clone(),
                        offset,
                        length,
                        size: f.size.unwrap_or(length),
                        encoding: f.encoding.unwrap_or_else(|| "application/octet-stream".into()),
                    });
                }
                for mut e in f.inner {
                    e.path = format!("{}/{}", f.name, e.path);
                    done.push(e);
                }
                match files.last_mut() {
                    Some(parent) => parent.inner.extend(done),
                    None => out.extend(done),
                }
            }
            continue;
        }
        let self_closing = tag.ends_with('/');
        let body = tag.trim_end_matches('/');
        let name = body.split_whitespace().next().unwrap_or("").to_string();
        if name == "encoding" && in_own_data_after_push(&tags) {
            if let Some(f) = files.last_mut() {
                f.encoding = attr(body, "style");
            }
        }
        if !self_closing {
            if name == "file" {
                files.push(Frame::default());
            }
            tags.push(name);
        }
        if tags.len() > 64 {
            return Err(bad());
        }
    }
    if !tags.is_empty() {
        return Err(bad());
    }
    Ok(out)
}

/// True when the innermost `<data>` (the one holding the current element)
/// sits directly in a `<file>`, not in an `<ea>`.
fn in_own_data(tags: &[String]) -> bool {
    tags.len() >= 3 && tags[tags.len() - 2] == "data" && tags[tags.len() - 3] == "file"
}

fn in_own_data_after_push(tags: &[String]) -> bool {
    tags.len() >= 2 && tags[tags.len() - 1] == "data" && tags[tags.len() - 2] == "file"
}

fn attr(tag: &str, key: &str) -> Option<String> {
    let at = tag.find(&format!("{key}=\""))? + key.len() + 2;
    let end = tag[at..].find('"')? + at;
    Some(unescape(&tag[at..end]))
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// A reader over one stored file in the archive, unpacked if it was
/// zlib-packed.
pub fn open_xar_file<'a, R: Read + Seek + 'a>(r: &'a mut R, xar: &Xar, e: &XarEntry) -> Result<Box<dyn Read + 'a>, UnpackError> {
    r.seek(SeekFrom::Start(xar.heap_start + e.offset))?;
    let raw = r.take(e.length);
    match e.encoding.as_str() {
        "application/octet-stream" => Ok(Box::new(raw)),
        "application/x-gzip" => Ok(Box::new(flate2::read::ZlibDecoder::new(raw))),
        other => Err(UnpackError::NotExpected(format!("installer uses an unknown packing ({other})"))),
    }
}

// --------------------------------------------------------------- cpio ------

const S_IFMT: u32 = 0o170000;
const S_IFDIR: u32 = 0o040000;
const S_IFREG: u32 = 0o100000;
const S_IFLNK: u32 = 0o120000;

/// One header of an "odc" cpio archive.
struct OdcHeader {
    mode: u32,
    name: String,
    size: u64,
}

fn octal(field: &[u8]) -> Result<u64, UnpackError> {
    let s = std::str::from_utf8(field).map_err(|_| UnpackError::NotExpected("damaged archive header".into()))?;
    u64::from_str_radix(s, 8).map_err(|_| UnpackError::NotExpected("damaged archive header".into()))
}

fn read_odc_header<R: Read>(r: &mut R) -> Result<OdcHeader, UnpackError> {
    let mut h = [0u8; 76];
    r.read_exact(&mut h).map_err(|_| UnpackError::NotExpected("archive cut short".into()))?;
    if &h[0..6] != b"070707" {
        return Err(UnpackError::NotExpected("not the expected archive kind".into()));
    }
    let mode = octal(&h[18..24])? as u32;
    let namesize = octal(&h[59..65])? as usize;
    let size = octal(&h[65..76])?;
    if namesize == 0 || namesize > 4096 {
        return Err(UnpackError::NotExpected("archive name out of range".into()));
    }
    let mut name = vec![0u8; namesize];
    r.read_exact(&mut name).map_err(|_| UnpackError::NotExpected("archive cut short".into()))?;
    if name.pop() != Some(0) || name.contains(&0) {
        return Err(UnpackError::NotExpected("damaged archive name".into()));
    }
    let name = String::from_utf8(name).map_err(|_| UnpackError::NotExpected("archive name isn't text".into()))?;
    Ok(OdcHeader { mode, name, size })
}

/// Turn an archive name into a safe path under `keep` (for example
/// "Applications/BEACN.app"), or None when it's outside `keep`.
/// The kept folder's own last name stays, so "./Applications/BEACN.app/x"
/// becomes "BEACN.app/x".
pub fn relative_under(name: &str, keep: &str) -> Result<Option<PathBuf>, UnpackError> {
    let mut parts = Vec::new();
    for c in Path::new(name).components() {
        match c {
            Component::CurDir => {}
            Component::Normal(p) => parts.push(p.to_owned()),
            _ => return Err(UnpackError::NotExpected(format!("unsafe name in archive: {name}"))),
        }
    }
    let keep_parts: Vec<_> = Path::new(keep).components().map(|c| c.as_os_str().to_owned()).collect();
    if keep_parts.is_empty() || parts.len() < keep_parts.len() || parts[..keep_parts.len()] != keep_parts[..] {
        return Ok(None);
    }
    let mut out = PathBuf::new();
    for p in &parts[keep_parts.len() - 1..] {
        out.push(p);
    }
    Ok(Some(out))
}

/// Does a link at `at` (relative to the output folder) pointing to `target`
/// stay inside the kept folder?
fn link_stays_inside(at: &Path, target: &str) -> bool {
    if target.is_empty() || target.starts_with('/') || target.contains('\0') {
        return false;
    }
    // Depth below the kept folder's own name (its first component).
    let mut depth: i64 = at.parent().map(|p| p.components().count() as i64 - 1).unwrap_or(-1);
    if depth < 0 {
        return false;
    }
    for c in Path::new(target).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            Component::Normal(_) => depth += 1,
            _ => return false,
        }
    }
    true
}

/// Read a gzip-packed cpio archive and write out what's under `keep` into
/// `dest`. `cancelled` is checked as it goes. Returns the bytes written.
pub fn extract_cpio_gz<R: Read>(packed: R, keep: &str, dest: &Path, limits: Limits, cancelled: &dyn Fn() -> bool) -> Result<u64, UnpackError> {
    let mut r = io::BufReader::with_capacity(1 << 20, flate2::read::MultiGzDecoder::new(packed));
    let mut written = 0u64;
    let mut files = 0usize;
    let mut found = false;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancelled() {
            return Err(UnpackError::Cancelled);
        }
        let h = read_odc_header(&mut r)?;
        if h.name == "TRAILER!!!" {
            break;
        }
        let rel = relative_under(&h.name, keep)?;
        let kind = h.mode & S_IFMT;
        let Some(rel) = rel else {
            let mut left = h.size;
            while left > 0 {
                if cancelled() {
                    return Err(UnpackError::Cancelled);
                }
                let want = left.min(buf.len() as u64) as usize;
                let n = r.read(&mut buf[..want])?;
                if n == 0 {
                    return Err(UnpackError::NotExpected("archive cut short".into()));
                }
                left -= n as u64;
            }
            continue;
        };
        found = true;
        files += 1;
        if files > limits.max_files {
            return Err(UnpackError::TooBig);
        }
        let out = dest.join(&rel);
        // Before anything is made or changed on the way there.
        refuse_links_on_the_way(dest, &rel)?;
        match kind {
            S_IFDIR => {
                fs::create_dir_all(&out)?;
                fs::set_permissions(&out, fs::Permissions::from_mode(0o755))?;
            }
            S_IFREG => {
                written += h.size;
                if written > limits.max_bytes {
                    return Err(UnpackError::TooBig);
                }
                if let Some(p) = out.parent() {
                    fs::create_dir_all(p)?;
                }
                refuse_twice(&out)?;
                let mut f = fs::File::create(&out)?;
                let mut left = h.size;
                while left > 0 {
                    let want = left.min(buf.len() as u64) as usize;
                    let n = r.read(&mut buf[..want])?;
                    if n == 0 {
                        return Err(UnpackError::NotExpected("archive cut short".into()));
                    }
                    io::Write::write_all(&mut f, &buf[..n])?;
                    left -= n as u64;
                    if cancelled() {
                        return Err(UnpackError::Cancelled);
                    }
                }
                // Keep "can run", drop everything else (no set-user bits).
                let mode = if h.mode & 0o111 != 0 { 0o755 } else { 0o644 };
                fs::set_permissions(&out, fs::Permissions::from_mode(mode))?;
            }
            S_IFLNK => {
                if h.size > 4096 {
                    return Err(UnpackError::NotExpected("archive link out of range".into()));
                }
                let mut t = vec![0u8; h.size as usize];
                r.read_exact(&mut t).map_err(|_| UnpackError::NotExpected("archive cut short".into()))?;
                let t = String::from_utf8(t).map_err(|_| UnpackError::NotExpected("archive link isn't text".into()))?;
                if !link_stays_inside(&rel, &t) && !(limits.guest_links && t.starts_with('/') && !t.contains("/../") && !t.ends_with("/..")) {
                    return Err(UnpackError::NotExpected(format!("archive link points outside: {}", h.name)));
                }
                if let Some(p) = out.parent() {
                    fs::create_dir_all(p)?;
                }
                refuse_twice(&out)?;
                symlink(&t, &out)?;
            }
            _ => return Err(UnpackError::NotExpected(format!("unusual entry in archive: {}", h.name))),
        }
    }
    // What's left is padding, and then the packing's own check that nothing
    // was damaged, which only counts once it's read to the end.
    let mut padding = 0;
    loop {
        if cancelled() {
            return Err(UnpackError::Cancelled);
        }
        match r.read(&mut buf)? {
            0 => break,
            n => padding += n,
        }
        if padding > 1 << 20 {
            return Err(UnpackError::NotExpected("too much after the end of the archive".into()));
        }
    }
    if !found {
        return Err(UnpackError::Missing(keep.to_string()));
    }
    Ok(written)
}

/// Make sure nothing on the way to `rel` (inside `dest`) is a link, so a link
/// written earlier can't send a later folder or file somewhere else. What
/// isn't there yet can't be one.
fn refuse_links_on_the_way(dest: &Path, rel: &Path) -> Result<(), UnpackError> {
    let mut at = dest.to_path_buf();
    let mut parts = rel.components().peekable();
    while let Some(c) = parts.next() {
        at.push(c);
        match fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => {
                let last = parts.peek().is_none();
                return Err(UnpackError::NotExpected(if last { "archive names the same file twice" } else { "archive writes through a link" }.into()));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Make sure `out` itself doesn't exist yet.
fn refuse_twice(out: &Path) -> Result<(), UnpackError> {
    if fs::symlink_metadata(out).is_ok() {
        return Err(UnpackError::NotExpected("archive names the same file twice".into()));
    }
    Ok(())
}

/// Open Beacn's installer package at `pkg` and write `BEACN.app` into
/// `dest`. `progress` gets the share of the package read so far (0 to 1).
pub fn extract_beacn_app(pkg: &Path, dest: &Path, progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<PathBuf, UnpackError> {
    let mut f = fs::File::open(pkg)?;
    let xar = read_xar(&mut f)?;
    let payload = xar
        .files
        .iter()
        .find(|e| e.path == "BEACN.pkg/Payload")
        .cloned()
        .ok_or_else(|| UnpackError::NotExpected("installer has no app inside".into()))?;
    let total = payload.length.max(1) as f64;
    let reader = open_xar_file(&mut f, &xar, &payload)?;
    let counted = Counted { inner: reader, read: 0, every: 4 << 20, next: 0, on: &|n| progress(n as f64 / total) };
    extract_cpio_gz(counted, "Applications/BEACN.app", dest, Limits::BEACN_APP, cancelled)?;
    let app = dest.join("BEACN.app");
    check_beacn_app(&app)?;
    Ok(app)
}

/// A quick look that what came out is Beacn's Mac app: the bundle's
/// Info.plist names Beacn's app and the program file is there. This only
/// reads the bundle's public description, nothing in the program itself.
pub fn check_beacn_app(app: &Path) -> Result<(), UnpackError> {
    let plist = fs::read_to_string(app.join("Contents/Info.plist")).map_err(|_| UnpackError::NotExpected("the app inside has no description".into()))?;
    let exe = plist_string(&plist, "CFBundleExecutable").ok_or_else(|| UnpackError::NotExpected("the app inside has no program name".into()))?;
    let id = plist_string(&plist, "CFBundleIdentifier").unwrap_or_default();
    if !id.to_ascii_lowercase().contains("beacn") {
        return Err(UnpackError::NotExpected("the installer holds a different app".into()));
    }
    if exe.contains('/') || !app.join("Contents/MacOS").join(&exe).is_file() {
        return Err(UnpackError::NotExpected("the app inside has no program".into()));
    }
    Ok(())
}

/// The bundle's version, as its Info.plist states it.
#[cfg(test)]
pub fn app_version(app: &Path) -> Option<String> {
    let plist = fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
    plist_string(&plist, "CFBundleShortVersionString").or_else(|| plist_string(&plist, "CFBundleVersion"))
}

/// `<key>K</key><string>V</string>` from an XML property list.
pub fn plist_string(plist: &str, key: &str) -> Option<String> {
    let at = plist.find(&format!("<key>{key}</key>"))? + key.len() + 11;
    let rest = plist[at..].trim_start();
    let rest = rest.strip_prefix("<string>")?;
    Some(unescape(&rest[..rest.find("</string>")?]))
}

/// Counts bytes read and reports every `every` bytes.
struct Counted<'a, R> {
    inner: R,
    read: u64,
    every: u64,
    next: u64,
    on: &'a dyn Fn(u64),
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        if self.read >= self.next {
            (self.on)(self.read);
            self.next = self.read + self.every;
        }
        Ok(n)
    }
}

/// Test helpers, also used by the self-test to build a pretend Beacn
/// installer with a pretend app inside (no Beacn files involved).
pub mod make {
    use std::io::Write;

    /// One cpio "odc" entry.
    pub fn odc_entry(out: &mut Vec<u8>, name: &str, mode: u32, data: &[u8]) {
        let hdr = format!(
            "070707{:06o}{:06o}{:06o}{:06o}{:06o}{:06o}{:06o}{:011o}{:06o}{:011o}",
            0,
            0,
            mode,
            0,
            0,
            1,
            0,
            0,
            name.len() + 1,
            data.len()
        );
        out.extend_from_slice(hdr.as_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        out.extend_from_slice(data);
    }

    /// A gzip-packed cpio archive of `(name, mode, data)` entries.
    pub fn cpio_gz(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let mut raw = Vec::new();
        for (n, m, d) in entries {
            odc_entry(&mut raw, n, *m, d);
        }
        odc_entry(&mut raw, "TRAILER!!!", 0, b"");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&raw).unwrap();
        gz.finish().unwrap()
    }

    /// A xar archive holding `BEACN.pkg/Payload` (stored as is) and one
    /// small zlib-packed file, like an Apple installer package.
    pub fn xar_with_payload(payload: &[u8]) -> Vec<u8> {
        let small = b"<installer-gui-script/>";
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(small).unwrap();
        let small_packed = z.finish().unwrap();
        let toc = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xar><toc><checksum style=\"sha1\"><offset>0</offset><size>20</size></checksum>\
<file id=\"1\"><data><length>{sl}</length><offset>20</offset><size>{ss}</size><encoding style=\"application/x-gzip\"/></data><name>Distribution</name><type>file</type></file>\
<file id=\"2\"><name>BEACN.pkg</name><type>directory</type>\
<file id=\"3\"><ea><name>com.apple.x</name><offset>0</offset><length>1</length><size>1</size></ea>\
<data><length>{pl}</length><offset>{po}</offset><size>{pl}</size><encoding style=\"application/octet-stream\"/></data><name>Payload</name><type>file</type></file>\
</file></toc></xar>",
            sl = small_packed.len(),
            ss = small.len(),
            pl = payload.len(),
            po = 20 + small_packed.len(),
        );
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(toc.as_bytes()).unwrap();
        let toc_packed = z.finish().unwrap();
        let mut out = Vec::new();
        out.extend_from_slice(&0x7861_7221u32.to_be_bytes());
        out.extend_from_slice(&28u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&(toc_packed.len() as u64).to_be_bytes());
        out.extend_from_slice(&(toc.len() as u64).to_be_bytes());
        out.extend_from_slice(&1u32.to_be_bytes());
        out.extend_from_slice(&toc_packed);
        out.extend_from_slice(&[0u8; 20]);
        out.extend_from_slice(&small_packed);
        out.extend_from_slice(payload);
        out
    }

    /// A pretend Beacn installer: a tiny app bundle with a description and
    /// a program file, plus a big unrelated file that must be skipped.
    pub fn pretend_beacn_pkg(version: &str) -> Vec<u8> {
        let plist = format!(
            "<?xml version=\"1.0\"?><plist><dict><key>CFBundleExecutable</key><string>BEACN</string>\
<key>CFBundleIdentifier</key><string>com.pretend.beacn</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"
        );
        let skipped = vec![7u8; 300_000];
        let payload = cpio_gz(&[
            (".", 0o040755, b""),
            ("./Library/Application Support/BEACN/MixImages/big.images", 0o100644, &skipped),
            ("./Applications", 0o040755, b""),
            ("./Applications/BEACN.app", 0o040755, b""),
            ("./Applications/BEACN.app/Contents", 0o040755, b""),
            ("./Applications/BEACN.app/Contents/Info.plist", 0o100644, plist.as_bytes()),
            ("./Applications/BEACN.app/Contents/MacOS", 0o040755, b""),
            ("./Applications/BEACN.app/Contents/MacOS/BEACN", 0o104755, b"pretend program"),
            ("./Applications/BEACN.app/Contents/Resources", 0o040755, b""),
            ("./Applications/BEACN.app/Contents/Resources/Current", 0o120755, b"../MacOS"),
        ]);
        xar_with_payload(&payload)
    }
}

#[cfg(test)]
mod tests {
    use super::make::*;
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-fw-unpack-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn never() -> bool {
        false
    }

    #[test]
    fn the_app_comes_out_of_a_pretend_installer_and_nothing_else_does() {
        let d = tmp("app");
        let pkg = d.join("x.pkg");
        fs::write(&pkg, pretend_beacn_pkg("9.9.9")).unwrap();
        let out = d.join("out");
        fs::create_dir(&out).unwrap();
        let seen = std::cell::Cell::new(0.0);
        let app = extract_beacn_app(&pkg, &out, &|p| seen.set(p), &never).unwrap();
        assert_eq!(app, out.join("BEACN.app"));
        assert_eq!(fs::read(app.join("Contents/MacOS/BEACN")).unwrap(), b"pretend program");
        assert_eq!(app_version(&app).as_deref(), Some("9.9.9"));
        // Set-user bits dropped, run bit kept.
        assert_eq!(fs::metadata(app.join("Contents/MacOS/BEACN")).unwrap().permissions().mode() & 0o7777, 0o755);
        assert_eq!(fs::read_link(app.join("Contents/Resources/Current")).unwrap(), Path::new("../MacOS"));
        assert!(!out.join("Library").exists());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
        assert!(seen.get() > 0.99);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn names_that_escape_are_refused() {
        for bad in ["../x", "./Applications/BEACN.app/../../x", "/etc/passwd"] {
            assert!(relative_under(bad, "Applications/BEACN.app").is_err(), "{bad}");
        }
        assert_eq!(relative_under("./Applications/BEACN.app/Contents", "Applications/BEACN.app").unwrap(), Some(PathBuf::from("BEACN.app/Contents")));
        assert_eq!(relative_under("./Applications/BEACN.apple", "Applications/BEACN.app").unwrap(), None);
        assert_eq!(relative_under("./Library/x", "Applications/BEACN.app").unwrap(), None);
    }

    #[test]
    fn links_that_point_outside_are_refused() {
        let d = tmp("links");
        for target in ["../../../etc", "/etc", "../.."] {
            let gz = cpio_gz(&[("./A/app/l", 0o120777, target.as_bytes())]);
            let r = extract_cpio_gz(&gz[..], "A/app", &d, Limits::BEACN_APP, &never);
            assert!(matches!(r, Err(UnpackError::NotExpected(_))), "{target}: {r:?}");
        }
        // Our own kit keeps Darling's guest links, but still no climbing
        // out with "..", and still nothing written through them.
        for target in ["../../../etc", "../..", "/x/../../etc"] {
            let gz = cpio_gz(&[("./A/app/l", 0o120777, target.as_bytes())]);
            let r = extract_cpio_gz(&gz[..], "A/app", &d, Limits::KIT, &never);
            assert!(matches!(r, Err(UnpackError::NotExpected(_))), "{target}: {r:?}");
        }
        let g = tmp("guest");
        let gz = cpio_gz(&[("./A/app/dev", 0o120777, b"/Volumes/SystemRoot/dev")]);
        extract_cpio_gz(&gz[..], "A/app", &g, Limits::KIT, &never).unwrap();
        assert_eq!(fs::read_link(g.join("app/dev")).unwrap(), Path::new("/Volumes/SystemRoot/dev"));
        let g2 = tmp("guest2");
        let gz = cpio_gz(&[("./A/app/d", 0o120777, b"/tmp"), ("./A/app/d/f", 0o100644, b"x")]);
        assert!(matches!(extract_cpio_gz(&gz[..], "A/app", &g2, Limits::KIT, &never), Err(UnpackError::NotExpected(_))));
        fs::remove_dir_all(&g).unwrap();
        fs::remove_dir_all(&g2).unwrap();
        assert!(link_stays_inside(Path::new("app/x/l"), "../y"));
        assert!(!link_stays_inside(Path::new("app/l"), "../y"));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_folder_cant_be_made_or_changed_through_a_link() {
        let d = tmp("dirlink");
        let limits = Limits { max_bytes: 1000, max_files: 10, guest_links: true };
        let outside = d.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o700)).unwrap();
        let there = outside.to_str().unwrap().as_bytes();
        for name in ["kit/a", "kit/a/new"] {
            let to = d.join(name.replace('/', "-"));
            let gz = cpio_gz(&[("kit", 0o040755, b""), ("kit/a", 0o120755, there), (name, 0o040755, b"")]);
            let r = extract_cpio_gz(&gz[..], "kit", &to, limits, &never);
            assert!(matches!(r, Err(UnpackError::NotExpected(_))), "{name}: {r:?}");
        }
        assert!(!outside.join("new").exists());
        assert_eq!(fs::metadata(&outside).unwrap().permissions().mode() & 0o777, 0o700);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_or_cut_off_end_is_noticed() {
        let d = tmp("end");
        let limits = Limits { max_bytes: 1000, max_files: 10, guest_links: false };
        let good = cpio_gz(&[("kit/a", 0o100644, b"hello")]);
        let n = good.len();
        let mut wrong = good.clone();
        wrong[n - 6] ^= 1;
        extract_cpio_gz(&good[..], "kit", &d.join("good"), limits, &never).unwrap();
        for (what, bad) in [("wrong", &wrong[..]), ("cut", &good[..n - 8]), ("cut", &good[..n - 1])] {
            let r = extract_cpio_gz(bad, "kit", &d.join(format!("{what}{}", bad.len())), limits, &never);
            assert!(r.is_err(), "{what}");
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn stopping_works_inside_a_big_file_that_isnt_kept() {
        let d = tmp("skipstop");
        let gz = cpio_gz(&[("other/big", 0o100644, &vec![0u8; 5 << 20])]);
        let asked = std::cell::Cell::new(0);
        let r = extract_cpio_gz(&gz[..], "kit", &d, Limits { max_bytes: 1000, max_files: 10, guest_links: false }, &|| {
            asked.set(asked.get() + 1);
            asked.get() > 3
        });
        assert!(matches!(r, Err(UnpackError::Cancelled)), "{r:?}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_cant_be_written_through_a_link() {
        let d = tmp("through");
        let gz = cpio_gz(&[("./A/app/d", 0o120777, b"."), ("./A/app/d/f", 0o100644, b"x")]);
        let r = extract_cpio_gz(&gz[..], "A/app", &d, Limits::KIT, &never);
        assert!(matches!(r, Err(UnpackError::NotExpected(_))), "{r:?}");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn size_and_count_caps_hold() {
        let d = tmp("caps");
        let gz = cpio_gz(&[("./A/app/f", 0o100644, &[0u8; 2000])]);
        let r = extract_cpio_gz(&gz[..], "A/app", &d, Limits { max_bytes: 1000, max_files: 10, guest_links: false }, &never);
        assert_eq!(r, Err(UnpackError::TooBig));
        let d2 = tmp("caps2");
        let gz = cpio_gz(&[("./A/app/a", 0o100644, b""), ("./A/app/b", 0o100644, b"")]);
        let r = extract_cpio_gz(&gz[..], "A/app", &d2, Limits { max_bytes: 1000, max_files: 1, guest_links: false }, &never);
        assert_eq!(r, Err(UnpackError::TooBig));
        fs::remove_dir_all(&d).unwrap();
        fs::remove_dir_all(&d2).unwrap();
    }

    #[test]
    fn other_files_and_damage_are_spotted() {
        let d = tmp("damage");
        let pkg = d.join("x.pkg");
        fs::write(&pkg, b"<html>not found</html>").unwrap();
        assert!(matches!(extract_beacn_app(&pkg, &d, &|_| {}, &never), Err(UnpackError::NotExpected(_))));
        let mut good = pretend_beacn_pkg("1");
        let n = good.len();
        good.truncate(n - 50);
        fs::write(&pkg, &good).unwrap();
        assert!(extract_beacn_app(&pkg, &d.join("o"), &|_| {}, &never).is_err());
        // A payload without the app.
        let other = xar_with_payload(&cpio_gz(&[("./Applications/Other.app/x", 0o100644, b"1")]));
        fs::write(&pkg, &other).unwrap();
        assert_eq!(extract_beacn_app(&pkg, &d.join("o2"), &|_| {}, &never), Err(UnpackError::Missing("Applications/BEACN.app".into())));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_contents_list_skips_attribute_blocks() {
        let x = xar_with_payload(b"abc");
        let xar = read_xar(&mut io::Cursor::new(&x)).unwrap();
        let p = xar.files.iter().find(|e| e.path == "BEACN.pkg/Payload").unwrap();
        assert_eq!((p.length, p.encoding.as_str()), (3, "application/octet-stream"));
        let dist = xar.files.iter().find(|e| e.path == "Distribution").unwrap();
        let mut c = io::Cursor::new(&x);
        let mut s = String::new();
        open_xar_file(&mut c, &xar, dist).unwrap().read_to_string(&mut s).unwrap();
        assert_eq!(s, "<installer-gui-script/>");
    }

    #[test]
    fn cancelling_stops_unpacking() {
        let d = tmp("cancel");
        let gz = cpio_gz(&[("./A/app/f", 0o100644, b"x")]);
        assert_eq!(extract_cpio_gz(&gz[..], "A/app", &d, Limits::KIT, &|| true), Err(UnpackError::Cancelled));
        fs::remove_dir_all(&d).unwrap();
    }
}

/// Run by hand against a real Beacn installer that's on this computer only
/// for testing: `LANTERN_TEST_BEACN_PKG=/path/x.pkg cargo test -- --ignored
/// a_real_installer`. The app it unpacks is deleted again straight away.
#[cfg(test)]
mod real {
    use super::*;

    #[test]
    #[ignore]
    fn a_real_installer_unpacks() {
        let Some(pkg) = std::env::var_os("LANTERN_TEST_BEACN_PKG") else { return };
        let out = std::env::temp_dir().join(format!("lantern-real-pkg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&out);
        fs::create_dir_all(&out).unwrap();
        let r = extract_beacn_app(Path::new(&pkg), &out, &|_| {}, &|| false);
        let version = r.as_ref().ok().and_then(|a| app_version(a));
        let names: Vec<_> = fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name()).collect();
        fs::remove_dir_all(&out).unwrap();
        r.unwrap();
        eprintln!("version {version:?}, top level {names:?}");
        assert_eq!(names.len(), 1);
    }
}
