#! /usr/bin/env bash
# usage: guest/examples/run.sh <example>
set -e
guest="$(cd "$(dirname "$0")/.." && pwd)"
data="${XDG_DATA_HOME:-$HOME/.local/share}/blaze_64"

cd "$guest"
cargo build
mkdir -p "$data"
# every example is copied so that one program can spawn another
for example in examples/*/; do
    name="$(basename "$example")"
    cp "target/wasm32-unknown-unknown/debug/$name.wasm" "$data/"
done
[ "$1" = boot ] || cp "$data/$1.wasm" "$data/boot.wasm"

cd ..
cargo run -p blaze_64_pc
