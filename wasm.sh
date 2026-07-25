#!/bin/sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack

cd gb-emu/wasm
wasm-pack build --target web --release --out-dir www/pkg

cd www
python3 -m http.server 8000
