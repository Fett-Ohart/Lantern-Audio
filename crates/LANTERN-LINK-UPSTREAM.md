# Lantern Link's shared core

The folders below are Lantern Link's shared core. Their one home is the
[Lantern-Link repo](https://github.com/Fett-Ohart/Lantern-Link); Lantern
Audio keeps this copy so it builds without fetching code.

- `crates/lantern-link`
- `crates/lantern-lock`
- `crates/snow`, `crates/spake2`
- `crates/lantern-link-tester`
- `crates/lantern-video`, with `crates/libvpx` and `crates/dav1d`
- `docs/LINK.md`, `docs/LINK-TEST.md`, `docs/VIDEO.md`,
  `docs/FILES.md`

This copy matches Lantern-Link commit 68d0f78.

Make changes to these folders in the Lantern-Link repo first, run its
tests, then copy the folders here and update the commit above. Its
`tools/check-same-core.sh`, given the path to this repo, checks that the
two copies are the same.

## Video and files outside the shared core

`docs/VIDEO.md` is Lantern-Link's own copy, so it speaks of that app. Three
things differ here: the switch for the graphics card is on the Other PCs page
(Advanced), a new name for this PC ends what's shown or watched, and the tests
run with `cargo test -p lantern-audio --lib link`.

For files the folder is on that page too, and a new name for this PC ends
them.

What `docs/VIDEO.md` and `docs/FILES.md` say about `app/` in the
Lantern-Link repo lives here
under these names. A repair in one is made in the other too:

| Lantern-Link | Here |
| --- | --- |
| `app/src/engine/files.rs` | `src/link_files.rs` (part of `src/link_live.rs`) |
| `app/qml/LanternLink/FilesPart.qml` | `qml/LinkFilesPart.qml` |
| the messages in `Main.qml`, the card in `SettingsPage.qml` | `qml/LinkFiles.qml`, `qml/LinkFilesFolder.qml` |
| the picker in `app/cpp/widgets_app.cpp` | the same in `cpp/widgets_app.cpp` |
| `app/src/engine/video.rs` | `src/link_video.rs` (part of `src/link_live.rs`) |
| `app/src/video.rs`, `video_linux.rs`, `camera.rs`, `x11.rs` | the same names in `src/` |
| `app/cpp/pw_video.cpp`, `portal.*`, `video_view.*` | the same names in `cpp/` |
| `app/cpp/pw_watch.h` | `cpp/pw_video_watch.h` |
| the video parts of `app/qml/` | `qml/LinkVideoPart.qml`, `LinkShowingBar.qml`, `LinkVideo.qml`, `LinkVideoWindow.qml` |
