# gb-emu — Rust製 Game Boy / Game Boy Color エミュレータ

CPU (LR35902 全命令), PPU (背景・ウィンドウ・スプライト、DMG/CGBパレット), APU (4ch), タイマー,
ジョイパッド, MBC0/1/2/3(RTC簡易対応)/5 を実装したエミュレータコアと、
CUI(ターミナル)・GUI(ウィンドウ)の2種類のフロントエンドです。

## 構成

```
gb-emu/
  core/   ... gb-core: エミュレータ本体 (CPU/PPU/APU/MMU/カートリッジ等)
  cui/    ... gb-cui: crossterm を使ったターミナル版フロントエンド
  gui/    ... gb-gui: minifb + cpal を使ったウィンドウ版フロントエンド
```

## ビルド

```sh
cargo build --release
```

生成物:
- `target/release/gb-cui`
- `target/release/gb-gui`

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

## 動作確認

コア単体をライブラリ的に組み込んだ簡易スモークテストで、CPU/PPU/MMUのメインループが
クラッシュせずフレームを生成できることを確認済みです。実ROMでの完全なゲーム互換性は
継続的なテストが必要です(タイミング精度が要求されるゲームでは表示崩れの可能性があります)。
