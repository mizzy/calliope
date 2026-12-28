# Calliope

macOS用の日本語入力メソッド（IME）です。自作のLLM推論エンジン[Pyxis](https://github.com/mizzy/pyxis)と組み合わせることを目指しています。

名前は、ギリシャ神話で弁舌と叙事詩をつかさどるムーサ、[カリオペ](https://ja.wikipedia.org/wiki/カリオペー)から取りました。

## いまできること

- ローマ字を打つと、ひらがなが未確定の文字として出る
- ひらがなの入力中は、Enterで確定、Backspaceで1つ削除、Escapeで取り消し
- Shift+Spaceで全角スペース（U+3000）を入れる。未確定の文字があれば、確定してから入れる
- Spaceは、未確定の文字があればかな漢字変換し、なければ半角スペースを入れる
- 未確定の文字の先頭にそろえて、変換候補を一覧で出す。Spaceか↓で次の候補、↑で前の候補に移り、Enterかマウスで確定する。EscapeかBackspaceでひらがなに戻る。候補を選んでいる途中で文字を打つと、表示中の候補を確定して、次の入力を始める

変換待ちの間は、ひらがなを表示したままにします。サーバーが停止中でも、応答を待っている間でも、Enterでひらがなを確定できます。応答がなければ2秒でひらがなの入力に戻ります。

変換を取り消した読みは、末尾から1文字ずつ削除したり、末尾に続けて入力したりできます。変換前のローマ字には戻しません。文節ごとの操作とPyxisは、まだ使えません。

SwiftのIMEと、子プロセスとして起動するRustの`calliope-server`の2プロセスで動きます。標準入出力のJSON-RPC 2.0で通信し、`ping`で起動を確認し、`convert`で変換します。キーの処理はサーバーの応答を待たずに返り、候補はあとから表示します。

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

MozcのライセンスはBSD 3-clauseです。IPAdic/NAIST、ICOT、沖縄辞書の利用条件も含め、原文の`LICENSE`と`README.txt`をアプリの`Contents/Resources/licenses/mozc/`に同梱します。サーバーは辞書を読み込み、`lookup`で読みから項目を引けます。IMEは、この辞書を`convert`でのかな漢字変換に使います。

辞書のバイナリの形式は、[calliope-dict/src/lib.rsの先頭](calliope-dict/src/lib.rs)に書いてあります。品詞IDごとの分類（自立語か付属語かなど）も、Mozcの`id.def`から作って入れています。文節を区切るのに使います。

## かな漢字変換

サーバーは、ひらがなの読みを漢字かな交じりの候補に変換できます。IMEからはSpaceで呼び、文全体の候補を使います。LLMは使いません。

読みの各位置から辞書を引いて単語を並べ、単語のコストと、品詞どうしのつながりのコストの合計が小さい順に候補を返します。同じ表記は1回だけ返します。辞書にない部分は、ひらがなのまま通します。

JSON-RPCの`convert`で呼びます。

```json
{"jsonrpc":"2.0","id":1,"method":"convert","params":{"reading":"にほんごをにゅうりょくする","limit":10}}
```

|引数|内容|
|---|---|
|`reading`|読み。200文字（Unicodeスカラー値）まで|
|`limit`|候補の数の上限。1〜100。省略すると10|
|`boundaries`|文節の区切りの位置。読みの先頭から数えた文字数（Unicodeスカラー値で数える）を、小さい順に並べた配列。同じ値、0、読みの長さは入れられない。空の配列は、全体で1文節の意味。省略すると、区切りはサーバーが決める|

結果の`candidates`は文全体の候補、`segments`は文節ごとの読み（`reading`）と候補（`candidates`）です。

- 文節の区切りは、品詞から決める簡単な規則です。名詞や動詞などの自立語の前で区切り、助詞、助動詞、接尾辞などは前の語に付けます。接頭詞の直後、名詞に名詞が続くところ、「入力する」「機械化する」のようなサ変の名詞と「する」の間では区切りません。記号の前でも区切ります。Mozcの区切りとは違うことがあります（たとえば「入力できる」は「入力」と「できる」に分かれます）。
- `boundaries`を渡すと、単語はその位置をまたがず、文節はその位置で分かれます。
- 文節ごとの候補は、文全体でいちばん良い候補が使った表記を先頭に置きます。各文節の先頭の候補をつなぐと、文全体の先頭の候補になります。残りは、その文節だけを変換した候補です。隣の文節とのつながりは見ていません。`limit`が2以上なら、読みそのもの（ひらがな）も必ず入ります。
- 引数が正しくなければ`-32602`、辞書を読み込んでいなければ`-32000`を返します。

実物の辞書での変換例は、[calliope-convert/tests/examples.rs](calliope-convert/tests/examples.rs)にあります。期待どおりにならない例（「きのう」が「機能」になるなど）も、同じファイルに記録しています。`make test`で確かめられます。

## リリースの出し方

`Info.plist`の版を上げてマージし、それと同じ版のタグ`vX.Y.Z`をpushします。Releaseワークフローがビルドとad-hoc署名を行い、`Calliope.zip`とそのSHA-256を公開します。リリースを公開するのは、このワークフローだけです。

## 開発の決まり

- README、設計メモ、issue、PR、リリースノートなどの文書は、日本語で書く。コードの中のコメントとコミットメッセージも日本語でよい。識別子は英語にする。
- 全角文字と半角文字の間に、スペースを入れない。

設計の経緯は[docs/design-notes.md](docs/design-notes.md)にあります。

## ライセンス

[MIT](LICENSE)
