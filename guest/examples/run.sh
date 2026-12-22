#! /usr/bin/env bash
# usage: guest/examples/run.sh <example>
set -e
cd "$(dirname "$0")/$1"
cargo build --target wasm32-unknown-unknown
cp "../../target/wasm32-unknown-unknown/debug/$1.wasm" ~/.local/share/wasm_os/boot.wasm
cd ../../..
cargo run -p blaze_64_pc
