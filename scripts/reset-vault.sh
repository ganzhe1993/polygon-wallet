#!/usr/bin/env bash
#
# reset-vault.sh — 删除 Polygon Wallet 保存在系统钥匙库里的本地凭据。
#
# 删除两项：
#   service=polygon-wallet  username=@app-password   应用密码（私钥封印密码）
#   service=polygon-wallet  username=@cf-token       Cloudflare API token
#
# 用法：
#   ./scripts/reset-vault.sh            删除这两项
#   ./scripts/reset-vault.sh --dry-run  只显示将删除什么（-n）
#   ./scripts/reset-vault.sh --all      删除 service=polygon-wallet 的全部记录
#                                       （含旧版本留下的 @app-master 和钱包地址记录）
#   ./scripts/reset-vault.sh --help
#
# 支持 Linux（Secret Service）和 macOS（Keychain）。不碰云端 D1 数据，
# 也不碰 prefs.json；下一次启动会重新进入设置页。
#
# Linux 需要 secret-tool（libsecret-tools）或 gdbus（glib2）；
# 两者都没有时脚本会给出安装提示。Windows 请用 reset-vault.ps1。
set -euo pipefail

SERVICE=polygon-wallet
DEFAULT_ACCOUNTS=("@app-password" "@cf-token")
DRY_RUN=0
ALL=0
PROBLEM=0

if [[ -t 1 ]]; then
  BOLD=$'\033[1m'; DIM=$'\033[2m'; GREEN=$'\033[32m'; YELLOW=$'\033[33m'; RESET=$'\033[0m'
else
  BOLD=; DIM=; GREEN=; YELLOW=; RESET=
fi

say()  { printf '%s\n' "$*"; }
note() { printf '%s\n' "${DIM}$*${RESET}"; }
warn() { printf '%s\n' "${YELLOW}注意：${RESET} $*" >&2; }
die()  { printf '%s\n' "${YELLOW}错误：${RESET} $*" >&2; exit 1; }

usage() {
  sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
}

while (($#)); do
  case $1 in
    -n|--dry-run) DRY_RUN=1 ;;
    --all)        ALL=1 ;;
    -h|--help)    usage; exit 0 ;;
    *)            die "未知参数：$1（用 --help 查看用法）" ;;
  esac
  shift
done

os=$(uname -s)

# ---------------------------------------------------------------- Linux

linux_search_paths() {
  # $1 是 org.freedesktop.Secret.Service.SearchItems 的 a{ss} 参数。
  # 输出里可能带 @ao 和引号，用正则只取对象路径。
  gdbus call --session \
    --dest org.freedesktop.secrets \
    --object-path /org/freedesktop/secrets \
    --method org.freedesktop.Secret.Service.SearchItems "$1" 2>/dev/null \
    | grep -o '/org/freedesktop/secrets/[A-Za-z0-9_./-]*' || true
}

linux_gdbus_delete() {
  local path=$1 result
  if (( DRY_RUN )); then
    say "将删除 Secret Service 项：$path"
    return 0
  fi
  if result=$(gdbus call --session \
        --dest org.freedesktop.secrets \
        --object-path "$path" \
        --method org.freedesktop.Secret.Item.Delete 2>&1); then
    if [[ $result == *prompt* ]]; then
      warn "钥匙环已锁定：$path 需要先解锁；请解锁登录钥匙环后重跑。"
      PROBLEM=1
    else
      say "已删除 Secret Service 项：$path"
    fi
  else
    warn "删除失败：$path"
    note "$result"
    PROBLEM=1
  fi
}

linux_still_present() {
  local account=$1 spec
  if command -v gdbus >/dev/null 2>&1; then
    if [[ $account == "*" ]]; then
      spec="{'service': '$SERVICE'}"
    else
      spec="{'service': '$SERVICE', 'username': '$account'}"
    fi
    [[ -n $(linux_search_paths "$spec") ]]
    return
  fi
  # search 会把 secret 打印出来，这里只关心有没有匹配，输出全部丢掉。
  # --unlock 让锁定的记录也算“还在”，否则锁住时会误报已删除。
  if [[ $account == "*" ]]; then
    secret-tool search --all --unlock service "$SERVICE" >/dev/null 2>&1
  else
    secret-tool search --all --unlock service "$SERVICE" username "$account" >/dev/null 2>&1
  fi
}

linux_delete_with_secret_tool() {
  local account=$1 err
  local -a attrs=(service "$SERVICE")
  if [[ $account != "*" ]]; then
    attrs+=(username "$account")
  fi
  if (( DRY_RUN )); then
    if [[ $account == "*" ]]; then
      say "将删除 Secret Service：service=$SERVICE 的全部记录"
    else
      say "将删除 Secret Service：service=$SERVICE username=$account"
    fi
    return 0
  fi
  if err=$(secret-tool clear "${attrs[@]}" 2>&1); then
    if linux_still_present "$account"; then
      if [[ $account == "*" ]]; then
        warn "service=$SERVICE 仍有记录：钥匙环可能已锁定，请解锁登录钥匙环后重跑。"
      else
        warn "$account 仍然存在：钥匙环可能已锁定，请解锁登录钥匙环后重跑。"
      fi
      PROBLEM=1
    elif [[ $account == "*" ]]; then
      say "已删除 service=$SERVICE 的全部记录"
    else
      say "已删除 $account"
    fi
  else
    case $err in
      *org.freedesktop.secrets*|*autolaunch*|*D-Bus*|*dbus*)
        die "Secret Service 不可用：$err" ;;
      *IsLocked*|*locked*|*Locked*)
        warn "$account 还在钥匙环里且处于锁定状态；请先解锁登录钥匙环再重跑。"
        PROBLEM=1 ;;
      *)
        note "没有找到 $account（跳过）" ;;
    esac
  fi
}

linux_delete_with_gdbus() {
  local account=$1 spec paths path
  if [[ $account == "*" ]]; then
    spec="{'service': '$SERVICE'}"
  else
    spec="{'service': '$SERVICE', 'username': '$account'}"
  fi
  paths=$(linux_search_paths "$spec")
  if [[ -z $paths ]]; then
    if (( DRY_RUN )); then
      note "没有找到匹配的 Secret Service 记录。"
    else
      note "没有找到 $account（跳过）"
    fi
    return 0
  fi
  while IFS= read -r path; do
    [[ -n $path ]] && linux_gdbus_delete "$path"
  done <<< "$paths"
}

run_linux() {
  local tool account
  if command -v secret-tool >/dev/null 2>&1; then
    tool=secret-tool
  elif command -v gdbus >/dev/null 2>&1; then
    tool=gdbus
  else
    die "Linux 需要 secret-tool（libsecret-tools）或 gdbus（glib2）。
  Debian/Ubuntu: sudo apt install libsecret-tools
  Fedora:        sudo dnf install libsecret
  Arch:          sudo pacman -S libsecret"
  fi

  if command -v pgrep >/dev/null 2>&1 && pgrep -x polygon-wallet >/dev/null 2>&1; then
    warn "polygon-wallet 正在运行；删除后请重启窗口，让它重新读取钥匙库。"
  fi

  local accounts=("${DEFAULT_ACCOUNTS[@]}")
  (( ALL )) && accounts=("*")

  for account in "${accounts[@]}"; do
    if [[ $tool == secret-tool ]]; then
      linux_delete_with_secret_tool "$account"
    else
      linux_delete_with_gdbus "$account"
    fi
  done
}

# ---------------------------------------------------------------- macOS

run_macos() {
  if (( ALL )); then
    die "macOS 上 --all 未实现；默认的两项可以直接删，或在 Keychain Access 里手动删除其余记录。"
  fi
  if pgrep -x polygon-wallet >/dev/null 2>&1; then
    warn "polygon-wallet 正在运行；删除后请重启窗口，让它重新读取钥匙库。"
  fi

  local account
  for account in "${DEFAULT_ACCOUNTS[@]}"; do
    if (( DRY_RUN )); then
      say "将删除 Keychain：service=$SERVICE account=$account"
      continue
    fi
    if security delete-generic-password -s "$SERVICE" -a "$account" >/dev/null 2>&1; then
      say "已删除 $account"
    else
      note "没有找到 $account（跳过）"
    fi
  done
}

# ------------------------------------------------------------------- main

case $os in
  Linux)  run_linux ;;
  Darwin) run_macos ;;
  *)      die "不支持的系统：$os（Windows 请用 scripts\\reset-vault.ps1）" ;;
esac

say ""
if (( DRY_RUN )); then
  say "dry-run：没有删除任何东西。"
  exit 0
fi

if (( PROBLEM )); then
  warn "没有全部删除：见上面的提示；处理后再重跑。"
  exit 1
fi

say "${GREEN}完成${RESET}：下一次启动 Polygon Wallet 会进入设置页。"
note "只删了本机钥匙库；云端 D1 的钱包行和 prefs.json 都没有动。"