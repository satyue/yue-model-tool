#!/bin/sh
# 編譯（release）後前台執行；之後瀏覽器開 http://127.0.0.1:7878
set -e
cd "$(dirname "$0")"
cargo build --release
exec ./target/release/yue-model-tool
