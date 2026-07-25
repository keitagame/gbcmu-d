# gb-wasm — ブラウザ内で直接動くWASM版

`gb-core` を `wasm-bindgen` でラップし、**サーバー不要**でブラウザのWebAssemblyだけで
動かすためのクレートです。前提として **rustup が使える環境**(このコード生成に使った
サンドボックスではネットワーク制限のため wasm32 標準ライブラリを取得できませんでした)
で以下の手順を実行してください。

## 1. 前提ツールの導入

```sh
# rustupが未導入なら
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# wasm32ターゲットを追加
rustup target add wasm32-unknown-unknown

# wasm-bindgen用CLI (JSバインディング生成 + パッケージ化)
cargo install wasm-pack
```

## 2. ビルド

このディレクトリ (`wasm/`) で実行します。

```sh
cd wasm
wasm-pack build --target web --release --out-dir www/pkg
```

成功すると `wasm/www/pkg/` に以下が生成されます:
- `gb_wasm.js` (JSグルーコード、ES Module)
- `gb_wasm_bg.wasm` (本体)
- `gb_wasm.d.ts` (型定義、任意)

`www/index.html` はこの `pkg/gb_wasm.js` を `import` するようになっているので、
そのまま静的ファイルとして配信すれば動きます。

## 3. ローカルで確認

ブラウザの `file://` からは ES Module / wasm の fetch が CORS で弾かれるため、
簡易HTTPサーバー経由で開いてください。

```sh
cd www
python3 -m http.server 8000
# ブラウザで http://localhost:8000/ を開く
```

## 仕組み

- `src/lib.rs` が `#[wasm_bindgen]` で `WebGameBoy` 構造体を公開:
  - `new(rom: &[u8], sample_rate: u32)` — ROMバイト列からインスタンス生成
  - `run_frame()` — 1フレーム(約1/59.7秒)分実行
  - `set_joypad(...)` — 8ボタンの状態を設定
  - `framebuffer_ptr()` / `framebuffer_len()` — RGBA8888フレームバッファへの
    生ポインタを返す。JS側は `wasmMemory.buffer` 上に `Uint8ClampedArray` の
    ビューを張ることで**コピー無し**でCanvasに描画できます (`www/index.html` 参照)。
  - `drain_audio()` — 前回呼び出し以降に生成された音声サンプル (interleaved
    stereo f32) を `Float32Array` として返す。JSは `AudioContext` の
    `createBuffer`/`createBufferSource` で再生します。
  - `save_ram()` / `load_ram()` — カートリッジRAM(セーブデータ)の入出力。
    `www/index.html` では `localStorage` に base64 で保存/復元する簡易実装例を
    入れています。

- メインループはJS側の `requestAnimationFrame` で駆動します。ブラウザのvsyncに
  同期するため、CUI/GUI版のような明示的なフレームペーシング(sleep)は不要です。

## 配布・デプロイ

`www/` ディレクトリ(`index.html` + ビルド後の `pkg/`)がそのまま静的サイトです。
GitHub Pages, Cloudflare Pages, Netlify, S3+CloudFront などどこでもホスティング可能です。
サーバーサイドの処理は一切不要になります(`web/` にあるWebSocketストリーミング版とは異なり、
エミュレータは100%クライアントのブラウザ内で完結します)。

## 既知の注意点

- `wasm-bindgen` のバージョンは `wasm-pack` が生成するJSと `Cargo.toml` の
  `wasm-bindgen` クレートのバージョンが一致している必要があります。`wasm-pack`
  インストール後にビルドエラーが出る場合は `cargo update -p wasm-bindgen` を
  試すか、`wasm-pack --version` に対応するバージョンを `Cargo.toml` で固定してください。
- 音声はブラウザの自動再生ポリシーにより、ユーザー操作(ボタンクリック等)なしには
  再生できません。`www/index.html` の「サウンド有効化」ボタンで `AudioContext` を
  resumeしてから再生されるようにしています。
- 大きいROM(特にMBC5でRAMバンク数が多いもの)は `localStorage` のサイズ上限
  (ブラウザにより5〜10MB程度)にセーブデータが収まらない可能性があります。
  その場合は `IndexedDB` に切り替えることを推奨します。
