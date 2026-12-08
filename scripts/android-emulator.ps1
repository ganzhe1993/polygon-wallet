#!/usr/bin/env pwsh
# help: start
#   android-emulator.cmd                    start emulator + build + install + launch
#   android-emulator.cmd -Release           release build
#   android-emulator.cmd -Avd NAME          use (or create) this AVD (default wallet-avd)
#   android-emulator.cmd -Serial SERIAL     use this attached device instead of starting one
#   android-emulator.cmd -NoStart           do not start an emulator; require one on adb
#   android-emulator.cmd -NoBuild           do not rebuild; install the existing APK and launch
#   android-emulator.cmd -ProvisionOnly     only fetch JDK/Kotlin/Python, then exit
#   android-emulator.cmd -NoProvision       do not download tools; use the ones on PATH
#   android-emulator.cmd -Pin 1234          set the emulator screen lock PIN after boot (the app's
#                                     launch lock needs a device credential on Android)
#   android-emulator.cmd --build-only       build the APK only, no emulator and no install
#   android-emulator.cmd --abi arm64-v8a    real arm64 device (no emulator start)
# help: end
#
# Builds the Android APK with ./android.sh (Git Bash), installs it into the emulator and opens
# the app. The emulator is started first and reused while it is running. The Android build needs
# JDK 21, the Kotlin compiler and Python 3 on Windows; on first use this script downloads
# portable copies into %LOCALAPPDATA%\polygon-wallet\android-tools (nothing is added to PATH
# outside this process). Use -NoProvision to keep the machine untouched.
Set-StrictMode -Version Latest
# Native tools report failure through their exit code, not a PowerShell exception. cargo writes
# progress to stderr, and PowerShell 5.1 turns redirected stderr into error records, so keep
# going and check $LASTEXITCODE instead of stopping on every line.
$ErrorActionPreference = 'Continue'
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $repoRoot

function Say([string]$Text) { Write-Host $Text -ForegroundColor Cyan }
function Step([string]$Text) { Write-Host ''; Write-Host "==> $Text" -ForegroundColor Cyan }
function Die([string]$Text) { Write-Host "error: $Text" -ForegroundColor Red; exit 1 }

function Show-Help {
    $inside = $false
    foreach ($line in Get-Content -LiteralPath $PSCommandPath) {
        if ($line -match '^# help: start$') { $inside = $true; continue }
        if ($line -match '^# help: end$') { break }
        if ($inside) { Write-Host ($line -replace '^# ?', '') }
    }
}

$avdName = 'wallet-avd'
$serial = ''
$screenPin = ''
$noStart = $false
$noBuild = $false
$noProvision = $false
$provisionOnly = $false
$buildArgs = [System.Collections.Generic.List[string]]::new()

for ($i = 0; $i -lt $args.Count; $i++) {
    $a = [string]$args[$i]
    switch -Regex ($a) {
        '^(-h|--help|-help)$'      { Show-Help; exit 0 }
        '^(-r|-release|--release)$' { if (-not $buildArgs.Contains('--release')) { $buildArgs.Add('--release') }; break }
        '^(-avd|--avd)$' {
            $i++
            if ($i -ge $args.Count) { Die '-Avd needs an AVD name' }
            $avdName = [string]$args[$i]
            break
        }
        '^(-serial|--serial)$' {
            $i++
            if ($i -ge $args.Count) { Die '-Serial needs an adb serial (for example emulator-5554)' }
            $serial = [string]$args[$i]
            break
        }
        '^(-abi|--abi)$' {
            $i++
            if ($i -ge $args.Count) { Die '-Abi needs x86_64 or arm64-v8a' }
            $buildArgs.Add('--abi')
            $buildArgs.Add([string]$args[$i])
            break
        }
        '^(-pin|--pin)$' {
            $i++
            if ($i -ge $args.Count) { Die '-Pin needs digits, for example -Pin 1234' }
            $screenPin = [string]$args[$i]
            break
        }
        '^(-nostart|--no-start|-no-start)$' { $noStart = $true; break }
        '^(-nobuild|--no-build|-no-build)$' { $noBuild = $true; break }
        '^(-noprovision|--no-provision|-no-provision)$' { $noProvision = $true; break }
        '^(-provisiononly|--provision-only|-provision-only)$' { $provisionOnly = $true; break }
        default { $buildArgs.Add($a) }
    }
}

$abi = 'x86_64'
for ($n = 0; $n -lt $buildArgs.Count; $n++) {
    if ($buildArgs[$n] -eq '--abi' -and ($n + 1) -lt $buildArgs.Count) { $abi = $buildArgs[$n + 1] }
}
$buildOnly = $buildArgs.Contains('--build-only')
$buildProfile = if ($buildArgs.Contains('--release')) { 'release' } else { 'debug' }

$sdk = ''
foreach ($candidate in @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, (Join-Path $env:LOCALAPPDATA 'Android\Sdk'))) {
    if ($candidate -and (Test-Path -LiteralPath $candidate)) { $sdk = (Resolve-Path -LiteralPath $candidate).Path; break }
}
$toolsRoot = Join-Path $env:LOCALAPPDATA 'polygon-wallet\android-tools'

$adb = if ($sdk) { Join-Path $sdk 'platform-tools\adb.exe' } else { '' }
$emulator = if ($sdk) { Join-Path $sdk 'emulator\emulator.exe' } else { '' }
$avdManager = ''
if ($sdk) {
    $candidates = @(Get-ChildItem (Join-Path $sdk 'cmdline-tools') -Directory -ErrorAction SilentlyContinue |
        ForEach-Object { Join-Path $_.FullName 'bin\avdmanager.bat' } |
        Where-Object { Test-Path -LiteralPath $_ })
    if ($candidates.Count -gt 0) { $avdManager = $candidates[$candidates.Count - 1] }
}

# Self-check: POLYGON_WALLET_DRY_RUN=1 android-emulator.cmd <args> prints the plan and exits without
# downloading, starting or building anything.
if ($env:POLYGON_WALLET_DRY_RUN -eq '1') {
    Say ("mode={0} profile={1} abi={2} avd={3} serial={4} pin={5} noStart={6} noBuild={7} noProvision={8} provisionOnly={9}" -f
        $(if ($buildOnly) { 'build-only' } else { 'emulator' }), $buildProfile, $abi, $avdName, $serial,
        $screenPin, $noStart, $noBuild, $noProvision, $provisionOnly)
    Say ("sdk={0}" -f $(if ($sdk) { $sdk } else { '<missing>' }))
    Say ("tools={0}" -f $toolsRoot)
    Say ("binArgs={0}" -f ($buildArgs -join ' '))
    exit 0
}

if (-not $sdk) {
    Die 'Android SDK not found - set ANDROID_HOME or install the command-line tools to %LOCALAPPDATA%\Android\Sdk'
}
if (-not $adb -or -not (Test-Path -LiteralPath $adb)) { Die "adb not found under $sdk (install platform-tools)" }
if (-not (Test-Path -LiteralPath $emulator)) { Die "emulator not found under $sdk (install the emulator package)" }

function Get-Download([string]$Url, [string]$Dest) {
    Say "  downloading $Url"
    & curl.exe --fail --location --retry 3 --retry-delay 2 --connect-timeout 20 --max-time 1800 --speed-time 60 --speed-limit 1024 --progress-bar -o $Dest $Url
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $Dest)) { Die "download failed: $Url" }
}

function Expand-Zip([string]$Zip, [string]$Dest) {
    if (Test-Path -LiteralPath $Dest) { Remove-Item -LiteralPath $Dest -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $Dest | Out-Null
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($Zip, $Dest)
}

$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64' } else { 'x64' }
$jdkHome = Join-Path $toolsRoot 'jdk'
$kotlincHome = Join-Path $toolsRoot 'kotlinc'
$pythonHome = Join-Path $toolsRoot 'python'

if (-not $noProvision) {
    if (-not (Test-Path -LiteralPath (Join-Path $jdkHome 'bin\java.exe'))) {
        Step 'fetching a portable JDK 21 (one time, ~200 MB)'
        New-Item -ItemType Directory -Force -Path $toolsRoot | Out-Null
        $zip = Join-Path $toolsRoot 'jdk.zip'
        Get-Download "https://api.adoptium.net/v3/binary/latest/21/ga/windows/$arch/jdk/hotspot/normal/eclipse?project=jdk" $zip
        $tmp = Join-Path $toolsRoot 'jdk.tmp'
        Expand-Zip $zip $tmp
        $java = @(Get-ChildItem $tmp -Filter 'java.exe' -Recurse -ErrorAction SilentlyContinue |
            Where-Object { $_.Directory.Name -eq 'bin' } | Select-Object -First 1)
        if ($java.Count -eq 0) { Die 'the JDK archive did not contain bin\java.exe' }
        $jdkRoot = Split-Path -Parent (Split-Path -Parent $java[0].FullName)
        if (Test-Path -LiteralPath $jdkHome) { Remove-Item $jdkHome -Recurse -Force }
        Move-Item -LiteralPath $jdkRoot -Destination $jdkHome
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $zip -Force -ErrorAction SilentlyContinue
    }
    if (-not (Test-Path -LiteralPath (Join-Path $kotlincHome 'bin\kotlinc.bat'))) {
        Step 'fetching the Kotlin compiler (one time, ~90 MB)'
        New-Item -ItemType Directory -Force -Path $toolsRoot | Out-Null
        $zip = Join-Path $toolsRoot 'kotlin.zip'
        Get-Download 'https://github.com/JetBrains/kotlin/releases/download/v2.0.21/kotlin-compiler-2.0.21.zip' $zip
        $tmp = Join-Path $toolsRoot 'kotlin.tmp'
        Expand-Zip $zip $tmp
        $kotlin = @(Get-ChildItem $tmp -Directory -Recurse -ErrorAction SilentlyContinue |
            Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'bin\kotlinc.bat') } | Select-Object -First 1)
        if ($kotlin.Count -eq 0) { Die 'the Kotlin archive did not contain bin\kotlinc.bat' }
        if (Test-Path -LiteralPath $kotlincHome) { Remove-Item $kotlincHome -Recurse -Force }
        Move-Item -LiteralPath $kotlin[0].FullName -Destination $kotlincHome
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $zip -Force -ErrorAction SilentlyContinue
    }
    if (-not (Test-Path -LiteralPath (Join-Path $pythonHome 'python.exe'))) {
        Step 'fetching a portable Python 3 (one time, ~12 MB)'
        New-Item -ItemType Directory -Force -Path $toolsRoot | Out-Null
        $zip = Join-Path $toolsRoot 'python.zip'
        $pythonArch = if ($arch -eq 'aarch64') { 'arm64' } else { 'amd64' }
        Get-Download "https://www.python.org/ftp/python/3.12.8/python-3.12.8-embed-$pythonArch.zip" $zip
        Expand-Zip $zip $pythonHome
        Remove-Item -LiteralPath $zip -Force -ErrorAction SilentlyContinue
    }
}

# Only point the child build at tools that exist: -NoProvision must not hide a working
# JDK/Kotlin/Python that the user installed elsewhere.
if (Test-Path -LiteralPath (Join-Path $jdkHome 'bin\java.exe')) {
    $env:JAVA_HOME = $jdkHome
    $env:PATH = "$jdkHome\bin;$env:PATH"
}
if (Test-Path -LiteralPath (Join-Path $kotlincHome 'bin\kotlinc.bat')) {
    $env:KOTLINC = Join-Path $kotlincHome 'bin\kotlinc.bat'
}
if (Test-Path -LiteralPath (Join-Path $pythonHome 'python.exe')) {
    $env:PATH = "$pythonHome;$env:PATH"
}

if ($provisionOnly) {
    Say "JDK:    $jdkHome"
    Say "Kotlin: $kotlincHome"
    Say "Python: $pythonHome"
    exit 0
}

function Find-GitBash {
    $candidates = @()
    if ($env:WALLET_BASH) { $candidates += $env:WALLET_BASH }
    $git = Get-Command git.exe -ErrorAction SilentlyContinue
    if ($git) {
        $gitRoot = Split-Path -Parent (Split-Path -Parent $git.Source)
        $candidates += (Join-Path $gitRoot 'bin\bash.exe')
    }
    $candidates += 'C:\Program Files\Git\bin\bash.exe'
    $candidates += 'C:\Program Files (x86)\Git\bin\bash.exe'
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) { return $candidate }
    }
    Die 'Git Bash not found (install Git for Windows or set WALLET_BASH to bash.exe)'
}

function Get-OnlineDevices {
    $devices = @()
    foreach ($line in @(& $adb devices 2>$null)) {
        if ([string]$line -match '^(\S+)\s+device$') { $devices += $Matches[1] }
    }
    return $devices
}

function Ensure-Avd([string]$Name) {
    $ini = Join-Path $env:USERPROFILE ".android\avd\$Name.ini"
    if (Test-Path -LiteralPath $ini) { return }
    if (-not $avdManager -or -not (Test-Path -LiteralPath $avdManager)) {
        Die "AVD $Name does not exist and avdmanager.bat was not found under $sdk\cmdline-tools"
    }
    $images = @(Get-ChildItem (Join-Path $sdk 'system-images') -Recurse -Filter 'system.img' -ErrorAction SilentlyContinue |
        Where-Object { $_.Directory.Name -eq 'x86_64' })
    $best = $null
    foreach ($image in $images) {
        $abiDir = $image.Directory
        $tagDir = $abiDir.Parent
        $apiDir = $tagDir.Parent
        if ($apiDir.Name -match '^android-(\d+)$') {
            $api = [int]$Matches[1]
            if (-not $best -or $api -gt $best.Api) {
                $best = [pscustomobject]@{ Api = $api; Package = "system-images;$($apiDir.Name);$($tagDir.Name);x86_64" }
            }
        }
    }
    if (-not $best) {
        Die "no x86_64 system image under $sdk\system-images (install system-images;android-35;google_apis;x86_64)"
    }
    Step "creating AVD $Name from $($best.Package)"
    'no' | & $avdManager create avd -n $Name -k $best.Package -d pixel_6 --force
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $ini)) {
        Write-Host 'retrying without the pixel_6 device profile' -ForegroundColor DarkGray
        'no' | & $avdManager create avd -n $Name -k $best.Package --force
    }
    if (-not (Test-Path -LiteralPath $ini)) { Die "could not create AVD $Name" }
}

function Wait-ForBoot($Process) {
    $deadline = (Get-Date).AddMinutes(6)
    $lastNote = Get-Date
    while ((Get-Date) -lt $deadline) {
        if ($Process -and $Process.HasExited) {
            Die "the emulator exited (code $($Process.ExitCode)) before it finished booting"
        }
        $devices = @(Get-OnlineDevices)
        $current = @($devices | Where-Object { $_ -like 'emulator-*' } | Select-Object -First 1)
        if ($current.Count -eq 0) { $current = @($devices | Select-Object -First 1) }
        if ($current.Count -gt 0) {
            $boot = & $adb -s $current[0] shell getprop sys.boot_completed 2>$null
            if ((($boot -join '').Trim()) -eq '1') { return $current[0] }
        }
        if (((Get-Date) - $lastNote).TotalSeconds -ge 10) {
            Write-Host '   still booting...' -ForegroundColor DarkGray
            $lastNote = Get-Date
        }
        Start-Sleep -Seconds 2
    }
    Die 'the emulator did not finish booting within 6 minutes'
}

if ($buildOnly -or $abi -ne 'x86_64') {
    if ($buildOnly) {
        Step 'build-only: running android.sh without an emulator'
    } else {
        Step "ABI $abi is for a real device: skipping the emulator, android.sh installs over adb"
    }
} else {
    $existing = @(Get-OnlineDevices)
    if ($serial) {
        if (-not ($existing -contains $serial)) {
            Die "device $serial is not attached (adb devices: $($existing -join ', '))"
        }
    } elseif ($existing.Count -gt 0) {
        $pick = @($existing | Where-Object { $_ -like 'emulator-*' })
        if ($pick.Count -eq 0) { $serial = $existing[0] } else { $serial = $pick[0] }
        Say "reusing the attached device $serial"
    } elseif ($noStart) {
        Die '-NoStart was given but adb reports no device; start the emulator first or drop -NoStart'
    } else {
        Ensure-Avd $avdName
        Step "starting emulator $avdName"
        $emuProc = Start-Process -FilePath $emulator -ArgumentList @('-avd', $avdName, '-gpu', 'auto', '-no-boot-anim') -PassThru
        Say "emulator pid $($emuProc.Id); waiting for boot (first boot can take a few minutes)"
        $serial = Wait-ForBoot $emuProc
        & $adb -s $serial shell wm dismiss-keyguard 2>$null | Out-Null
        & $adb -s $serial shell input keyevent 82 2>$null | Out-Null
        Say "emulator ready: $serial"
    }
}

if ($serial) {
    $env:ANDROID_SERIAL = $serial
    Say "target device: $serial"
    # The app's launch lock needs a system credential; a fresh AVD has none, so -Pin is the
    # one-flag way to make the installed app usable. Reused devices keep whatever they had.
    if ($screenPin -and $serial -notlike 'emulator-*') {
        Write-Host '-Pin only applies to an emulator; leaving this device screen lock alone' -ForegroundColor Yellow
    } elseif ($screenPin) {
        & $adb -s $serial shell locksettings set-pin $screenPin 2>$null | Out-Null
        if ($LASTEXITCODE -ne 0) {
            # The AVD already has a PIN: a repeat run with the same value is a no-op once the
            # old one is named. A different PIN is left alone rather than overwritten.
            & $adb -s $serial shell locksettings set-pin --old $screenPin $screenPin 2>$null | Out-Null
        }
        if ($LASTEXITCODE -eq 0) { Say "screen lock PIN set to $screenPin" }
        else { Write-Host 'could not set the screen lock PIN (the device may use another one); set it in Settings' -ForegroundColor Yellow }
    }
}

if ($noBuild) {
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repoRoot 'target' }
    $apk = Join-Path $targetDir "android\polygon-wallet\$abi\polygon-wallet-$abi.apk"
    if (-not (Test-Path -LiteralPath $apk)) { Die "no APK at $apk - run once without -NoBuild" }
    $manifest = Get-Content -LiteralPath (Join-Path $repoRoot 'android\AndroidManifest.xml') -Raw
    if ($manifest -notmatch 'package="([^"]+)"') { Die 'could not read the app id from android\AndroidManifest.xml' }
    $appId = $Matches[1]
    Step "installing $apk"
    & $adb install -r $apk
    if ($LASTEXITCODE -ne 0) { Die "adb install failed (exit $LASTEXITCODE)" }
    Step 'launching the app'
    & $adb shell am start -n "$appId/dev.rune.RuneActivity"
    if ($LASTEXITCODE -ne 0) { Die "am start failed (exit $LASTEXITCODE)" }
    Say 'done'
    exit 0
}

$env:ANDROID_HOME = $sdk
$env:ANDROID_SDK_ROOT = $sdk
$bash = Find-GitBash
$forward = $buildArgs.ToArray()
Step 'building and installing (android.sh)'
& $bash './android.sh' @forward
if ($LASTEXITCODE -ne 0) { Die "android.sh failed (exit $LASTEXITCODE)" }
if ($serial) { Say "app launched on $serial" } else { Say 'done' }
exit 0