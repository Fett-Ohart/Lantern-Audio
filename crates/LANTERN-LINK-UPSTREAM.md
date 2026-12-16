# Lantern Link's shared core

The folders below are Lantern Link's shared core. Their one home is the
[Lantern-Link repo](https://github.com/Fett-Ohart/Lantern-Link); Lantern
Audio keeps this copy so it builds without fetching code.

- `crates/lantern-link`
- `crates/lantern-lock`
- `crates/snow`, `crates/spake2`
- `crates/lantern-link-tester`
- `docs/LINK.md`, `docs/LINK-TEST.md`

This copy matches Lantern-Link commit bb92e42.

Make changes to these folders in the Lantern-Link repo first, run its
tests, then copy the folders here and update the commit above. Its
`tools/check-same-core.sh`, given the path to this repo, checks that the
two copies are the same.
