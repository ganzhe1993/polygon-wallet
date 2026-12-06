#!/usr/bin/env pwsh
# help: start
#   启动钱包界面.cmd                        构建并打开 Polygon Wallet 窗口
#   启动钱包界面.cmd -Scene send            直接停在某个场景
#   启动钱包界面.cmd -Release               优化构建（release）
#   启动钱包界面.cmd -Watch                 保存即重建重开（需要 cargo-watch）
#   启动钱包界面.cmd -Check                 三个门禁：check --all-targets + test + keys
#   启动钱包界面.cmd -List                  列出所有场景
#   启动钱包界面.cmd -NoBuild               不编译，直接重开已有 exe
#   启动钱包界面.cmd --scene home --snap C:\tmp\home.png --settle --scale 2   无窗口截图
# help: end
#
# 作用：在 Windows 上构建本仓库（D:\web\wallet）的 Polygon Wallet，并打开它的窗口，方便手动测试。
# 不认识的参数一律原样传给程序，所以 --snap / --tree / --settle / --scale / --theme / --at
# 等 Rune 工具参数和 ./dev.sh 一样能用。
# 重新构建前会先关掉正在运行的窗口：Windows 会锁住 exe，cargo 无法覆盖链接。
Set-StrictMode -Version Latest
# Native tools report failure through their exit code, not a PowerShell exception. cargo writes
# progress to stderr, and PowerShell 5.1 turns redirected stderr into error records, so keep
# going and check $LASTEXITCODE instead of stopping on every line.
$ErrorActionPreference = 'Continue'
# This file lives in 脚本工具/, one level below the crate: run cargo and the binary from the repo root.
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $repoRoot

function Say([string]$Text) { Write-Host $Text -ForegroundColor Cyan }
function Die([string]$Text) { Write-Host "error: $Text" -ForegroundColor Red; exit 1 }

function Show-Help {
    $inside = $false
    foreach ($line in Get-Content -LiteralPath $PSCommandPath) {
        if ($line -match '^# help: start$') { $inside = $true; continue }
        if ($line -match '^# help: end$') { break }
        if ($inside) { Write-Host ($line -replace '^# ?', '') }
    }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Die 'cargo is not on PATH - install Rust from https://rustup.rs'
}

$app = 'polygon-wallet'
$profile = 'debug'
$mode = 'run'
$watch = $false
$noBuild = $false
$binArgs = [System.Collections.Generic.List[string]]::new()
$rawArgs = [System.Collections.Generic.List[string]]::new()

for ($i = 0; $i -lt $args.Count; $i++) {
    $a = [string]$args[$i]
    $rawArgs.Add($a)
    switch -Regex ($a) {
        '^(-h|--help)$'    { Show-Help; exit 0 }
        '^(-r|-release|--release)$' { $profile = 'release'; break }
        '^(-w|-watch|--watch)$' { $watch = $true; break }
        '^(-once|--once)$' { $watch = $false; break }
        '^(-c|-check|--check)$' { $mode = 'check'; break }
        '^(-l|-list|--list)$' { $mode = 'list'; break }
        '^(-nobuild|-no-build|--no-build)$' { $noBuild = $true; break }
        '^(-scene|--scene)$' {
            $i++
            if ($i -ge $args.Count) { Die '-Scene needs a scene name (see: run.cmd -List)' }
            $binArgs.Add('--scene')
            $binArgs.Add([string]$args[$i])
            break
        }
        default { $binArgs.Add($a) }
    }
}

# Screenshots, trees and scene lists are one-shot runs; the last message says which one this is.
$headless = $false
foreach ($a in $binArgs) {
    if ($a -match '^--(snap|tree|html|video|list-scenes)(=|$)') { $headless = $true }
}

# Second line of defence against a watch loop: the child cargo-watch starts inherits this
# variable, so even a mis-parsed -Once can never spawn another watcher.
if ($watch -and $env:POLYGON_WALLET_WATCH_CHILD -eq '1') { $watch = $false }

# Launcher self-check: POLYGON_WALLET_DRY_RUN=1 run.cmd <args> prints what would run and exits.
if ($env:POLYGON_WALLET_DRY_RUN -eq '1') {
    Say ("mode={0} profile={1} watch={2} noBuild={3} headless={4} binArgs={5}" -f
        $mode, $profile, $watch, $noBuild, $headless, ($binArgs -join ' '))
    exit 0
}

if ($watch) {
    if (-not (Get-Command cargo-watch -ErrorAction SilentlyContinue)) {
        Die 'cargo-watch is not installed - run: cargo install cargo-watch'
    }
    Say 'watching src/ locales/ Cargo.toml build.rs - save to rebuild and reopen, Ctrl-C to stop'
    $forward = @('-Once') + @($rawArgs | Where-Object { $_ -notmatch '^(-w|-watch|--watch|-once|--once)$' })
    $env:POLYGON_WALLET_WATCH_CHILD = '1'
    & cargo watch -c -d 0.6 -w src -w locales -w Cargo.toml -w build.rs -- `
        powershell.exe -NoProfile -ExecutionPolicy Bypass -File $PSCommandPath @forward
    exit $LASTEXITCODE
}

if ($mode -eq 'check') {
    Say 'cargo check --all-targets'
    & cargo check --all-targets
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Say 'cargo test'
    & cargo test
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    # Skip the Microsoft Store python.exe alias: it exists on PATH but only opens the Store.
    $python = $null
    foreach ($name in 'python', 'python3', 'py') {
        $cmd = Get-Command $name -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($cmd -and $cmd.Source -notmatch '\\WindowsApps\\') { $python = $cmd; break }
    }
    if ($python) {
        Say 'scripts/check-keys.py'
        & $python.Source scripts/check-keys.py
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } else {
        Say 'python not found - skipped scripts/check-keys.py'
    }
    Say 'all gates green'
    exit 0
}

function Stop-RunningApp {
    $running = @(Get-Process -Name $app -ErrorAction SilentlyContinue)
    if ($running.Count -eq 0) { return }
    $pids = ($running | ForEach-Object { $_.Id }) -join ', '
    Say "closing the running window (pid $pids)..."
    $running | Stop-Process -Force -ErrorAction SilentlyContinue
    for ($n = 0; $n -lt 20; $n++) {
        Start-Sleep -Milliseconds 150
        if (-not (Get-Process -Name $app -ErrorAction SilentlyContinue)) { return }
    }
    Die "could not close the running $app - close it by hand and run again"
}

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$exe = Join-Path (Join-Path $targetDir $profile) "$app.exe"

if (-not $noBuild) {
    Stop-RunningApp
    $buildFlags = @()
    if ($profile -eq 'release') { $buildFlags += '--release' }
    Say "building ($profile)..."
    $log = Join-Path ([IO.Path]::GetTempPath()) "polygon-wallet-build-$PID.log"
    # Merge cargo's stderr inside cmd, not with PowerShell's 2>&1: PS 5.1 turns native stderr
    # into ErrorRecords ("cargo : error ..."), which would break the "first error" scan below.
    $cmdline = (@('cargo', 'build') + $buildFlags + '2>&1') -join ' '
    & cmd.exe /d /c $cmdline | Tee-Object -FilePath $log | ForEach-Object {
        $line = [string]$_
        if ($line -match '^\s*(Compiling|Finished)\b') { Write-Host $line }
    }
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        # Same as dev.sh: rustc's own output starts at the first error; the rest is warnings.
        $all = @(Get-Content -LiteralPath $log -ErrorAction SilentlyContinue)
        $first = -1
        for ($n = 0; $n -lt $all.Count; $n++) {
            if ($all[$n] -match '^error') { $first = $n; break }
        }
        Write-Host '--- cargo output ---' -ForegroundColor DarkGray
        if ($first -ge 0) { $all[$first..($all.Count - 1)] } else { $all }
        Remove-Item -LiteralPath $log -Force -ErrorAction SilentlyContinue
        Die 'build failed - fix the errors above, then run again'
    }
    Remove-Item -LiteralPath $log -Force -ErrorAction SilentlyContinue
} else {
    Stop-RunningApp
}

if (-not (Test-Path -LiteralPath $exe)) {
    Die "no binary at $exe - run once without -NoBuild"
}

if ($mode -eq 'list') {
    & $exe --list-scenes
    exit $LASTEXITCODE
}

if ($headless) {
    Say ("running {0} {1}" -f $app, ($binArgs -join ' '))
} else {
    Say 'opening the window - close it or press Ctrl-C'
}
& $exe @binArgs
exit $LASTEXITCODE