# Lantern Audio in other languages

The app is ready for translations, but none are included yet. English is
always there, and any text without a translation shows in English.

## Add or update a language

You need Python 3 and Qt's translation tools (on Ubuntu and Mint, the
package `qt6-l10n-tools`).

1. Run `tools/lang/update.sh de`, with your language's code in place of
   `de` (`pt_BR` for Brazilian Portuguese, and so on). It makes
   `lang/de.ts`.
2. Open that file in Qt Linguist, or any editor for `.ts` files, and
   translate. Short and plain is best; the app speaks to people who aren't
   technical.
3. Run `tools/lang/update.sh` again. It makes `assets/lang/de.qm`, which the
   app loads. Commit both files.
4. Build the app. Settings now offers the language; "My computer's
   language" is the usual choice.

Run `tools/lang/update.sh` after the app's own words change too: it keeps
what was translated and lists how much is new.

Leave these as they are: Lantern Audio, Lantern Link, Beacn and the names of
its devices, and Beacn's own app names. Keep every `%1` and the spaces at
the start or end of a piece of text.

## For developers

- In QML, wrap words people read in `qsTr("…")`. `tools/lang/mark_text.py`
  does it for you, and `--check` lists what's missing. End a line with
  `// not text` when it's wrong about one.
- Texts from Rust go through `lang::t()` on their way to the window. A
  text with a `{}` in it stays in English for now.
- The channels' names (Chat, Music and so on) are the person's own to
  change, so they aren't translated.
- `tools/lang/check.sh <program> [folder]` runs the app in a made-up
  language and lists words that are still English or don't fit any more.
