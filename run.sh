#!/bin/sh
set -eu
cd -- "$(dirname -- "$0")"
exec cargo run --locked --manifest-path tool/Cargo.toml -- "$@"

