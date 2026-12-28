# Calliope

A Japanese input method (IME) for macOS, powered by [Pyxis](https://github.com/mizzy/pyxis), a from-scratch LLM inference engine in Rust.

Named after [Calliope](https://en.wikipedia.org/wiki/Calliope), the Greek Muse of eloquence and epic poetry.

## Current functionality

Romaji appears as hiragana in marked (uncommitted) text. Enter commits it,
Backspace deletes one character, and Escape cancels the composition.
Shift+Space inserts a full-width space (U+3000) in one keystroke, committing any
composition first. Plain Space inserts a half-width space when no composition
is active; during composition it is reserved for future kana-kanji conversion.

Requires macOS 14 or later and a Swift 6 toolchain (Command Line Tools are enough; Xcode is not needed).

```sh
make test
make install
make uninstall
```

After the first installation, log out and log back in, then add **Calliope** under
**System Settings → Keyboard → Input Sources**.
Later installs stop the running process; macOS starts the new build the next time a
text field gets focus. If it does not, log out and back in.
