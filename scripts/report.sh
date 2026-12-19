#!/bin/sh
# Hit rates per symbology and per preprocessing pass over the fixture set.
# Exits 2 if any decoded value contradicts fixtures/expected.
set -eu
cd "$(dirname "$0")/.."
set -- fixtures/images/*
if [ ! -e "$1" ]; then
    echo "no images in fixtures/images yet" >&2
    exit 1
fi
exec ./target/release/squint file --report "$@"
