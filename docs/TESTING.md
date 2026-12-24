# テスト

実機がなくても、PC だけで確かめられます。

```
cargo test
cargo 3gx build tests/plugin R3F
python tests/emu/test_plugin.py
```

`tests/emu` には `pip install unicorn pillow` と、LLVM（`llvm-nm`）が要ります。ゲームの ROM は要りません。
どのテストも、名前の一部を渡すと、それを含むものだけを実行します（`python tests/emu/test_menu.py keyboard`）。
途中の画面は、一時フォルダーの `r3f` に画像で残ります。

| ファイル | 確かめること |
|---|---|
| `cargo test` | 命令の移設と逆アセンブル、検索、コードの解釈、設定の保存など、PC だけで動く部分 |
| `tests/emu/test_plugin.py` | 起動、メニューの開閉、フックと書き換え、終了や退避の通知、パニック |
| `tests/emu/test_r3f.py` | 配布する `R3F.3gx` が、そのまま使えるか |
| `tests/emu/test_menu.py` | お気に入り、設定の保存、ホットキー、文字の入力、背景画像 |
| `tests/emu/test_osd.py` | 画面に重ねる文字と図形。走査に間に合っているか |
| `tests/emu/test_input.py`・`test_files.py` | タッチやスライドパッド、SD カード |
| `tests/emu/test_codes.py`・`test_tools.py`・`test_search.py` | アクションリプレイ、書き出し、スクリーンショット、メモリ検索 |
| `tests/emu/test_viewer.py`・`test_analysis.py` | メモリビューア、名前、参照の検索、ポインター検索、文字の検索、見張り |
| `tests/emu/test_probe.py`・`test_debugger.py` | 命令への割り込み、実行の記録、停止と1命令ずつの実行 |
| `tests/emu/test_watch.py` | メモリの監視と、CPU の例外の受け取り。Luma3DS の公開ソースと資料のとおりに真似たもの |
| `tests/emu/test_memory.py` | メモリが足りなくなりやすい使い方をしても、止まらず、ファイルも失わないか |
| `tests/emu/test_routines.py` | アセンブリで書いた `memcpy` など |
| `tests/emu/test_mash.py [番号] [回数]` | でたらめに操作し続けても落ちず、画面が元に戻るか |

## 他の実装との突き合わせ

R3F と同じ理解に基づいて作ったテストだけでは、理解そのものの間違いに気づけません。そこで、別の人たちが作ったものとも比べています。

- `python tests/disassembler.py [個数] [乱数の種]` — 逆アセンブラの結果を LLVM（`llvm-mc`）と比べます
- `python tests/instructions.py [個数] [乱数の種]` — 命令の行き先と、読み書きするメモリの計算を、Unicorn で実行した結果と比べます
- `AZAHAR=<実行ファイル> python tests/azahar/test_azahar.py` — エミュレーター [Azahar](https://azahar-emu.org) の上で、テスト用の小さなゲームとプラグインを動かします。Linux、`Xvfb`、`pip install python-xlib` が要ります
