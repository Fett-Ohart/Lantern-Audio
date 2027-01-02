// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The few Unix-only things the app uses, so the same code also builds for
//! PawOS (which runs Windows programs). On Linux this is just Rust's own
//! `std::os::unix`. On PawOS file modes don't exist: what's private there is
//! what sits in the person's own profile folder, and `prepare` points every
//! path the app uses into it.
#![allow(unused_imports, dead_code)]

#[cfg(unix)]
pub use std::os::unix::{ffi, fs, net, process};

/// This process's user number, without an extra library.
#[cfg(unix)]
pub fn my_uid() -> std::io::Result<u32> {
    std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m))
}

/// Called first of all, before any other thread starts.
#[cfg(unix)]
pub fn prepare() {}

/// Where the log goes instead of the terminal.
#[cfg(unix)]
pub fn log_file() -> Option<std::fs::File> {
    None
}

#[cfg(windows)]
pub use pawos::*;

#[cfg(windows)]
mod pawos {
    pub fn my_uid() -> std::io::Result<u32> {
        Ok(0)
    }

    /// The folders Linux programs find through the environment, inside the
    /// person's profile.
    pub fn prepare() {
        let (Some(home), Some(roaming)) = (std::env::var_os("USERPROFILE"), std::env::var_os("APPDATA")) else { return };
        let local = std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| roaming.clone());
        let run = std::path::Path::new(&local).join("lantern-audio-run");
        let _ = std::fs::create_dir_all(&run);
        let set = |name: &str, to: &std::ffi::OsStr| {
            if std::env::var_os(name).is_none() {
                // SAFETY: called before any other thread starts.
                unsafe { std::env::set_var(name, to) };
            }
        };
        set("HOME", &home);
        set("XDG_CONFIG_HOME", &roaming);
        set("XDG_DATA_HOME", &roaming);
        set("XDG_STATE_HOME", &local);
        set("XDG_CACHE_HOME", &local);
        set("XDG_RUNTIME_DIR", run.as_os_str());
        // PawOS's 3D drivers are young; the window is drawn by the processor
        // unless someone asks for more.
        set("QT_QUICK_BACKEND", "software".as_ref());
    }

    /// The log of the window and of the sound extras' helper: no terminal
    /// shows it there. Each start begins anew.
    pub fn log_file() -> Option<std::fs::File> {
        let name = match std::env::args().nth(1).as_deref() {
            None | Some("login") => "lantern-audio.log",
            Some("sound-extras") => "lantern-audio-extras.log",
            _ => return None,
        };
        std::fs::File::create(std::path::Path::new(&std::env::var_os("LOCALAPPDATA")?).join(name)).ok()
    }

    /// Linux's own functions that parts of the app ask for by name: X11,
    /// systemd and the graphics card's video work, none of which is here. Every
    /// one of those parts takes "it isn't there" for an answer.
    mod none {
        use std::ffi::{c_char, c_int, c_void};
        #[unsafe(no_mangle)]
        extern "C" fn dlopen(_: *const c_char, _: c_int) -> *mut c_void {
            std::ptr::null_mut()
        }
        #[unsafe(no_mangle)]
        extern "C" fn dlsym(_: *mut c_void, _: *const c_char) -> *mut c_void {
            std::ptr::null_mut()
        }
        #[unsafe(no_mangle)]
        extern "C" fn shmget(_: c_int, _: usize, _: c_int) -> c_int {
            -1
        }
        #[unsafe(no_mangle)]
        extern "C" fn shmat(_: c_int, _: *const c_void, _: c_int) -> *mut c_void {
            usize::MAX as *mut c_void
        }
        #[unsafe(no_mangle)]
        extern "C" fn shmdt(_: *const c_void) -> c_int {
            -1
        }
        #[unsafe(no_mangle)]
        extern "C" fn shmctl(_: c_int, _: c_int, _: *mut c_void) -> c_int {
            -1
        }
        #[unsafe(no_mangle)]
        extern "C" fn getuid() -> u32 {
            0
        }
    }

    pub mod ffi {
        pub trait OsStrExt {
            fn as_bytes(&self) -> &[u8];
        }
        impl OsStrExt for std::ffi::OsStr {
            fn as_bytes(&self) -> &[u8] {
                self.as_encoded_bytes()
            }
        }
        pub trait OsStringExt {
            fn from_vec(v: Vec<u8>) -> Self;
        }
        impl OsStringExt for std::ffi::OsString {
            fn from_vec(v: Vec<u8>) -> Self {
                String::from_utf8_lossy(&v).into_owned().into()
            }
        }
    }

    pub mod fs {
        use std::fs::{DirBuilder, Metadata, OpenOptions, Permissions};
        pub trait OpenOptionsExt {
            fn mode(&mut self, _: u32) -> &mut Self {
                self
            }
            fn custom_flags(&mut self, _: i32) -> &mut Self {
                self
            }
        }
        impl OpenOptionsExt for OpenOptions {}
        pub trait DirBuilderExt {
            fn mode(&mut self, _: u32) -> &mut Self {
                self
            }
        }
        impl DirBuilderExt for DirBuilder {}
        /// Every file counts as this user's own and closed to others.
        pub trait MetadataExt {
            fn uid(&self) -> u32 {
                0
            }
            fn dev(&self) -> u64 {
                0
            }
            fn ino(&self) -> u64 {
                0
            }
            fn mtime(&self) -> i64 {
                0
            }
            fn nlink(&self) -> u64 {
                1
            }
            fn mode(&self) -> u32 {
                0o700
            }
        }
        impl MetadataExt for Metadata {}
        pub trait PermissionsExt {
            fn mode(&self) -> u32;
            fn from_mode(mode: u32) -> Self;
        }
        impl PermissionsExt for Permissions {
            fn mode(&self) -> u32 {
                0o700
            }
            fn from_mode(_: u32) -> Self {
                std::env::temp_dir().metadata().expect("the folder for temporary files").permissions()
            }
        }
        pub fn symlink(to: impl AsRef<std::path::Path>, at: impl AsRef<std::path::Path>) -> std::io::Result<()> {
            std::os::windows::fs::symlink_file(to, at)
        }
        pub fn chown(_: impl AsRef<std::path::Path>, _: Option<u32>, _: Option<u32>) -> std::io::Result<()> {
            Ok(())
        }
    }

    pub mod process {
        pub trait CommandExt {
            fn process_group(&mut self, _: i32) -> &mut Self {
                self
            }
            /// # Safety
            /// Does nothing here.
            unsafe fn pre_exec<F: FnMut() -> std::io::Result<()> + Send + Sync + 'static>(&mut self, _: F) -> &mut Self {
                self
            }
        }
        impl CommandExt for std::process::Command {}
        pub trait ExitStatusExt {
            fn signal(&self) -> Option<i32> {
                None
            }
        }
        impl ExitStatusExt for std::process::ExitStatus {}
    }

    /// The app's own socket: a port on this PC only. The file at the
    /// socket's path says which, and holds a word that whoever connects must
    /// say first. Only this user can read it there.
    pub mod net {
        use std::io::{Error, ErrorKind, Read, Result, Write};
        use std::net::{TcpListener, TcpStream};
        use std::path::Path;
        use std::time::Duration;

        const WORD: usize = 32;

        pub type UnixStream = Stream;
        pub struct Stream(TcpStream);

        impl Stream {
            pub fn connect(path: impl AsRef<Path>) -> Result<Stream> {
                let text = std::fs::read_to_string(path)?;
                let bad = || Error::new(ErrorKind::InvalidData, "not one of our own files");
                let (port, word) = text.trim().split_once(' ').ok_or_else(bad)?;
                let port: u16 = port.parse().map_err(|_| bad())?;
                if word.len() != WORD {
                    return Err(bad());
                }
                let mut s = TcpStream::connect(("127.0.0.1", port))?;
                s.write_all(word.as_bytes())?;
                Ok(Stream(s))
            }
            pub fn set_read_timeout(&self, t: Option<Duration>) -> Result<()> {
                self.0.set_read_timeout(t)
            }
            pub fn set_write_timeout(&self, t: Option<Duration>) -> Result<()> {
                self.0.set_write_timeout(t)
            }
            pub fn set_nonblocking(&self, on: bool) -> Result<()> {
                self.0.set_nonblocking(on)
            }
            pub fn try_clone(&self) -> Result<Stream> {
                self.0.try_clone().map(Stream)
            }
        }
        impl Read for Stream {
            fn read(&mut self, b: &mut [u8]) -> Result<usize> {
                self.0.read(b)
            }
        }
        impl Read for &Stream {
            fn read(&mut self, b: &mut [u8]) -> Result<usize> {
                (&self.0).read(b)
            }
        }
        impl Write for Stream {
            fn write(&mut self, b: &[u8]) -> Result<usize> {
                self.0.write(b)
            }
            fn flush(&mut self) -> Result<()> {
                self.0.flush()
            }
        }

        pub struct UnixListener {
            from: TcpListener,
            word: String,
        }

        #[link(name = "advapi32")]
        unsafe extern "system" {
            #[link_name = "SystemFunction036"]
            fn RtlGenRandom(to: *mut u8, len: u32) -> u8;
        }

        impl UnixListener {
            pub fn bind(path: impl AsRef<Path>) -> Result<UnixListener> {
                let mut raw = [0u8; WORD / 2];
                // SAFETY: a buffer as long as it says.
                if unsafe { RtlGenRandom(raw.as_mut_ptr(), raw.len() as u32) } == 0 {
                    return Err(Error::other("no random numbers"));
                }
                let word: String = raw.iter().map(|b| format!("{b:02x}")).collect();
                let from = TcpListener::bind(("127.0.0.1", 0))?;
                // Whole or not there at all: another copy may be reading it.
                let (path, new) = (path.as_ref(), path.as_ref().with_extension("new"));
                std::fs::write(&new, format!("{} {word}\n", from.local_addr()?.port()))?;
                std::fs::rename(&new, path)?;
                Ok(UnixListener { from, word })
            }
            /// Those who know the word. Others are hung up on.
            pub fn incoming(&self) -> impl Iterator<Item = Result<Stream>> + '_ {
                self.from.incoming().filter_map(|c| {
                    let mut c = match c {
                        Ok(c) => c,
                        Err(e) => return Some(Err(e)),
                    };
                    let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut said = [0u8; WORD];
                    let ok = c.read_exact(&mut said).is_ok() && said == *self.word.as_bytes();
                    ok.then_some(Ok(Stream(c)))
                })
            }
        }
    }
}
