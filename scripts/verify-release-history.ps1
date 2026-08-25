[CmdletBinding()]
param(
    [string]$DistDirectory,
    [ValidateRange(1, 20)]
    [int]$RetainedVersionCount = 4
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

if ([string]::IsNullOrWhiteSpace($DistDirectory)) {
    $scriptDirectory = Split-Path -Parent $MyInvocation.MyCommand.Path
    $DistDirectory = Join-Path (Split-Path -Parent $scriptDirectory) "dist"
}
$dist = [System.IO.Path]::GetFullPath($DistDirectory)
if (-not (Test-Path -LiteralPath $dist -PathType Container)) {
    throw "Release directory does not exist: $dist"
}
$distItem = Get-Item -LiteralPath $dist -Force
if (($distItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
    throw "Refusing a release directory that is a reparse point: $dist"
}

$releasePattern = '^BitQuarry-v(?<version>\d+\.\d+\.\d+)-windows-x64'
$files = @(Get-ChildItem -LiteralPath $dist -File -Force)
$versions = @(
    $files |
        ForEach-Object {
            if ($_.Name -cmatch $releasePattern) { $Matches.version }
        } |
        Sort-Object -Unique |
        Sort-Object { [Version]$_ } -Descending
)
if ($versions.Count -eq 0) {
    throw "No versioned BitQuarry release files were found in $dist"
}

$requiredSuffixes = @(
    'windows-x64.exe',
    'windows-x64.exe.sha256',
    'windows-x64-portable.zip',
    'windows-x64-portable.zip.sha256',
    'windows-x64-portable.manifest.json',
    'windows-x64-setup.exe',
    'windows-x64-setup.exe.sha256',
    'windows-x64-setup.exe.sig',
    'windows-x64-installed.zip',
    'windows-x64-installed.zip.sha256',
    'windows-x64-installed.manifest.json'
)

$retained = @($versions | Select-Object -First $RetainedVersionCount)
$results = foreach ($version in $retained) {
    $missing = @(
        $requiredSuffixes |
            Where-Object {
                -not (Test-Path -LiteralPath (Join-Path $dist "BitQuarry-v$version-$_") -PathType Leaf)
            }
    )
    if ($missing.Count -gt 0) {
        throw "Retained release $version is incomplete. Missing: $($missing -join ', ')"
    }
    [pscustomobject][ordered]@{
        version = $version
        role = if ($version -ceq $retained[0]) { 'current' } else { 'rollback' }
        files = $requiredSuffixes.Count
        complete = $true
    }
}

$results | Format-Table -AutoSize
$older = @($versions | Select-Object -Skip $RetainedVersionCount)
if ($older.Count -gt 0) {
    Write-Host "Older complete-version candidates (not deleted): $($older -join ', ')"
}
Write-Host "Verified current plus up to $($RetainedVersionCount - 1) rollback release sets. This script never deletes files."
