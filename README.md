# Calliope

A Japanese input method (IME) for macOS, powered by [Pyxis](https://github.com/mizzy/pyxis), a from-scratch LLM inference engine in Rust.

Named after [Calliope](https://en.wikipedia.org/wiki/Calliope), the Greek Muse of eloquence and epic poetry.

## Current functionality

Romaji appears as hiragana in marked (uncommitted) text. Enter commits it,
Backspace deletes one character, and Escape cancels the composition.
Shift+Space inserts a full-width space (U+3000) in one keystroke, committing any
composition first. Plain Space inserts a half-width space when no composition
is active; during composition it is reserved for future kana-kanji conversion.

There is no kana-kanji conversion yet.

## Install a release

Apple Silicon only, macOS 14 or later.

1. Download `Calliope.zip` from [Releases](https://github.com/mizzy/calliope/releases) and unzip it.
2. Move `Calliope.app` to `~/Library/Input Methods/`.
3. Log out and log back in.
4. Add **Calliope** under **System Settings → Keyboard → Input Sources**.

The app is ad-hoc signed and **not notarized** by Apple. A copy downloaded with a
browser is quarantined, and Gatekeeper will refuse to open it. If you trust the
build, remove the quarantine flag after step 2:

```sh
xattr -dr com.apple.quarantine ~/Library/Input\ Methods/Calliope.app
```

## Build from source

Requires a Swift 6 toolchain (Command Line Tools are enough; Xcode is not needed).

```sh
make test
make install    # build, replace ~/Library/Input Methods/Calliope.app, stop the running process
make uninstall
```

After the first installation, log out and log back in, then add **Calliope** under
**System Settings → Keyboard → Input Sources**.
Later installs stop the running process; macOS starts the new build the next time a
text field gets focus. If it does not, log out and back in.

## Releasing

Set the version in `Info.plist`, merge, then push a tag `vX.Y.Z` that matches it.
The Release workflow builds the app, ad-hoc signs it, and publishes `Calliope.zip`
with its SHA-256. Releases are published only by that workflow.
