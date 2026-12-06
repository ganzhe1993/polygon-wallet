#!/usr/bin/env bash
#
# reset-app-state.sh — 把 Polygon Wallet 恢复到刚启动的状态，方便开发测试。
#
# 这个构建不写磁盘：钱包和每个流程都在 State 里（src/app.rs），进程退出即消失。
# 私钥将来只保存在系统钥匙串里，不写应用目录。所以重置 = 停掉正在运行的实例；
# 脚本同时清掉应用真正落盘后可能拥有的 XDG 目录（目前不存在）。
#
# 用法：
#   ./scripts/reset-app-state.sh            停实例 + 清应用状态目录
#   ./scripts/reset-app-state.sh --dry-run  只列出将要做的事（-n）
#   ./scripts/reset-app-state.sh --gpu      顺带清 Mesa/AMD 着色器缓存（整机共享）
#
# 不碰：Cargo 构建产物（不是运行状态；CARGO_TARGET_DIR 可能被多个项目共用）、
# 应用 XDG 目录之外的文件、正在监听的 dev.sh / cargo-watch（只停应用窗口）。
set -euo pipefail

APP=polygon-wallet
DRY_RUN=0
CLEAR_GPU=0

if [[ -t 1 ]]; then
  BOLD=$'\033[1m'; DIM=$'\033[2m'; GREEN=$'\033[32m'; YELLOW=$'\033[33m'; RESET=$'\033[0m'
else
  BOLD=; DIM=; GREEN=; YELLOW=; RESET=
fi

say()  { printf '%s\n' "$*"; }
note() { printf '%s\n' "${DIM}$*${RESET}"; }
warn() { printf '%s\n' "${YELLOW}注意：${RESET} $*" >&2; }

usage() {
  sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'
}

human() {
  local b="${1:-0}"
  [[ $b =~ ^[0-9]+$ ]] || b=0
  if command -v numfmt >/dev/null 2>&1; then
    numfmt --to=iec --suffix=B "$b" 2>/dev/null || printf '%sB' "$b"
  else
    printf '%sB' "$b"
  fi
}

size_of() {
  [[ -e $1 ]] || { printf '0'; return; }
  du -sb -- "$1" 2>/dev/null | cut -f1 || printf '0'
}

# 按可执行文件名找进程，避免误杀命令行里恰好出现 polygon-wallet 的编辑器等。
running_pids() {
  local exe target pid
  for exe in /proc/[0-9]*/exe; do
    target=$(readlink "$exe" 2>/dev/null) || continue
    [[ ${target##*/} == "$APP" ]] || continue
    pid=${exe#/proc/}
    pid=${pid%/exe}
    printf '%s\n' "$pid"
  done
}

stop_instances() {
  local -a pids=()
  local i pid alive
  mapfile -t pids < <(running_pids)

  if (( ${#pids[@]} == 0 )); then
    say "没有正在运行的 ${APP} 实例。"
    return 0
  fi

  if (( DRY_RUN )); then
    say "将停止 ${APP}：PID ${pids[*]}"
    return 0
  fi

  say "停止 ${APP}：PID ${pids[*]}"
  kill -TERM -- "${pids[@]}" 2>/dev/null || true

  for i in {1..50}; do
    alive=0
    for pid in "${pids[@]}"; do
      if kill -0 -- "$pid" 2>/dev/null; then
        alive=1
      fi
    done
    if (( alive == 0 )); then
      break
    fi
    sleep 0.1
  done

  if (( alive )); then
    warn "进程 5 秒内没有退出，强制结束。"
    kill -KILL -- "${pids[@]}" 2>/dev/null || true
  fi
}

# 应用以后落盘时会用的目录：XDG 四个根 + RUNE_DIRS_ROOT/<config|data|cache|state>。
state_roots() {
  local -A seen=()
  local d
  for d in \
    "${XDG_CONFIG_HOME:-$HOME/.config}" \
    "${XDG_DATA_HOME:-$HOME/.local/share}" \
    "${XDG_CACHE_HOME:-$HOME/.cache}" \
    "${XDG_STATE_HOME:-$HOME/.local/state}"; do
    [[ -n ${seen[$d]:-} ]] && continue
    seen["$d"]=1
    printf '%s\n' "$d"
  done
  if [[ -n ${RUNE_DIRS_ROOT:-} && ${RUNE_DIRS_ROOT%/} != "" ]]; then
    for d in config data cache state; do
      printf '%s\n' "${RUNE_DIRS_ROOT%/}/$d"
    done
  fi
}

clear_state_dirs() {
  local root dir sz found=0
  while IFS= read -r root; do
    [[ -n $root && -d $root ]] || continue
    case $root in /) continue ;; esac
    while IFS= read -r -d '' dir; do
      found=1
      sz=$(size_of "$dir")
      if (( DRY_RUN )); then
        say "将删除 ${dir}（$(human "$sz")）"
      else
        rm -rf -- "$dir"
        say "已删除 ${dir}（$(human "$sz")）"
      fi
    done < <(find "$root" -mindepth 1 -maxdepth 1 -iname '*polygon*wallet*' -print0 2>/dev/null)
  done < <(state_roots)

  if (( found == 0 )); then
    note "没有应用状态目录：这个构建不落盘，重启就是全新状态。"
  fi
}

# Mesa/AMD 的着色器缓存由整机共享，删掉只会让下次启动多编译几秒，不影响状态。
clear_gpu_caches() {
  local cache="${XDG_CACHE_HOME:-$HOME/.cache}" dir sz
  for dir in "$cache/mesa_shader_cache" "$cache/radv_builtin_shaders"; do
    [[ -e $dir ]] || continue
    sz=$(size_of "$dir")
    if (( DRY_RUN )); then
      say "将删除 ${dir}（$(human "$sz")）"
    else
      rm -rf -- "$dir"
      say "已删除 ${dir}（$(human "$sz")）"
    fi
  done
}

main() {
  while (( $# )); do
    case $1 in
      -n|--dry-run) DRY_RUN=1 ;;
      --gpu)        CLEAR_GPU=1 ;;
      -h|--help)    usage; exit 0 ;;
      *)            warn "未知参数：$1"; usage; exit 2 ;;
    esac
    shift
  done

  say "${BOLD}重置 ${APP} 状态${RESET}"
  stop_instances
  clear_state_dirs

  if (( CLEAR_GPU )); then
    warn "着色器缓存整机共享，删除只会让下次启动多编译几秒。"
    clear_gpu_caches
  fi

  if (( DRY_RUN )); then
    say ""
    say "（dry-run：没有改动任何东西）"
  else
    say ""
    say "${GREEN}完成${RESET}：下一次启动从 State::default 开始。"
    note "如果 ./dev.sh 正在监听，保存任意文件或重新运行 ./dev.sh --once 即可打开新窗口。"
  fi
}

main "$@"
