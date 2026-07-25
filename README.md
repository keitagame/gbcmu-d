# gb-emu — Rust製 Game Boy / Game Boy Color エミュレータ

CPU (LR35902 全命令), PPU (背景・ウィンドウ・スプライト、DMG/CGBパレット), APU (4ch), タイマー,
ジョイパッド, MBC0/1/2/3(RTC簡易対応)/5 を実装したエミュレータコアと、
CUI(ターミナル)・GUI(ウィンドウ)・Web(ブラウザ、2方式)の4種類のフロントエンドです。

## 構成

```
gb-emu/
  core/   ... gb-core: エミュレータ本体 (CPU/PPU/APU/MMU/カートリッジ等)
  cui/    ... gb-cui: crossterm を使ったターミナル版フロントエンド
  gui/    ... gb-gui: minifb + cpal を使ったウィンドウ版フロントエンド
  web/    ... gb-web: ブラウザ版(サーバー実行方式)。Rustサーバーがエミュレータを実行し
              WebSocketでフレーム/音声をストリーミング。追加ツール不要、このリポジトリを
              cloneしてすぐビルド・実行できる。
  wasm/   ... gb-wasm: ブラウザ版(WASM方式)。gb-core を wasm-bindgen でラップし、
              ブラウザ内で100%クライアントサイド実行。サーバー不要で静的ホスティング可能。
              ビルドには rustup + wasm32-unknown-unknown ターゲット + wasm-pack が必要
              (手順は wasm/README.md 参照)。
```

## ビルド

```sh
cargo build --release
```

生成物:
- `target/release/gb-cui`
- `target/release/gb-gui`
- `target/release/gb-web`

## 実行

### GUI版
```sh
./target/release/gb-gui path/to/game.gb
./target/release/gb-gui path/to/game.gbc --scale 4
```

### CUI版 (ターミナルで実行、トゥルーカラー対応端末推奨)
```sh
./target/release/gb-cui path/to/game.gb
```
半角セル内に上下2ピクセルを '▀' (半ブロック文字)の前景色/背景色で描画するため、
160x144のGB画面を 160x72 セルで表示します。24bitカラー対応ターミナル
(iTerm2, Windows Terminal, GNOME Terminal, Alacritty等)で綺麗に表示されます。

### Web版 (ブラウザで実行)
```sh
./target/release/gb-web --http-port 8080
# ブラウザで http://localhost:8080/ を開く
```
サーバー側(Rustネイティブプロセス)でエミュレータ本体を実行し、フレーム画像と音声サンプルを
WebSocket(既定では http_port+1、上の例では 8081)経由でブラウザへストリーミングします。
ROMファイルはブラウザ内の「ファイルを選択」でローカルの .gb/.gbc を選ぶとそのままアップロードされ、
サーバー側に保存されることなくメモリ上でのみ使用されます。複数タブ/複数人が同時に接続すると、
接続ごとに独立したエミュレータインスタンスが起動します。

オプション:
- `--http-port <PORT>` : HTTPサーバーのポート (既定 8080)
- `--ws-port <PORT>`   : WebSocketサーバーのポート (既定は http-port+1)
- `--bind <ADDR>`      : バインドアドレス (既定 0.0.0.0。LAN内の他端末からアクセスさせたい場合はそのままでOK)

## 操作方法 (共通)

| GB      | キー                     |
|---------|--------------------------|
| 十字キー | 矢印キー / WASD          |
| A       | K または Z               |
| B       | J または X               |
| START   | Enter                    |
| SELECT  | Space                    |
| 終了    | Esc (CUIは q でも可)     |

セーブデータ (バッテリーバックアップ付きカートリッジ) は ROM と同じディレクトリに
`<romname>.sav` として自動保存/読込されます。

## 実装範囲・既知の制限

- CPU: 公式命令セット全て (CB接頭辞含む) を実装。DAA・HALTバグ・タイマーのfalling-edge挙動なども再現。
- PPU: 背景/ウィンドウ/スプライト(8x8,8x16)、DMG 4階調パレット、CGB BGP/OBPカラーパレット、
  OAM DMA、CGB HDMA(汎用/HBlank)、VRAM/WRAMバンク切り替えに対応。
- APU: 矩形波2ch(スイープ・エンベロープ含む)、波形ch、ノイズchを実装し実際に音が鳴ります。
  ただし高精度なタイミング(APUのFIFOやDACの微妙な特性など)は簡略化しています。
- カートリッジ: MBC0(ROM only)/MBC1/MBC2/MBC3(RTCは簡易実装)/MBC5に対応。
- 対応していないもの: MBC6/7、赤外線通信、シリアル通信(スタブのみ)、GBカメラ等の特殊ハード。
- Web版はWebAssembly版ではなく、サーバー側でネイティブ実行したエミュレータをWebSocketで
  ストリーミングする方式です(この開発環境ではwasm32ターゲット用Rust標準ライブラリの
  取得ができなかったため)。そのぶんサーバーの負荷とネットワーク遅延の影響を受けます。
  ローカルで動かす分には体感遅延はほぼありません。セーブデータの永続化(.sav書き出し)は
  Web版では未実装です(CUI/GUI版のみ対応)。

## 動作確認

コア単体をライブラリ的に組み込んだ簡易スモークテストで、CPU/PPU/MMUのメインループが
クラッシュせずフレームを生成できることを確認済みです。実ROMでの完全なゲーム互換性は
継続的なテストが必要です(タイミング精度が要求されるゲームでは表示崩れの可能性があります)。
