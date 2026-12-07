# Compares two headless captures of the same scenes: the scene list, every --tree
# JSON (ignoring the frame-dependent loopPhase/cursor fields) and every --snap PNG.
#
#   .\scripts\refactor-parity.ps1 -Before C:\tmp\before -After C:\tmp\after
#
# Exits non-zero on the first difference and prints the scene name. This is a
# refactor tool: it must run while no other build or window holds the binary.

param(
    [Parameter(Mandatory = $true)][string]$Before,
    [Parameter(Mandatory = $true)][string]$After
)

$ErrorActionPreference = 'Stop'
$invariant = [Globalization.CultureInfo]::InvariantCulture
$failures = New-Object System.Collections.Generic.List[string]

function Read-Json([string]$path) {
    if (-not (Test-Path -LiteralPath $path)) { throw "missing $path" }
    return [IO.File]::ReadAllText($path, [Text.Encoding]::UTF8) | ConvertFrom-Json
}

# Canonical text for a parsed JSON value. Property order and the two frame-dependent
# fields do not participate; everything else (keys, roles, labels, text, rects) does.
function Canon($value) {
    if ($null -eq $value) { return 'null' }
    if ($value -is [string]) {
        # A tx detail prints an absolute wall-clock time; two captures minutes apart differ only
        # there. Normalize it and compare every other character exactly.
        $text = [regex]::Replace($value, '\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} UTC[+-]\d{2}:\d{2}', '<time>')
        return '"' + $text.Replace('\', '\\').Replace('"', '\"') + '"'
    }
    if ($value -is [bool]) { return $value.ToString().ToLowerInvariant() }
    if ($value -is [ValueType]) { return $value.ToString($invariant) }
    if ($value -is [System.Collections.IEnumerable]) {
        $parts = foreach ($item in $value) { Canon $item }
        return '[' + ($parts -join ',') + ']'
    }
    $names = @($value.PSObject.Properties.Name | Where-Object { $_ -ne 'loopPhase' -and $_ -ne 'cursor' } | Sort-Object)
    $parts = foreach ($name in $names) { $name + '=' + (Canon $value.$name) }
    return '{' + ($parts -join ';') + '}'
}

function Compare-Tree([string]$name) {
    $b = Read-Json (Join-Path $Before "$name.json")
    $a = Read-Json (Join-Path $After  "$name.json")
    $cb = Canon $b
    $ca = Canon $a
    if ($cb -ne $ca) {
        $failures.Add("tree:$name")
        $diffDir = Join-Path $After 'parity-diff'
        New-Item -ItemType Directory -Force $diffDir | Out-Null
        [IO.File]::WriteAllText((Join-Path $diffDir "$name.before.txt"), $cb)
        [IO.File]::WriteAllText((Join-Path $diffDir "$name.after.txt"), $ca)
    }
}

function Compare-Png([string]$name) {
    $bp = Join-Path $Before "$name.png"
    $ap = Join-Path $After  "$name.png"
    if (-not (Test-Path -LiteralPath $bp)) { $failures.Add("png-missing-before:$name"); return }
    if (-not (Test-Path -LiteralPath $ap)) { $failures.Add("png-missing-after:$name");  return }
    $bh = (Get-FileHash -Algorithm SHA256 -LiteralPath $bp).Hash
    $ah = (Get-FileHash -Algorithm SHA256 -LiteralPath $ap).Hash
    if ($bh -ne $ah) { $failures.Add("png:$name") }
}

$beforeList = @(Get-Content -LiteralPath (Join-Path $Before 'scenes.txt'))
$afterList  = @(Get-Content -LiteralPath (Join-Path $After  'scenes.txt'))
if (($beforeList -join "`n") -ne ($afterList -join "`n")) {
    $failures.Add('scene-list')
}

foreach ($scene in $beforeList) {
    Compare-Tree $scene
    Compare-Png $scene
}

foreach ($scene in 'list', 'home', 'settings-app') {
    if (Test-Path -LiteralPath (Join-Path $After "$scene.wide.json")) {
        Compare-Tree "$scene.wide"
        Compare-Tree "$scene.landscape"
    }
}

if ($failures.Count -gt 0) {
    Write-Host ("parity FAILED: {0}" -f ($failures -join ', '))
    exit 1
}
Write-Host ("parity ok: {0} scenes, {1} trees, {2} pngs" -f $beforeList.Count, ($beforeList.Count + 6), $beforeList.Count)