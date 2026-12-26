#!/usr/bin/env bash
# Builds HarborRust.exe into app/ (or into the folder you name)
set -e; cd "$(dirname "$0")"; OUT="${1:-app}"; source ./env.sh
cargo +stable-x86_64-pc-windows-msvc build --release --message-format short
mkdir -p "$OUT"; cp target/x86_64-pc-windows-msvc/release/HarborRust.exe "$OUT/"
