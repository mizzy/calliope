CalliopeはmacOS用の日本語入力メソッドです。まだ初期のビルドです。

## v0.1.0からの主な変更

v0.1.0は、ローマ字からひらがなを確定できるだけでした。この版から、かな漢字変換ができます。

- **かな漢字変換**: Spaceで変換します。文節を移る（←→）、文節の長さを変える（Shift+←→）、候補を選ぶ（Space、↑↓、クリック）ができます。
- **記号**: `?`や`!`などは、打った時点で全角になります。変換すると、半角も選べます。
- **英字**: 大文字で始めると、確定するまで半角のまま打てます（`Claude Code`）。
- **文字の種類の切り替え**: F6〜F10で、ひらがな、カタカナ、半角カタカナ、全角英数、半角英数に替えられます。Controlのキーでもできます。
- **絵文字**: 変換の候補に出ます（「すし」で🍣）。
- **ユーザー辞書**: 入力メニューの「ユーザー辞書…」で、自分の語を登録できます。非公開のgitのリポジトリを使うと、別のMacと合わせられます（[使い方](https://github.com/mizzy/calliope#別のmacと合わせる)）。
- **打ち間違いを直す**: ローマ字を1か所打ち間違えても、直した読みで変換します（`onegiashimasu`で「お願いします」）。直したことは候補の上に出ます。BackspaceかEscapeで、打ったとおりに戻せます。
- **候補の並べ替え**: 言語モデルzenzを自分で置くと、直前の文章に合う候補を先頭に出します。
- **アイコン**: 入力メニューとアプリにアイコンが付きました。

操作の細かい決まりは[README](https://github.com/mizzy/calliope#いまできること)にあります。

## 並べ替えにはモデルが要ります

**モデル（約74 MB）は、このアプリに入っていません。** 置かなければ、辞書だけで変換します。置き方は[README](https://github.com/mizzy/calliope#候補の並べ替え)にあります。計算はそのMacの中だけで行い、文字を外に送りません。モデルを置くと、メモリを約330 MB多く使います。

## 知られている弱点

- 小文字の英字を日本語に混ぜて変換すると、打ち間違いとみなして別の読みに直すことがあります（`urlwookuru`が「うろをおくる」）。英字は大文字で始めて打ってください。入力メニューの「打ち間違いを直す」で、この機能をやめられます。
- 並べ替えが400ミリ秒で間に合わないと、辞書の順の候補を出します。同じ文でも、並べ替わるときと並べ替わらないときがあります。
- Macの負荷が高いときなどは、並べ替えを待つため、候補が出るまで最大で約400ミリ秒かかります。待っている間にEnterを押すと、変換前のひらがなが確定します。
- Slackで、最初の文字が2重に入ることがありました（[#43](https://github.com/mizzy/calliope/issues/43)）。原因の1つは直しましたが、まだ起きるかもしれません。
- 開発用の`make install`でアプリを入れ替えた直後に、Command+Spaceでの入力ソースの切り替えが効かなくなったことが、1回ありました。原因は分かっていません。ログアウトとログインで戻りました。下の「入れ方」のとおり、置き換えのあとにログアウトとログインをしてください。
- 変換した内容の学習は、まだありません。
- 候補の一覧は、VoiceOverでは読み上げられません。

## 入れ方と中身

**辞書**: [Mozcのオープンソース辞書](https://github.com/google/mozc/tree/83e3c2bc7dd937cdfaeefc12dffce68a1e4a58bb/src/data/dictionary_oss)を変換したものが入っています。かな漢字変換に使います。ライセンスの文（Mozc、IPAdic/NAIST、ICOT、沖縄辞書）は、`Calliope.app/Contents/Resources/licenses/mozc/`にあります。絵文字の読みはMozcの絵文字データ（Unicode CLDR由来）で、Unicode License V3の文は`Calliope.app/Contents/Resources/licenses/unicode/`にあります。

**使っているRustの部品**: 変換サーバーに入っている部品（[Pyxis](https://github.com/mizzy/pyxis)、tokenizers、Onigurumaなど）とRustの標準ライブラリのライセンスの文は、`Calliope.app/Contents/Resources/licenses/rust/`にあります。候補を並べ替えるモデルzenzは入っていません。

**入れ方**: `Calliope.zip`を展開し、`Calliope.app`を`~/Library/Input Methods/`に移します。ログアウトとログインをしてから、システム設定 → キーボード → 入力ソースで「Calliope」を追加します。前の版を使っているときは、`Calliope.app`を置き換えてから、ログアウトとログインをします。Apple Silicon専用、macOS 14以降です。

**公証を受けていません。** このアプリはad-hoc署名で、Appleの公証を受けていません。ブラウザーでダウンロードしたものには隔離の印が付き、Gatekeeperが開くのを止めます。このビルドを信頼する場合は、最初のログインの前に隔離の印を外してください。

```sh
xattr -dr com.apple.quarantine ~/Library/Input\ Methods/Calliope.app
```

ダウンロードしたファイルは、`shasum -a 256 -c Calliope.zip.sha256`で確かめられます。
