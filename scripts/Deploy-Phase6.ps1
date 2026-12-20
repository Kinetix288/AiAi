[CmdletBinding(SupportsShouldProcess)]
param()
$ErrorActionPreference = 'Stop'
$root = 'E:\AIAI'
$source = Join-Path $PSScriptRoot 'aiai-launcher.exe'
$expected = (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'SHA256.txt') -Raw).Trim()
if ($expected -notmatch '^[0-9A-Fa-f]{64}$' -or (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $expected) {
    throw 'Release hash mismatch. No changes made.'
}
$destination = Join-Path $root 'aiai-launcher.exe'
$cache = Join-Path $root 'cache'
foreach ($item in @($root, $cache, $destination)) {
    if ((Get-Item -LiteralPath $item).Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
        throw "Unexpected reparse point at $item"
    }
}
if (-not (Test-Path -LiteralPath (Join-Path $root 'config.toml') -PathType Leaf)) {
    throw 'Existing portable configuration missing.'
}
if ((Get-FileHash -LiteralPath $destination).Hash -eq $expected) {
    Write-Output "Already installed and verified $expected"
    return
}
if (Get-Process -Name 'aiai-launcher' -ErrorAction SilentlyContinue) {
    throw 'Quit AIAI Launcher from the tray before deploying.'
}
if ($PSCmdlet.ShouldProcess($destination, 'Install verified Phase 6 executable')) {
    $id = [Guid]::NewGuid().ToString('N')
    $temp = Join-Path $root "launcher-$id.tmp"
    $backup = Join-Path $cache "previous-launcher-$id.exe"
    [System.IO.File]::Copy($source, $temp, $false)
    try {
        if ((Get-FileHash -LiteralPath $temp).Hash -ne $expected) { throw 'Staged copy hash mismatch.' }
        [System.IO.File]::Replace($temp, $destination, $backup)
        if ((Get-FileHash -LiteralPath $destination).Hash -ne $expected) {
            [System.IO.File]::Replace($backup, $destination, $null)
            throw 'Verification failed. Previous executable restored.'
        }
        Write-Output "Installed and verified $expected"
        Write-Output "Previous executable saved to $backup"
    } finally {
        if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
    }
}
