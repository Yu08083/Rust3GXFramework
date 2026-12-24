# ライセンスと出典

## 方針

- 他のプロジェクトのコードは写さず、ファイル形式・番号・手順という「事実」だけを使って書いています
- **CTRPluginFramework のソースコード（`.cpp` と `.hpp`）は開いていません。** 読んだものは、下の表に全て書いてあります
- 書き方（`MenuEntry` や `Process` などの名前と役割）と機能は CTRPluginFramework に寄せてありますが、中身は全て新しく書いたものです
- 依存クレートはありません（ライブラリもビルドツールも）
- 新しいコードを加えるときも、この方針を守ってください。特に GPL のコード（Luma3DS や Azahar など）を写すと、0BSD では配布できなくなります

0BSD を選んだのは、著作権の放棄ではなく「無条件の許諾」だからです。日本では著作権を放棄できるかがはっきりしないので、放棄を宣言する形（CC0 や Unlicense）より確実だと考えました。

## 参照したもの

| 内容 | 出典 |
|---|---|
| 3GX の形式、ローダーの動作と通知、`plg:ldr` の命令、スレッドの停止方法、起動情報、コードのファイルの場所と形式 | [Luma3DS](https://github.com/LumaTeam/Luma3DS)（GPL-3.0）の公開ソース。2026-12-06 時点 |
| 3GX の形式 | [3gxtool](https://gitlab.com/thepixellizeross/3gxtool)（MIT 相当） |
| カーネル呼び出しの番号とレジスター、IPC の形式、サービス（`srv:` `hid:USER` `ir:rst` `fs:USER` `gsp::Gpu`）の命令、共有メモリの並び、本体の時計の読み方 | [libctru](https://github.com/devkitPro/libctru)（zlib）、[3dbrew](https://www.3dbrew.org) |
| LCD とボタンのレジスター | [3dbrew](https://www.3dbrew.org) |
| メモリの監視（`svcKernelSetState`）、例外を受け取る関数の登録場所と、渡されるデータの並び | [Luma3DS](https://github.com/LumaTeam/Luma3DS) の公開ソース、[libctru](https://github.com/devkitPro/libctru)、[3dbrew](https://www.3dbrew.org) |
| ARM の命令の形と意味 | ARM の公開資料（ARM Architecture Reference Manual）。答え合わせに [LLVM](https://llvm.org) と [Unicorn](https://www.unicorn-engine.org) を実行 |
| エミュレーターの見分け方と、実機との違い。テスト用のアプリの形式（NCCH） | [Azahar](https://github.com/azahar-emu/azahar)（GPL-3.0 以降、一部 MIT）の公開ソース。版 2127.1 |
| 関数の名前と使い方（`MenuEntry`、`Process::Read32`、`Keyboard`、`Hook` など） | 公開プラグインでの使用例: [NSMB2-Plugin](https://github.com/DarkFlare69/NSMB2-Plugin)、[Zelda-Ocarina-Of-Time-3D-Plugin](https://github.com/Nanquitas/Zelda-Ocarina-Of-Time-3D-Plugin)、[Vapecord-ACNL-Plugin](https://github.com/RedShyGuy/Vapecord-ACNL-Plugin/discussions/26) |
| CTRPF が持つ機能の一覧、背景画像とガイドのファイル名・大きさ、書き出しのファイル名 | [CTRPluginFramework](https://gitlab.com/thepixellizeross/ctrpluginframework) の README とライセンス文、フォルダーにあるファイルの名前、公開されている使用説明書「CTRPluginFramework - User Manual」 |
| アクションリプレイのコードの種類と動作 | 同じリポジトリの `Assets/ARCodesTypes.txt` |

CTRPluginFramework を検索で調べたとき、結果の抜粋に設定項目の名前がいくつか出ましたが、R3F では使っていません。

## 同梱しているもの

| 内容 | ライセンス |
|---|---|
| 漢字・英数字フォント（`crates/r3f/assets/*.bin`） | [東雲フォント](http://openlab.ring.gr.jp/efont/shinonome/) 0.9.11 を変換したもの。Public Domain（[原文](../crates/r3f/assets/LICENSE-shinonome.txt)） |

テストが使う [Unicorn](https://www.unicorn-engine.org)（GPL-2.0）、[LLVM](https://llvm.org)（Apache-2.0 WITH LLVM-exception）、[Azahar](https://azahar-emu.org)（GPL-3.0 以降）は、PC 上で呼び出すだけで同梱しておらず、プラグインにも入りません。

## できあがった .3gx に含まれるもの

Rust の標準ライブラリのうち `core`・`alloc`（MIT または Apache-2.0）と `compiler_builtins`（MIT および Apache-2.0 WITH LLVM-exception）の一部が、コンパイルされた形で入ります。これは Rust で作ったどのプログラムでも同じです。R3F 側の条件ではありませんが、完全に無条件にしたい場合は知っておいてください。
