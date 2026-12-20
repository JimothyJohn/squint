#!/bin/sh
# squint-core must build for the ESP32-S3 (std, esp-idf). This compiles the
# library only; nothing is linked, flashed or run.
set -eu
cd "$(dirname "$0")/.."
if ! rustup toolchain list | grep -q '^esp'; then
    echo "esp toolchain not installed (espup install)" >&2
    exit 1
fi
exec cargo +esp build -p squint-core --release \
    --target xtensa-esp32s3-espidf -Zbuild-std=std,panic_abort \
    --target-dir target/esp
