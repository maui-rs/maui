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
    # Generated projects run cargo metadata offline across all targets.
    rustup target add wasm32-wasip1 wasm32-unknown-unknown
    cargo fetch --locked
    # Reuse intermediate dependencies across the generated apps. Each app still
    # owns its final binaries, target directory and export directory.
    export CARGO_BUILD_BUILD_DIR="${RUNNER_TEMP:-$PWD/target}/maui-test-build"
fi

export MAUI_LEAK_DETECTION=1 RUST_LOG=info
if [[ "$RUNNER_OS" == Linux ]]; then
    cargo nextest run --locked "${packages[@]}" --no-fail-fast --no-tests=warn
    # A CLI-only selection has no library for Cargo to run doctests against.
    has_doctests=$(cargo metadata --locked --format-version 1 --no-deps |
        jq -r --args '
            any(.packages[];
                (.name | IN($ARGS.positional[])) and any(.targets[]; .doctest)
            )' -- "${packages[@]}")
    if [[ "$selection" == --workspace* || "$has_doctests" == true ]]; then
        cargo test --locked "${packages[@]}" --doc --no-fail-fast
    fi
else
    export MAUI_TEST_WINDOW_MANAGER=1
    cargo nextest run --locked "${packages[@]}" --tests --no-fail-fast --no-tests=warn
    if [[ "$RUNNER_OS" == Windows && "${MAUI_TEST_RUNNER:-}" == github-hosted ]]; then
        cargo test --locked -p maui_platform_windows --lib isolated_clipboard_round_trips -- --ignored
    fi
fi
