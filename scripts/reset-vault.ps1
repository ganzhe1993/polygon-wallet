#requires -Version 5.1
<#
.SYNOPSIS
  删除本机系统钥匙库里 Polygon Wallet 保存的本地凭据。

.DESCRIPTION
  Polygon Wallet 把两样东西保存在系统钥匙库（Windows Credential Manager）：
    service=polygon-wallet  account=@app-password  应用密码（私钥封印密码）
    service=polygon-wallet  account=@cf-token      Cloudflare API token

  本脚本删除它们，下一次启动会重新进入设置页。它只动本机钥匙库：
  云端 D1 里的钱包行、prefs.json 和语言设置都不动。

  默认只删上面两项。加 -All 会删除 service 为 polygon-wallet 的全部记录，
  包括旧版本留下的 @app-master 和 0x... 钱包地址记录。

.PARAMETER DryRun
  只显示将要删除的记录，不删除任何东西。

.PARAMETER All
  删除所有 service=polygon-wallet 的记录（默认只删两项）。

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\reset-vault.ps1 -DryRun

.EXAMPLE
  scripts\reset-vault.cmd
#>
[CmdletBinding()]
param(
    [switch]$DryRun,
    [switch]$All
)

$ErrorActionPreference = 'Stop'
$service = 'polygon-wallet'
$defaultAccounts = @('@app-password', '@cf-token')
$notFound = 1168

# windows-native-keyring-store 把 keyring_core 的 (service, user) 写成
# Generic 凭据的 TargetName = "<user>.<service>"，所以这里直接按 TargetName 操作。
if (-not ('PolygonWallet.Vault' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

namespace PolygonWallet {
    public static class Vault {
        private const uint CRED_TYPE_GENERIC = 1;
        private const int ERROR_NOT_FOUND = 1168;

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct Credential {
            public uint Flags;
            public uint Type;
            public string TargetName;
            public string Comment;
            public long LastWritten;
            public uint CredentialBlobSize;
            public IntPtr CredentialBlob;
            public uint Persist;
            public uint AttributeCount;
            public IntPtr Attributes;
            public string TargetAlias;
            public string UserName;
        }

        [DllImport("advapi32.dll", EntryPoint = "CredEnumerateW", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool CredEnumerate(string filter, uint flags, out uint count, out IntPtr credentials);

        [DllImport("advapi32.dll", EntryPoint = "CredDeleteW", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool CredDelete(string target, uint type, uint flags);

        [DllImport("advapi32.dll")]
        private static extern void CredFree(IntPtr buffer);

        public static string[] Targets() {
            uint count;
            IntPtr buffer;
            if (!CredEnumerate(null, 0, out count, out buffer)) {
                int error = Marshal.GetLastWin32Error();
                if (error == ERROR_NOT_FOUND) {
                    return new string[0];
                }
                throw new Exception("CredEnumerate failed with Win32 error " + error);
            }
            try {
                string[] names = new string[count];
                for (uint i = 0; i < count; i++) {
                    IntPtr entry = Marshal.ReadIntPtr(buffer, (int)i * IntPtr.Size);
                    Credential credential = (Credential)Marshal.PtrToStructure(entry, typeof(Credential));
                    names[i] = credential.TargetName;
                }
                return names;
            } finally {
                CredFree(buffer);
            }
        }

        public static int Delete(string target) {
            if (CredDelete(target, CRED_TYPE_GENERIC, 0)) {
                return 0;
            }
            return Marshal.GetLastWin32Error();
        }
    }
}
'@
}

function Get-VaultTargets {
    return @([PolygonWallet.Vault]::Targets())
}

$suffix = '.' + $service
if ($All) {
    $targets = @(
        Get-VaultTargets |
            Where-Object { $_.EndsWith($suffix, [StringComparison]::OrdinalIgnoreCase) } |
            Sort-Object -Unique
    )
} else {
    $targets = @($defaultAccounts | ForEach-Object { "$_.$service" })
}

if ($All -and $targets.Count -eq 0) {
    Write-Host "没有找到 $service 的钥匙库记录。"
    exit 0
}

$existing = @(Get-VaultTargets)
$running = @(Get-Process -Name 'polygon-wallet' -ErrorAction SilentlyContinue)
if ($running.Count -gt 0 -and -not $DryRun) {
    Write-Host "提示：polygon-wallet 正在运行；删除后请重启窗口，让它重新读取钥匙库。"
}

$removed = 0
$missing = 0
$failed = 0
$password_gone = $false

foreach ($target in $targets) {
    if ($DryRun) {
        if ($existing -contains $target) {
            Write-Host "将删除  $target"
        } else {
            Write-Host "不存在  $target（跳过）"
        }
        continue
    }

    $code = [PolygonWallet.Vault]::Delete($target)
    if ($code -eq 0) {
        Write-Host "已删除  $target"
        $removed++
        if ($target -eq "$($defaultAccounts[0]).$service") {
            $password_gone = $true
        }
    } elseif ($code -eq $notFound) {
        Write-Host "不存在  $target（跳过）"
        $missing++
    } else {
        [Console]::Error.WriteLine("删除失败  $target（Win32 错误 $code）")
        $failed++
    }
}

Write-Host ""
if ($DryRun) {
    Write-Host "dry-run：没有删除任何东西。"
    exit 0
}

if ($failed -gt 0) {
    Write-Host "完成：删除 $removed 项，$missing 项本来就不存在，$failed 项失败。"
    exit 1
}

Write-Host "完成：删除 $removed 项，$missing 项本来就不存在。"
if ($removed -eq 0 -and -not $All) {
    Write-Host "当前版本的两项凭据本来就不在钥匙库里；如果还留着旧版本的记录（@app-master、0x 地址），加 -All 删除。"
    exit 0
}
Write-Host "下一次启动 Polygon Wallet 会进入设置页。"
if ($password_gone) {
    Write-Host "如果云端数据库里已经建过钱包，打开它们靠的就是刚删掉的这个密码：没有在别处留底，这些钱包就再也打不开了。"
}
exit 0
