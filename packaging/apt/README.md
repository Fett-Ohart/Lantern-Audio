# Lantern's own package source

So Lantern Audio and Lantern Link install and update the usual way on Linux
Mint, Ubuntu and Debian: once a .deb is installed, new versions show up in the
computer's own Update Manager, which asks before it installs anything, as with
every other program.

- `build-source.sh` makes the source from a folder of .deb files, and signs it.
- `.github/workflows/apt-source.yml` puts the newest published .deb of both
  programs on this repository's GitHub Pages: after a release here, once a
  day (for a release of Lantern Link), and by hand.
- `apt-source.sh` is what the .deb files run after installing and removing: it
  adds `/etc/apt/sources.list.d/lantern.sources`, once, and takes it away with
  the last of the two programs. Somebody who deletes that file isn't given it
  again by an update.
- `apt-source.sh source` prints that file. It's put online next to the source,
  as `lantern.sources`, for people who begin with apt (the main README has the
  three lines).
- `lantern.asc` is the public half of the key the source is signed with. The
  .deb files only mention the source once this file is here.

The private half is only in this repository's GitHub secrets
(`APT_SIGNING_KEY`, or `API_SIGNING_KEY`), never in the repository. `make-key.sh` makes the pair, on
the owner's own computer.

Tried from start to finish by `sh tests/apt_source_check.sh`, with a throwaway
key and a pretend server.
