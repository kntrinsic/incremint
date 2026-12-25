# IncreMint

IncreMint は、ダウンロードの進捗を 3DS eShop 風のアニメーションで表示する CLI ツールです。`curl` や `wget` などのコマンドに加え、パイプ経由のデータ転送にも対応しています。

## 主な特徴
- **動的ターミナルサイズ対応**: フル（24行）⇄ コンパクト（14〜22行比例スケーリング）⇄ 1行表示（狭幅時）へ自動切替。描画失敗でダウンロードを止めない
- **3種類の色テーマ**: `truecolor`（`original` / 24-bit TrueColor） / `ansi256`（`original` 近似 256色） / `ansi16`（`terminal` / 端末 ANSI 16色パレット）
- **効果音（任意）**: `rodio` による WAV 非同期重ね鳴らし（`config.toml` または `--sfx-dir` で指定）
- **画面切替 & クリック開封**: `Tab` / `v` で「eShop 演出 ⇄ 元の出力」をリアルタイム切替。完了後のプレゼントをクリック（または `Enter`/`Space`）すると開封アニメーション後に消え、元の出力を表示して終了コードを透過

## 使い方
```sh
# デモ再生
incremint demo --duration 16
incremint demo --theme terminal --loop
incremint demo --rainbow --loop
incremint demo --size mini --align center

# コマンドのラップ
incremint -- curl -fL -o file.bin https://example.org/file.bin
incremint -- wget https://example.org/file.bin

# パイプフィルタ
curl -fsSL https://example.org/file.bin | incremint pipe --total 1048576 > file.bin
```

## 演出の横位置

`--align left`（既定）で左寄せ、`--align center` で中央寄せ、`--align right` で右寄せにできます。設定ファイルでは `[ui]` に `align = "center"` などと指定します。CLI の指定が優先されます。

対象は mini（最大39列）とフル（最大89列）の演出です。右寄せでは折り返しを防ぐため端末の最終列を空けます。ステータス行と元のコマンド出力の位置は変わりません。

## クレーンの登場パターン

4個ずつ5組の演出を開始時に抽選します。各組で上からの登場と左右同時の登場がそれぞれ5%、片側からの登場が90%です。片側からの登場は左から始まり、特殊演出を挟んでも左右交互に続きます。デモをループすると、左右の順番を引き継いで次の5組を抽選します。

## キャンディの形状

4個の組ごとに、90%の確率で全員が同じ形になり、10%の確率で1個ずつ独立に形を選びます。個別抽選でも同じ形が重なることがあります。この確率は固定です。形状は再生開始時に決まり、デモのループごとに再抽選します。配色や登場方向の抽選とは独立しています。

フル表示は5種類の形状から選びます。mini表示の候補は `incremint.toml` で変更できます。既定値は次の6文字です。

```toml
[mini]
shapes = ["■", "◆", "▲", "●", "★", "▼"]
```

空白を除く端末幅1セルの文字を1つ以上指定してください。候補は均等に抽選し、同じ文字を複数書いても1候補として扱います。`shapes = ["●"]` とすれば常に丸になります。端末で記号が2セル幅になる場合は、`["o", "+", "*"]` などの半角文字を使えます。

## キャンディの配色

`--rainbow` を付けると、キャンディの明るさと陰影を保ちながら色相を変えます。TrueColor と ANSI256 では20個を別々の色にし、ANSI16 では明るい有彩色6色を順に使います。デモのループごとに開始色が変わります。

常に有効にするには `incremint.toml` の `[ui]` に `rainbow = true` を設定します。`--no-rainbow` でその実行だけ既定の5色に戻せます。

## ビルドとテスト

```sh
cargo test --locked
cargo build --release --locked
```
