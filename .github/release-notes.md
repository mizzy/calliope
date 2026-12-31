CalliopeはmacOS用の日本語入力メソッドです。これは初期のビルドです。

**できること**: ローマ字からひらがな、Spaceでかな漢字変換（←→で文節を移り、Shift+←→で文節の長さを変え、Spaceか↑↓かクリックでその文節の候補を選び、Enterで確定、Escapeでひらがなに戻る）、Shift+Spaceで全角スペース。`?`や`!`などの記号は、打った時点で全角になります。半角にしたいときは、変換して記号の文節に移り、次の候補を選びます。大文字の英字を打つと、確定するまで、打った文字が半角のまま出ます（`Claude Code`）。この間は、SpaceもShift+Spaceも半角の空白になり、その前に打った仮名も含めて変換はできません。大文字のすぐ前に打ってあった記号は半角に戻ります（`(Claude)`。「、。ー！？」と閉じる括弧は除く）。Backspaceで大文字を全部消すと、ふつうのローマ字入力に戻ります。F6〜F10（またはControl+J、K、;、Lと、Control+'かControl+:）で、未確定の文字をひらがな、カタカナ、半角カタカナ、全角英数、半角英数に切り替えられます。押すと、5つの種類が、キーの案内つきで候補の先頭に出ます。ローマ字を1か所打ち間違えると、直した読みで変換します（`onegiashimasu`で「お願いします」）。直したことは候補の一覧の上に出て、BackspaceかEscapeで打ったとおりに戻せます。小文字の英字を混ぜると別の読みに直ることがあり、入力メニューの「打ち間違いを直す」でやめられます。絵文字も変換で出せます（「すし」で🍣。読みがぴったり同じ文節の候補の後ろに、10個まで）。使っているmacOSが描けない絵文字は、候補に出しません。入力メニューには、筆先と下線のアイコンが出ます。入力メニューの「ユーザー辞書…」で開く窓から、自分の語を登録、削除でき、次の変換から候補に出ます。語は`~/Library/Application Support/Calliope/user-dictionary.tsv`に入り、エディターで書いてもかまいません。非公開のgitのリポジトリを用意すると、ユーザー辞書を別のMacと合わせられます（使い方は[README](https://github.com/mizzy/calliope#別のmacと合わせる)）。かな漢字変換用の言語モデルzenzを自分で置くと、直前の文章に合わせて候補を並べ替えます（置き方は[README](https://github.com/mizzy/calliope#候補の並べ替え)）。学習は、まだありません。候補のパネルは、VoiceOverでは読み上げられません。

**辞書**: [Mozcのオープンソース辞書](https://github.com/google/mozc/tree/83e3c2bc7dd937cdfaeefc12dffce68a1e4a58bb/src/data/dictionary_oss)を変換したものが入っています。かな漢字変換に使います。ライセンスの文（Mozc、IPAdic/NAIST、ICOT、沖縄辞書）は、`Calliope.app/Contents/Resources/licenses/mozc/`にあります。絵文字の読みはMozcの絵文字データ（Unicode CLDR由来）で、Unicode License V3の文は`Calliope.app/Contents/Resources/licenses/unicode/`にあります。

**使っているRustの部品**: 変換サーバーに入っている部品（[Pyxis](https://github.com/mizzy/pyxis)、tokenizers、Onigurumaなど）とRustの標準ライブラリのライセンスの文は、`Calliope.app/Contents/Resources/licenses/rust/`にあります。候補を並べ替えるモデルzenzは入っていません。

**入れ方**: `Calliope.zip`を展開し、`Calliope.app`を`~/Library/Input Methods/`に移します。ログアウトとログインをしてから、システム設定 → キーボード → 入力ソースで「Calliope」を追加します。Apple Silicon専用、macOS 14以降です。

**公証を受けていません。** このアプリはad-hoc署名で、Appleの公証を受けていません。ブラウザーでダウンロードしたものには隔離の印が付き、Gatekeeperが開くのを止めます。このビルドを信頼する場合は、最初のログインの前に隔離の印を外してください。

```sh
xattr -dr com.apple.quarantine ~/Library/Input\ Methods/Calliope.app
```

ダウンロードしたファイルは、`shasum -a 256 -c Calliope.zip.sha256`で確かめられます。
