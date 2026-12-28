CalliopeはmacOS用の日本語入力メソッドです。これは初期のビルドです。

**できること**: ローマ字からひらがな、Enter／Backspace／Escape、Shift+Spaceで全角スペース。かな漢字変換は、まだありません。

**入れ方**: `Calliope.zip`を展開し、`Calliope.app`を`~/Library/Input Methods/`に移します。ログアウトとログインをしてから、システム設定 → キーボード → 入力ソースで「Calliope」を追加します。Apple Silicon専用、macOS 14以降です。

**公証を受けていません。** このアプリはad-hoc署名で、Appleの公証を受けていません。ブラウザーでダウンロードしたものには隔離の印が付き、Gatekeeperが開くのを止めます。このビルドを信頼する場合は、最初のログインの前に隔離の印を外してください。

```sh
xattr -dr com.apple.quarantine ~/Library/Input\ Methods/Calliope.app
```

ダウンロードしたファイルは、`shasum -a 256 -c Calliope.zip.sha256`で確かめられます。
