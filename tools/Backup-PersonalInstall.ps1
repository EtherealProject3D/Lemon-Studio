# Copyright (C) 2026 Mathew McCulloch
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

param(
    [string]$BackupRoot = (Join-Path $env:LOCALAPPDATA 'Lemon Studio Development\Backups')
)

$ErrorActionPreference = 'Stop'
$install = 'C:\Program Files\Lemon Studio'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$branch = git -C $repo branch --show-current
if ($LASTEXITCODE -ne 0 -or $branch -notlike 'codex/lemon-*') {
    throw 'Run this from a dedicated codex/lemon-* branch.'
}
$commit = git -C $repo rev-parse HEAD
$changes = git -C $repo status --porcelain
if ($LASTEXITCODE -ne 0 -or $changes) {
    throw 'Commit the candidate before taking its deployment backup.'
}

function Get-Inventory([string]$Root) {
    $items = Get-ChildItem -LiteralPath $Root -Recurse -Force
    if ($items | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint }) {
        throw "Backup inventory contains a reparse point in $Root."
    }
    $items | Where-Object { -not $_.PSIsContainer } |
        Sort-Object FullName | ForEach-Object {
            $relativePath = [IO.Path]::GetRelativePath($Root, $_.FullName)
            $hash = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
            "$hash  $relativePath"
        }
}

if (-not (Test-Path -LiteralPath (Join-Path $install 'lemonstudio.exe') -PathType Leaf)) {
    throw "Installed Lemon Studio executable missing from $install."
}
$before = @(Get-Inventory $install)
$backup = Join-Path $BackupRoot "$(Get-Date -Format yyyyMMdd-HHmmss)-$([guid]::NewGuid().ToString('N').Substring(0,8))"
$copy = Join-Path $backup 'installation'
New-Item -ItemType Directory -Path $copy | Out-Null
robocopy $install $copy /E /XJ /R:0 /W:0 /NFL /NDL /NJH /NJS /NP
if ($LASTEXITCODE -ge 8) {
    throw "Installation copy failed. Incomplete backup: $backup"
}
$after = @(Get-Inventory $install)
$copied = @(Get-Inventory $copy)
if ((Compare-Object $before $after) -or (Compare-Object $before $copied)) {
    throw "Installation changed during capture or backup verification failed: $backup"
}
$before | Set-Content -LiteralPath (Join-Path $backup 'installation.sha256')
$bundle = Join-Path $backup 'candidate.bundle'
git -C $repo bundle create $bundle "refs/heads/$branch"
if ($LASTEXITCODE -ne 0) { throw "Git bundle creation failed: $backup" }
git -C $repo bundle verify $bundle
if ($LASTEXITCODE -ne 0) { throw "Git bundle verification failed: $backup" }
$report = @"
LP-010A installation backup verified
Source: $install
Backup: $backup
Files verified: $($copied.Count)
Candidate: $branch @ $commit
Git bundle: $bundle
"@
$report | Set-Content -LiteralPath (Join-Path $backup 'report.txt')
$report | Set-Clipboard
$report
