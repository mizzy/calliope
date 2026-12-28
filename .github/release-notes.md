Calliope is a Japanese input method for macOS. This is an early build.

**What works:** romaji to hiragana, Enter / Backspace / Escape, and Shift+Space for a full-width space. There is no kana-kanji conversion yet.

**Install:** unzip `Calliope.zip`, move `Calliope.app` to `~/Library/Input Methods/`, log out and back in, then add **Calliope** under System Settings → Keyboard → Input Sources. Apple Silicon only, macOS 14 or later.

**Not notarized.** The app is ad-hoc signed and not notarized by Apple. A copy downloaded with a browser is quarantined, and Gatekeeper will refuse to open it. If you trust this build, remove the quarantine flag before the first login:

```sh
xattr -dr com.apple.quarantine ~/Library/Input\ Methods/Calliope.app
```

Check the download against `Calliope.zip.sha256` with `shasum -a 256 -c Calliope.zip.sha256`.
