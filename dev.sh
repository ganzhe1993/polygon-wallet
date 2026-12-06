#!/usr/bin/env bash
#
# Run the wallet UI — and, by default, keep it running while you edit.
#
# help: start
#   ./dev.sh                                     保存即重启：重建 + 重开窗口（默认）
#   ./dev.sh --once                              只构建并打开窗口一次，不监听
#   ./dev.sh --scene send                        直接停在某个场景（仍保存即重启）
#   ./dev.sh --scene home --snap /tmp/home.png   无窗口截图（默认单次）
#   ./dev.sh --check                             三个门禁：check + test + keys（单次）
#   ./dev.sh --list                              列出所有场景（单次）
#   ./dev.sh --watch --check                     每次保存后重跑门禁
#   ./dev.sh --release                           optimised build
#
# 监听 src/、locales/、Cargo.toml、build.rs；target/、截图和文档不会触发。
# --snap/--tree/--html/--video/--list-scenes 以及 --check/--list 默认单次，
# 要反复执行就加 --watch。编译失败时窗口不打开，修好再保存即恢复。Ctrl-C 退出。
# help: end
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

APP=polygon-wallet
profile=debug
mode=run
watch=auto
args=()

die() { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }
say() { printf '\033[36m%s\033[0m\n' "$*"; }
usage() {
    sed -n '/^# help: start$/,/^# help: end$/p' -- "${BASH_SOURCE[0]}" \
        | sed -e '1d' -e '$d' -e 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        -h|--help) usage; exit 0 ;;
        --once) watch=0; shift ;;
        --watch) watch=1; shift ;;
        -c|--check) mode=check; shift ;;
        -l|--list) mode=list; shift ;;
        -r|--release) profile=release; shift ;;
        *) args+=("$1"); shift ;;
    esac
done

command -v cargo >/dev/null 2>&1 || die "cargo is not on PATH — install Rust from https://rustup.rs"

# 只有「开窗口一直不退出」这种模式默认监听；截图/门禁/列场景默认跑一次就结束。
if [ "$watch" = auto ]; then
    headless=0
    for a in ${args[@]+"${args[@]}"}; do
        case "$a" in
            --snap|--snap=*|--tree|--tree=*|--html|--video|--list-scenes) headless=1 ;;
        esac
    done
    if [ "$mode" = run ] && [ "$headless" = 0 ]; then watch=1; else watch=0; fi
fi

if [ "$watch" -eq 1 ]; then
    command -v cargo-watch >/dev/null 2>&1 \
        || die "cargo-watch 未安装 —— 先运行: cargo install cargo-watch"
    self="$(pwd)/${BASH_SOURCE[0]##*/}"
    again=(--once)
    [ "$profile" = release ] && again+=(--release)
    [ "$mode" = check ] && again+=(--check)
    [ "$mode" = list ] && again+=(--list)
    say "监控 src/ locales/ Cargo.toml build.rs —— 保存后自动重启，Ctrl-C 退出"
    # `--` 之后是完整命令：子进程用 --once 跑一遍，cargo-watch 在保存时杀掉并重跑它。
    exec cargo watch -c -d 0.6 \
        -w src -w locales -w Cargo.toml -w build.rs \
        -- "$self" "${again[@]}" ${args[@]+"${args[@]}"}
fi

if [ "$mode" = check ]; then
    say "cargo check --all-targets"
    cargo check --all-targets
    say "cargo test"
    cargo test
    if command -v python3 >/dev/null 2>&1; then
        say "scripts/check-keys.py"
        python3 scripts/check-keys.py
    else
        say "python3 not found — skipped scripts/check-keys.py"
    fi
    say "all gates green"
    exit 0
fi

build_flags=()
[ "$profile" = release ] && build_flags+=(--release)

say "building ($profile)…"
# Stream cargo's progress (`Compiling …`, one crate at a time) but not the vendored crates'
# warning blocks — they are not this app's and bury the two lines that matter. A failed
# build prints rustc's own output, starting at the first error.
log="$(mktemp)"
trap 'rm -f "$log"' EXIT
set +e
cargo build ${build_flags[@]+"${build_flags[@]}"} 2>&1 \
    | tee "$log" \
    | grep --line-buffered -E '^ *(Compiling|Finished)|^error'
status=${PIPESTATUS[0]}
set -e
if [ "$status" -ne 0 ]; then
    if grep -q '^error' "$log"; then
        sed -n '/^error/,$p' "$log" >&2
    else
        cat "$log" >&2
    fi
    hint="cargo build"
    [ "${#build_flags[@]}" -gt 0 ] && hint="cargo build ${build_flags[*]}"
    die "build failed — fix the errors above, then: $hint"
fi

target_dir="${CARGO_TARGET_DIR:-target}"
bin="$target_dir/$profile/$APP"
[ -x "$bin" ] || die "no binary at $bin"

# `exec` never returns, so the EXIT trap would not fire: clean up before handing over.
rm -f "$log"
trap - EXIT

if [ "$mode" = list ]; then
    exec "$bin" --list-scenes
fi

# A window needs a display; screenshots, scene lists and tests do not.
for a in ${args[@]+"${args[@]}"}; do
    case "$a" in
        --snap|--snap=*|--tree|--tree=*|--html|--video|--list-scenes) exec "$bin" ${args[@]+"${args[@]}"} ;;
    esac
done

if [ "$(uname -s)" = Linux ] && [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
    die "no DISPLAY or WAYLAND_DISPLAY, so no window can open here.
       On an SSH session, run this on the desktop itself.
       Only want pictures? ./dev.sh --scene home --snap home.png"
fi

say "opening the window — Ctrl-C to close"
exec "$bin" ${args[@]+"${args[@]}"}