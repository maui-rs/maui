#!/usr/bin/env bash
# Compile a C consumer against the public header and load the library just built.
set -euo pipefail
cargo build --locked -p maui_ffi
lib="$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)"
cc -std=c11 -Wall -Werror -Icrates/interop/maui_ffi/include \
    crates/interop/maui_ffi/tests/abi.c -L"$lib" -lmaui_ffi -Wl,-rpath,"$lib" -o "$lib/maui-abi"
"$lib/maui-abi"
