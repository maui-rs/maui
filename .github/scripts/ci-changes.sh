#!/usr/bin/env bash
# Decide which CI jobs a change needs.
#
# Reads NUL-separated changed paths on stdin and prints `job=true|false` lines
# for run_tests.yml and check_docs.yml. Pass `--all` to request every job.
#
# A path that no rule recognizes requests every job, so new files and
# directories are checked in full until they are classified here.
set -euo pipefail

native_linux=false     # tests, Clippy, doctests and API docs on Linux
native_macos=false     # tests and Clippy on macOS
native_windows=false   # tests and Clippy on Windows
miri=false      # Miri on the scheduler
deps=false      # cargo-shear, license checks and dependency review
scripts=false   # script and workflow linters (ShellCheck, actionlint, zizmor)
linux=false     # window tests and isolated backend checks
web=false
guide_host=
testing_guide=false

# The crates whose tests the native jobs run, by their directory names
# in `crates/<group>/` and `tools/`, along with the crates that depend on them. A change outside crate
# sources tests the whole workspace.
test_crates=()
test_workspace=false

all() {
    testing_guide=true
    miri=true deps=true scripts=true test_workspace=true
    natives
    platforms
}

natives() {
    native_linux=true native_macos=true native_windows=true
}

platforms() {
    linux=true web=true
}

classify() {
    local path="$1"
    local backend=

    case "$path" in
        LICENSE | */LICENSE) deps=true; return ;;
        docs/demos/*/Cargo.toml) deps=true ;;
        docs/*) ;;
        Cargo.toml | Cargo.lock | */Cargo.toml | */Cargo.lock) deps=true ;;
        LICENSE-* | */LICENSE-* | script/licenses/* | script/check-licenses) deps=true ;;
    esac

    case "$path" in
        .github/* | script/* | *.sh) scripts=true ;;
    esac

    case "$path" in
        # The site and docs have their own workflows.
        docs/*) ;;
        .github/workflows/check_docs.yml | .github/workflows/deploy_docs.yml) ;;

        crates/foundation/maui_scheduler/*) miri=true; natives; platforms ;;

        # Manifests and build scripts are resolved and compiled on every
        # host, even for a crate whose source is gated to one platform.
        crates/*/Cargo.toml | crates/*/build.rs | tools/*/Cargo.toml | tools/*/build.rs) natives; platforms ;;

        # These backends are gated at the crate root, so their source only
        # reaches the hosts and integration tests that compile it.
        crates/platforms/maui_platform_linux/*) native_linux=true linux=true ;;
        crates/platforms/maui_platform_windows/* | crates/renderers/maui_renderer_d3d11/*) native_windows=true backend=windows ;;
        crates/platforms/maui_platform_macos/* | crates/platforms/maui_platform_apple/* | crates/renderers/maui_renderer_metal/*) native_macos=true backend=macos ;;

        # The iOS simulator smoke runs in daily.yml instead of on pull requests.
        crates/platforms/maui_platform_ios/*) backend=ios ;;
        .github/workflows/daily.yml | .github/scripts/ios-simulator-smoke.sh) ;;

        # The visual tests run in visual.yml instead of on pull requests, but
        # Clippy still checks the crate on every host.
        tools/maui_visual_tests/* | tools/maui_bench_metrics/*) natives ;;
        .github/workflows/visual.yml | .github/scripts/visual-*.sh) ;;

        # These backends also compile on the native hosts.
        crates/renderers/maui_renderer_wgpu/*) natives; linux=true web=true ;;
        crates/platforms/maui_platform_web/* | crates/platforms/maui_platform_mp_wechat/* | crates/renderers/maui_renderer_webgl/*) natives; web=true ;;

        # Desktop tests also need the Linux display sessions.
        crates/platforms/maui_platform/tests/native/* | crates/platforms/maui_platform/tests/lifecycle/* | crates/platforms/maui_platform/tests/desktop/*) natives; linux=true ;;
        crates/*/examples/* | crates/*/tests/* | crates/*/benches/*) natives ;;

        # Every other crate is shared by all platforms.
        crates/*) natives; platforms ;;

        # Agent instructions and skills are not built or tested.
        .agents/* | .claude/*) ;;

        # Only `style` reads these, and it always runs.
        rustfmt.toml | .config/typos.toml | .gitignore | script/check-todos) ;;
        clippy.toml) natives; test_workspace=true ;;

        # Scripts that CI runs request the jobs that run them. Any other
        # script only needs the script linters, requested above.
        script/setup-sccache | script/setup-sccache.ps1) all ;;
        script/sync-lockfile | .github/scripts/web-browser-smoke.sh) web=true ;;
        .github/scripts/linux-window-tests.sh) linux=true ;;
        .github/actionlint.yaml | script/*) ;;

        # Markdown outside the crates is prose. Markdown inside a crate can be
        # included in rustdoc, so it is matched as crate source above.
        *.md) ;;

        *) all ;;
    esac

    # Skip the Linux guide only for one non-Linux backend.
    # Paths ignored by the native jobs (notably docs) still need the guide.
    case "${path#crates/*/*/}" in
        */Cargo.lock | */rust-toolchain | */rust-toolchain.toml) testing_guide=true ;;
        src/* | examples/*) ;;
        *) testing_guide=true ;;
    esac
    if [[ -z "$backend" || ( -n "$guide_host" && "$guide_host" != "$backend" ) ]]; then
        testing_guide=true
    fi
    guide_host=$backend

    case "$path" in
        crates/*/Cargo.toml | crates/*/build.rs | tools/*/Cargo.toml | tools/*/build.rs) test_workspace=true ;;
        tools/maui_visual_tests/*) ;;
        tools/*/*)
            path="${path#tools/}"
            test_crates+=("${path%%/*}")
            ;;
        crates/*/*/*)
            path="${path#crates/*/}"
            test_crates+=("${path%%/*}")
            ;;
    esac
}

if [[ "${1:-}" == --all ]]; then
    all
else
    while IFS= read -r -d '' path; do
        classify "$path"
    done
fi

native=false
if [[ "$native_linux$native_macos$native_windows" == *true* ]]; then
    native=true
fi

platform=false
if [[ "$linux$web" == *true* ]]; then
    platform=true
fi

test_scope=
if [[ "$test_workspace" == false && ${#test_crates[@]} -gt 0 ]]; then
    test_scope=$(printf '%s\n' "${test_crates[@]}" | sort -u | paste -sd ' ' -)
fi

if [[ -z "$guide_host" ]]; then
    testing_guide=true
fi

for job in native native_linux native_macos native_windows miri deps scripts platform linux web testing_guide; do
    echo "$job=${!job}"
done
echo "test_crates=$test_scope"
