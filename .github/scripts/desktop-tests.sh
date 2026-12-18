#!/usr/bin/env bash
set -euo pipefail

if [[ -n "$TEST_CRATES" ]]; then
    read -r -a changed <<< "$TEST_CRATES"
    selection="$(.github/scripts/test-packages.sh "${changed[@]}")"
else
    selection="$(.github/scripts/test-packages.sh)"
fi
read -r -a packages <<< "$selection"
echo "Testing $selection"
if [[ "$selection" == *"--workspace"* || "$selection" == *"-p maui_cli"* ]]; then
    # Generated projects run offline in the CLI tests.
    rustup target add wasm32-wasip1 wasm32-unknown-unknown
    cargo fetch --locked --target wasm32-wasip1 --target wasm32-unknown-unknown
fi

export MAUI_LEAK_DETECTION=1 RUST_LOG=info
if [[ "$RUNNER_OS" == Linux ]]; then
    cargo nextest run --locked "${packages[@]}" --no-fail-fast --no-tests=warn
    cargo test --locked "${packages[@]}" --doc --no-fail-fast
else
    export MAUI_TEST_WINDOW_MANAGER=1
    cargo nextest run --locked "${packages[@]}" --lib --bins --tests --no-fail-fast --no-tests=warn
    cargo test --locked -p maui_platform --features test-support --test native clipboard::
fi
