# Lantern Audio for PawOS

PawOS is Rune Paw Games' own system for Windows programs. Its sound engine can
make sound devices that aren't there and send one's sound on to another, which
is all Lantern Audio's channels need: there's no driver, so nothing to sign.

| File | What it does |
| --- | --- |
| `../../src/paw_engine.rs` | Talks to PawOS's sound engine |
| `../../src/paw_sound.rs` | Makes the channels from the same plan as on Linux, and shows them to the app the way PipeWire would |
| `../../src/paw_streams.rs` | The meters, the channels' extras, players and recording |
| `../../src/pc_volume.rs` | "All sound" and PawOS's own volume are one there: each follows the other |
| `../../src/unix.rs` | Stand-ins for what only Linux has |
| `bundle.py` | One folder with the program, its parts of Qt and the licences |
| `installer.nsi` | One installer from that folder |

It does **not** run on Microsoft's Windows as far as the channels go: there,
only a driver with Microsoft's signature can make sound devices.

## Building it, on Linux

You need `g++-mingw-w64-x86-64-posix`, `lld`, `nasm`, `nsis`, Rust with the target
`x86_64-pc-windows-gnu`, and Qt 6.8 or newer twice, the Linux one (for its
tools) and `win64_mingw`. `QMAKE` names a qmake that answers for the second.
`pawos-g++` joins the program with lld, which it looks for under the name
`x86_64-w64-mingw32-ld.lld`.

```
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$PWD/packaging/pawos/pawos-g++
export CXX_QT_AUTORCC_OPTIONS=--no-zstd  # Qt for Windows can't unpack that
cargo build --release --target x86_64-pc-windows-gnu --bin lantern-audio
python3 packaging/pawos/bundle.py <the lantern-audio.exe> <Qt>/mingw_64 <new folder>
makensis -DFROM=<that folder> -DVERSION=<version> -DOUT=<the installer> packaging/pawos/installer.nsi
```

PawOS brings new versions itself, so "Check for updates" opens PawOS Update there.

The logs are `lantern-audio.log` and `lantern-audio-extras.log` in the person's
`AppData\Local` folder.
