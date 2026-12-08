#!/usr/bin/env bash
#
# Build a Windows test build of Polygon Wallet and drop the exe in dist/.
#
#   bash scripts/build-windows.sh                release build (the one to hand out)
#   bash scripts/build-windows.sh --debug        faster build, much larger exe
#   bash scripts/build-windows.sh --check        cargo check --all-targets + cargo test first
#   bash scripts/build-windows.sh --run          start the built exe when it is done
#   bash scripts/build-windows.sh --open         open dist/ in Explorer
#   bash scripts/build-windows.sh --out DIR      write somewhere other than dist/
#
# Run this from Git Bash on Windows. It refuses a Linux/WSL host because that would build a
# Linux binary, not the .exe this script promises. The app has no runtime asset files: the
# locales, icons and the phone UI are compiled into the one executable.
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd -- "$root"

die() { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }
say() { printf '\033[36m%s\033[0m\n' "$*"; }

usage() {
    cat <<'EOF'
Build a Windows test build of Polygon Wallet and drop the exe in dist/.

  bash scripts/build-windows.sh                release build (the one to hand out)
  bash scripts/build-windows.sh --debug        faster build, much larger exe
  bash scripts/build-windows.sh --check        cargo check --all-targets + cargo test first
  bash scripts/build-windows.sh --run          start the built exe when it is done
  bash scripts/build-windows.sh --open         open dist/ in Explorer
  bash scripts/build-windows.sh --out DIR      write somewhere other than dist/

Run it from Git Bash on Windows. The exe is unsigned, so SmartScreen may ask once.
EOF
}

profile=release
run=0
open=0
check=0
out="$root/dist"

while [ $# -gt 0 ]; do
    case "$1" in
        -h|--help) usage; exit 0 ;;
        --debug) profile=debug; shift ;;
        --release) profile=release; shift ;;
        -c|--check) check=1; shift ;;
        -r|--run) run=1; shift ;;
        --open) open=1; shift ;;
        -o|--out) [ $# -ge 2 ] || die "--out needs a directory"; out="$2"; shift 2 ;;
        *) die "unknown option: $1 (try --help)" ;;
    esac
done

# The output is a Windows .exe, so build where the MSVC toolchain is the host toolchain.
case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) ;;
    *) die "run this from Git Bash on Windows; a WSL/Linux shell would build a Linux binary" ;;
esac

command -v cargo >/dev/null 2>&1 || die "cargo is not on PATH — install Rust from https://rustup.rs"

say "repo:    $root"
say "profile: $profile"

if [ "$check" -eq 1 ]; then
    say "cargo check --all-targets --locked"
    cargo check --all-targets --locked
    say "cargo test --locked"
    cargo test --locked
fi

build=(cargo build --locked)
if [ "$profile" = release ]; then
    build+=(--release)
    say "building release — the first one can take 10–20 minutes"
else
    say "building debug"
fi
"${build[@]}"

target_dir="${CARGO_TARGET_DIR:-target}"
bin="$target_dir/$profile/polygon-wallet.exe"
[ -f "$bin" ] || die "no binary at $bin"

version="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
version="${version:-0.0.0}"
suffix=""
[ "$profile" = debug ] && suffix="-debug"
name="polygon-wallet-$version-windows-x64$suffix.exe"

mkdir -p -- "$out"
# Windows locks a running exe, so a copy over one fails with a bare permission error.
if ! cp -f -- "$bin" "$out/$name" 2>/dev/null; then
    die "cannot write $out/$name — close the running polygon-wallet window and retry"
fi
# A stable name is convenient when only one build is around.
cp -f -- "$bin" "$out/polygon-wallet.exe" || die "cannot write $out/polygon-wallet.exe — close the running window"
size="$(du -h -- "$out/$name" | cut -f1)"

say "built: $out/$name ($size)"
say "also:  $out/polygon-wallet.exe"
say "the exe is unsigned, so SmartScreen may ask once; it uses the same system vault and"
say "Cloudflare settings as the dev build, so do not run both windows to edit the same state."

if [ "$open" -eq 1 ]; then
    if command -v cygpath >/dev/null 2>&1; then
        explorer.exe "$(cygpath -w "$out")" || true
    else
        explorer.exe "$out" || true
    fi
fi

if [ "$run" -eq 1 ]; then
    say "starting $out/$name — close the window when you are done"
    exec "$out/$name"
fi
