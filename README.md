# Calliope

macOS用の日本語入力メソッド（IME）です。自作のLLM推論エンジン[Pyxis](https://github.com/mizzy/pyxis)と組み合わせることを目指しています。

名前は、ギリシャ神話で弁舌と叙事詩をつかさどるムーサ、[カリオペ](https://ja.wikipedia.org/wiki/カリオペー)から取りました。

## いまできること

- ローマ字を打つと、ひらがなが未確定の文字として出る
- Enterで確定、Backspaceで1つ削除、Escapeで取り消し
- Shift+Spaceで全角スペース（U+3000）を入れる。未確定の文字があれば、確定してから入れる
- Spaceは、未確定の文字がなければ半角スペースを入れる。未確定の文字があるときは何もしない（かな漢字変換のために空けてある）

かな漢字変換は、まだありません。Pyxisも、まだ使っていません。

SwiftのIMEと、子プロセスとして起動するRustの`calliope-server`の2プロセスで動きます。標準入出力のJSON-RPC 2.0で通信し、現在は`ping`で起動を確認します。ひらがなの入力と確定はSwiftで行うため、サーバーの応答が遅い場合や停止中も使えます。

## リリースを入れる

Apple Silicon専用です。macOS 14以降で動きます。

1. [Releases](https://github.com/mizzy/calliope/releases)から`Calliope.zip`をダウンロードして展開する。
2. `Calliope.app`を`~/Library/Input Methods/`に移す。
3. ログアウトして、ログインし直す。
4. システム設定 → キーボード → 入力ソースで、「Calliope」を追加する。

このアプリはad-hoc署名で、Appleの**公証を受けていません**。ブラウザーでダウンロードしたものには隔離の印が付き、Gatekeeperが開くのを止めます。このビルドを信頼する場合は、手順2のあとで隔離の印を外してください。

```sh
xattr -dr com.apple.quarantine ~/Library/Input\ Methods/Calliope.app
```

ダウンロードしたファイルは、`shasum -a 256 -c Calliope.zip.sha256`で確かめられます。

## ソースから入れる

Swift 6のツールチェーンとRust 1.85以降（cargo）が要ります。Rustはedition 2024を使います。SwiftはCommand Line Toolsだけで足り、Xcodeは要りません。

```sh
make test       # テスト
make install    # ビルドして ~/Library/Input Methods/Calliope.app を置き換え、動いているプロセスを止める
make uninstall  # 取り除く
```

初めて入れたあとは、ログアウトとログインをしてから、入力ソースに「Calliope」を追加します。

2回目からの`make install`は、動いているプロセスを止めます。次に入力欄にフォーカスしたときに、macOSが新しいビルドを起動します。切り替わらないときは、ログアウトとログインをしてください。

## 辞書

[Mozcのオープンソース辞書](https://github.com/google/mozc/tree/83e3c2bc7dd937cdfaeefc12dffce68a1e4a58bb/src/data/dictionary_oss)を使い、コミット`83e3c2bc7dd937cdfaeefc12dffce68a1e4a58bb`に固定しています。初回の`make test`と`make bundle`では約100MBをダウンロードし、SHA-256を検証してからバイナリ辞書に変換します。Google日本語入力の辞書ではありません。

MozcのライセンスはBSD 3-clauseです。IPAdic/NAIST、ICOT、沖縄辞書の利用条件も含め、原文の`LICENSE`と`README.txt`をアプリの`Contents/Resources/licenses/mozc/`に同梱します。サーバーは辞書を読み込み、`lookup`で読みから項目を引けます。IMEからは、まだ使っていません。

## リリースの出し方

`Info.plist`の版を上げてマージし、それと同じ版のタグ`vX.Y.Z`をpushします。Releaseワークフローがビルドとad-hoc署名を行い、`Calliope.zip`とそのSHA-256を公開します。リリースを公開するのは、このワークフローだけです。

## 開発の決まり

- README、設計メモ、issue、PR、リリースノートなどの文書は、日本語で書く。コードの中のコメントとコミットメッセージも日本語でよい。識別子は英語にする。
- 全角文字と半角文字の間に、スペースを入れない。

設計の経緯は[docs/design-notes.md](docs/design-notes.md)にあります。

## ライセンス

[MIT](LICENSE)
