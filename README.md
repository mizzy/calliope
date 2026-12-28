# Calliope

macOS用の日本語入力メソッド（IME）です。自作のLLM推論エンジン[Pyxis](https://github.com/mizzy/pyxis)と組み合わせることを目指しています。

名前は、ギリシャ神話で弁舌と叙事詩をつかさどるムーサ、[カリオペ](https://ja.wikipedia.org/wiki/カリオペー)から取りました。

## いまできること

- ローマ字を打つと、ひらがなが未確定の文字として出る
- Enterで確定、Backspaceで1つ削除、Escapeで取り消し
- Shift+Spaceで全角スペース（U+3000）を入れる。未確定の文字があれば、確定してから入れる
- Spaceは、未確定の文字がなければ半角スペースを入れる。未確定の文字があるときは何もしない（かな漢字変換のために空けてある）

IMEからのかな漢字変換は、まだ使えません。Pyxisも、まだ使っていません。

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

バイナリ辞書はv2です。[形式の定義](calliope-dict/src/lib.rs)に従い、接続行列の直後に品詞IDごとの分類を1バイトずつ格納します。`id.def`からBOS/EOS、語彙指定のない一般名詞、サ変名詞、その他の自立名詞、する動詞、その他の自立語、接頭詞、付属語、記号に分類します。サ変名詞は`名詞,サ変接続`、する動詞は`動詞,自立`かつ5番目の活用型が`サ変・スル`の品詞です。未知語には`名詞,一般,*,*,*,*,*`だけを使い、該当IDは必ず1件必要です。その他の`名詞,一般,…`はその他の自立名詞に分類します。v1の辞書や品詞分類の更新前に作った辞書は再ビルドしてください。

## サーバーのかな漢字変換

[calliope-convert](calliope-convert/src/lib.rs)が辞書の前方一致検索でラティスを作り、単語コストと接続コストの合計が小さい順に、表記の重複を除いたN-bestを返します。BOS/EOSの品詞IDは0です。全位置にコスト1,000,000の1文字の未知語を置き、辞書にない部分もそのまま通します。LLMは使いません。

JSON-RPCの`convert`を呼び出せます。

```json
{"jsonrpc":"2.0","id":1,"method":"convert","params":{"reading":"にほんごをにゅうりょくする","limit":10}}
```

|引数|条件|
|---|---|
|`reading`|必須の文字列。最大200Unicodeスカラー値。空文字列なら候補も文節も空|
|`boundaries`|省略可。読みの先頭から数えたUnicodeスカラー値の位置を、狭義単調増加の整数配列で指定。0と読みの長さは含めない。指定時は語が境界をまたがず、文節も指定どおりに分かれる。空配列なら全文で1文節|
|`limit`|省略時は10。1〜100の整数|

結果の`candidates`は全文の候補、`segments`は文節ごとの`reading`と`candidates`です。境界を省略すると、自立語・接頭詞・記号の前で分けます。ただし接頭詞の直後、自立名詞が続く場合、サ変名詞にする動詞が続く場合は分けません。Mozcの`segmenter.def`は同梱せず、簡易な規則で分割します。

文節の候補は隣の文節を考慮せず、BOS/EOSで独立に評価します。全文の最良経路で使った表記を先頭に置き、文節単独のN-bestを重複を除いて続け、`limit`件に切り詰めます。`limit`が2以上で読みが含まれていなければ、空き枠に追加するか末尾を読みで置き換えます。`limit=1`では最良経路の表記だけを返します。全文・文節とも候補数は常に`limit`件までです。

引数が不正なら`-32602`、辞書が未ロードなら`-32000`を返します。[変換例と既知の不一致](calliope-convert/tests/examples.rs)は`CALLIOPE_DICTIONARY_PATH`を指定した`cargo test --offline --locked -- --include-ignored`で確認できます。

## リリースの出し方

`Info.plist`の版を上げてマージし、それと同じ版のタグ`vX.Y.Z`をpushします。Releaseワークフローがビルドとad-hoc署名を行い、`Calliope.zip`とそのSHA-256を公開します。リリースを公開するのは、このワークフローだけです。

## 開発の決まり

- README、設計メモ、issue、PR、リリースノートなどの文書は、日本語で書く。コードの中のコメントとコミットメッセージも日本語でよい。識別子は英語にする。
- 全角文字と半角文字の間に、スペースを入れない。

設計の経緯は[docs/design-notes.md](docs/design-notes.md)にあります。

## ライセンス

[MIT](LICENSE)
