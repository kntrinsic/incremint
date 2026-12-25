# IncreMint

IncreMint は、ダウンロードの進捗を 3DS eShop 風のアニメーションで表示する CLI ツールです。`curl` や `wget` などのコマンドに加え、パイプ経由のデータ転送にも対応しています。

元のコマンドの標準出力と終了コードをそのまま透過し、描画は `stderr` 側で行います。ターミナルの描画エラーでダウンロード処理が止まることはありません。

## 主な特徴

- **動的サイズ対応**: ターミナルサイズに応じて `full`（24 行・最大 89 列）⇄ `mini`（5 行・最大 39 列）⇄ 1 行表示へ自動切替
- **3 種類の色テーマ + レインボー**: `truecolor`（`original`） / `ansi256`（`256`） / `ansi16`（`terminal` / `16`）。`--rainbow` で陰影を保ったまま色相を変更可能
- **画面切替・クリック開封**: 実行中に `Tab` / `v` で「eShop 演出 ⇄ 元の出力」を切替可能。完了後のプレゼントをクリック（または `Enter` / `Space`）すると開封アニメーション後に元の出力を表示
- **効果音（任意）**: `rodio` による WAV の非同期重ね鳴らしに対応

## 使い方

### デモ再生

```sh
# 既定（縦幅 25 行以上なら full、未満なら mini）
incremint demo --duration 20.5

# テーマ・サイズ・横位置・レインボーの指定
incremint demo --theme ansi16 --loop
incremint demo --size mini --align center --loop
incremint demo --rainbow --loop
```

### コマンドのラップ

`--` の後に実行するコマンドを指定します。IncreMint のオプションは `--` の前に置きます。

```sh
incremint -- curl -fL -o file.bin https://example.org/file.bin
incremint -- wget https://example.org/file.bin
```

### パイプフィルタ

`stdin` から `stdout` へデータをそのまま流しながら進捗を表示します。

```sh
curl -fsSL https://example.org/file.bin | incremint pipe --total 1048576 > file.bin
```

## 操作方法

| 入力 | 動作 |
|---|---|
| `Tab` / `v` | eShop 演出と元のコマンド出力をリアルタイム切替 |
| 左クリック（プレゼント上） / `Enter` / `Space` | 完了後のプレゼントを開封して元の出力へ移行 |
| `Ctrl+C` | ダウンロード中止（開封待ち・開封中は演出をスキップして終了） |

## CLI オプション

設定ファイルより CLI オプションが優先されます。

```text
incremint [OPTIONS] -- <COMMAND> [ARG ...]
incremint [OPTIONS] pipe [--total <BYTES>]
incremint [OPTIONS] demo [--loop] [--duration <SECS>]
```

| オプション | 既定値 | 説明 |
|---|---|---|
| `--config <PATH>` | 自動探索 | TOML 設定ファイルのパスを明示指定 |
| `--ui <auto\|line\|off>` | `auto` | 表示モード（`auto`: TUI、`line`: 1 行、`off`: 非表示） |
| `--theme <truecolor\|ansi256\|ansi16>` | `truecolor` | 色パレット（別名: `original`, `256`, `terminal`, `16`） |
| `--rainbow` | off | キャンディの明るさと陰影を保ったまま色相を変更 |
| `--no-rainbow` | on | 既定の 5 色に戻す |
| `--size <auto\|full\|mini>` | `auto` | 表示サイズ（`auto` は縦幅 25 行未満で `mini`） |
| `--align <left\|center\|right>` | `left` | 演出の横位置（ステータス行と元の出力は左寄せのまま） |
| `--view <eshop\|raw>` | `eshop` | 初期表示ビュー |
| `--click-to-open` | on | 梱包完了後、クリックまたは `Enter`/`Space` まで待機 |
| `--no-wait-click` | off | 梱包完了後、待機せずそのまま終了 |
| `--auto-open <SECS>` | `0` | 指定秒数後に自動開封（`0` で無効） |
| `--no-final-animation` | off | 完了後のキャッチアップ・梱包アニメーションを省略 |
| `--sfx-dir <DIR>` | なし | 指定ディレクトリの WAV 効果音を有効化 |
| `--no-sfx` | - | 効果音を無効化 |
| `--total <BYTES>` | なし | `pipe` サブコマンド用の総バイト数 |
| `--loop` | off | `demo` を `Ctrl+C` まで繰り返し再生 |
| `--duration <SECS>` | `20.5` | `demo` 1 周あたりの秒数 |
| `-h`, `--help` | - | ヘルプを表示 |

## 設定ファイル

次の順番で最初に見つかったファイルを自動で読み込みます。`--config <PATH>` で明示指定も可能です。

1. `./incremint.toml`
2. Windows: `%APPDATA%\incremint\config.toml`
3. Linux / WSL / macOS: `$XDG_CONFIG_HOME/incremint/config.toml`（未設定時は `~/.config/incremint/config.toml`）

テンプレートは [config.example.toml](config.example.toml) を参照してください。

```toml
[ui]
mode = "auto"                # auto | line | off
theme = "truecolor"          # truecolor (original) | ansi256 (256) | ansi16 (terminal / 16)
rainbow = false              # true で色相変化を有効化
size = "auto"                # auto | full | mini
align = "left"               # left | center | right
initial_view = "eshop"       # eshop | raw
click_to_open = true
auto_open_seconds = 0.0      # 0.0 で自動開封なし
no_final_animation = false
fast_finish_max_secs = 1.8

[mini]
# 各候補は空白を除く端末幅 1 セルの 1 文字（1 つ以上必須）
shapes = ["■", "◆", "▲", "●", "★", "▼"]

[audio]
enabled = false
volume = 0.8                 # 0.0 〜 1.0
# sfx_dir = "path/to/sfx"
```

## 演出の詳細

### 表示サイズと横位置

- **`full`**: 24 行（半ブロック描画、最大 89 列）。端末の縦幅が 25 行以上のときに使用
- **`mini`**: 5 行（Unicode 罫線＋ 8 段階ブロック `▁▂▃▄▅▆▇█`、最大 39 列）。縦幅 6〜24 行で使用
- **1 行表示**: 端末が `20列 × 6行` 未満の場合の自動フォールバック
- **`--align`**: `left` / `center` / `right` を指定可能。`right` では自動折り返しを防ぐため最終列を空けます

### 実際の進捗とクレーンの動き

受信バイト数か進捗率が前回の最高値を超えると、クレーンが登場します。途中で転送が止まっても、キャンディを 4 個落として退場します。4 個目の着地以降に進捗がなければ、次の組は画面外で待機します。

液面はキャンディの着地時に、進捗率を 5% 刻みで切り捨てた高さまで上がります。例えば 4% では変わらず、次の着地までに 17% に進めば 15% まで上がります。総量が不明でも受信量が増えればクレーンは動きます。進捗率が分からない場合、液面は成功が確定するまで据え置きます。

成功時は残りの演出を早送りし、液面が満杯になる前に最後の着地が済んでいれば、もう 1 組登場してから梱包します。

### クレーンの登場パターン

キャンディ 4 個を 1 組として、5 組ずつ演出を抽選します。各組で「上からの登場」と「左右同時の登場」がそれぞれ 5%、「片側からの登場」が 90% です。片側からの登場は左から始まり、特殊演出や再抽選を挟んでも左右交互に続きます。

### キャンディの形状と配色

- **形状抽選**: 4 個の組ごとに、90% で全員同じ形、10% で 1 個ずつ独立に抽選します。
  - `full`: 5 種類の形状（角丸四角・ハート・三角・ドーナツ・ダイヤ）
  - `mini`: `[mini] shapes` に指定した 1 セル幅文字から均等抽選（重複指定は 1 候補扱い。環境によって記号が 2 セル幅になる場合は `["o", "+", "*"]` などの半角文字に変更できます）
- **レインボー配色（`--rainbow`）**: 元の明るさと陰影を保ちながら色相を変えます。`truecolor` / `ansi256` では 20 個を別々の色にし、`ansi16` では明るい有彩色 6 色を順に使用します。

### 効果音（WAV）

`sfx_dir` で指定したディレクトリに以下のいずれかのファイル名で WAV を置くと再生されます。

| イベント | 候補ファイル名 |
|---|---|
| `slide_in_right` | `0032 SE_CRANE_SLIDE_TO_RIGHT_IN_LEFT.wav` / `SE_CRANE_SLIDE_TO_RIGHT_IN_LEFT.wav` / `slide_in_right.wav` / `slide.wav` |
| `chain_right` | `0033 SE_CRANE_SLIDE_TO_RIGHT_IN_CENTER.wav` / `SE_CRANE_SLIDE_TO_RIGHT_IN_CENTER.wav` / `chain_right.wav` / `chain.wav` |
| `slide_out_right` | `0034 SE_CRANE_SLIDE_TO_RIGHT_IN_RIGHT.wav` / `SE_CRANE_SLIDE_TO_RIGHT_IN_RIGHT.wav` / `slide_out_right.wav` / `slide.wav` |
| `slide_in_left` | `0035 SE_CRANE_SLIDE_TO_LEFT_IN_RIGHT.wav` / `SE_CRANE_SLIDE_TO_LEFT_IN_RIGHT.wav` / `slide_in_left.wav` / `slide.wav` |
| `chain_left` | `0036 SE_CRANE_SLIDE_TO_LEFT_IN_CENTER.wav` / `SE_CRANE_SLIDE_TO_LEFT_IN_CENTER.wav` / `chain_left.wav` / `chain.wav` |
| `slide_out_left` | `0037 SE_CRANE_SLIDE_TO_LEFT_IN_LEFT.wav` / `SE_CRANE_SLIDE_TO_LEFT_IN_LEFT.wav` / `slide_out_left.wav` / `slide.wav` |
| `drop` | `0043 SE_CANDY_DROP.wav` / `drop.wav` |
| `wrap` | `0044 SE_WRAPPING.wav` / `wrap.wav` |
| `complete` | `0045 SE_DOWNLOAD_COMPLETE.wav` / `complete.wav` |

## 対応ツール一覧

コマンド名から自動でアダプターを選択します。

| 対象 | 判定名 | 進捗の取得 |
|---|---|---|
| `curl` | `curl` | 進捗バー／出力の解析 |
| `wget` / `wget2` | `wget`, `wget2` | 進捗行の解析 |
| Internet Archive CLI | `ia`, `internetarchive` | `tqdm` 進捗行の解析 |
| `aria2` | `aria2c`, `aria2` | 進捗行の解析 |
| `yt-dlp` | `yt-dlp`, `ytdlp`, `youtube-dl` | パーセント行の解析 |
| その他 | 汎用フォールバック | 0〜100% 表記の抽出 |
| パイプ | `pipe` | 通過バイト数（`--total` 指定時） |

## ビルドとテスト

```sh
cargo test --locked
cargo build --release --locked
```

## 免責事項

本ツールは個人制作の非公式プロジェクトであり、任天堂株式会社とは一切関係ありません。
