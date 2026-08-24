[CmdletBinding()]
param(
    [string]$Version = "0.5.0",
    [switch]$SkipBuild,
    [switch]$RequireSignature
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$script:StrictSemVerBody = '(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-(?:(?:0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*))*))?(?:\+(?:[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?'
$script:StrictSemVerPattern = '^' + $script:StrictSemVerBody + '$'

function Assert-StrictSemVer {
    param([Parameter(Mandatory = $true)][string]$Value)
    if ([string]::IsNullOrWhiteSpace($Value) -or $Value -cnotmatch $script:StrictSemVerPattern) {
        throw "Version must be a strict SemVer 2.0.0 value (for example, 0.2.0 or 0.2.0-rc.1)."
    }
}

function Get-SemVerCore {
    param([Parameter(Mandatory = $true)][string]$Value)
    if ($Value -notmatch '^(?<major>0|[1-9][0-9]*)\.(?<minor>0|[1-9][0-9]*)\.(?<patch>0|[1-9][0-9]*)') {
        throw "Cannot read the SemVer core from '$Value'."
    }
    [pscustomobject]@{
        Major = [uint64]$Matches.major
        Minor = [uint64]$Matches.minor
        Patch = [uint64]$Matches.patch
    }
}

function Test-NumericVersionMetadata {
    param(
        [AllowNull()][string]$Actual,
        [Parameter(Mandatory = $true)][string]$Expected
    )
    if ([string]::IsNullOrWhiteSpace($Actual)) {
        return $false
    }
    $normalized = ($Actual.Trim() -replace ',', '.') -replace '\s', ''
    if ($normalized -notmatch '^(?<major>[0-9]+)\.(?<minor>[0-9]+)\.(?<patch>[0-9]+)(?:\.0)?$') {
        return $false
    }
    $actualMajor = [uint64]$Matches.major
    $actualMinor = [uint64]$Matches.minor
    $actualPatch = [uint64]$Matches.patch
    $core = Get-SemVerCore -Value $Expected
    return (
        $actualMajor -eq $core.Major -and
        $actualMinor -eq $core.Minor -and
        $actualPatch -eq $core.Patch
    )
}

function Test-ProductVersionMetadata {
    param(
        [AllowNull()][string]$Actual,
        [Parameter(Mandatory = $true)][string]$Expected
    )
    if ([string]::IsNullOrWhiteSpace($Actual)) {
        return $false
    }
    if ([string]::Equals($Actual.Trim(), $Expected, [System.StringComparison]::Ordinal)) {
        return $true
    }
    if ($Expected.Contains('-') -or $Expected.Contains('+')) {
        return $false
    }
    return Test-NumericVersionMetadata -Actual $Actual -Expected $Expected
}

function Assert-ExecutableMetadata {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$ExpectedVersion
    )
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Expected executable was not created at $Path"
    }
    $versionInfo = (Get-Item -LiteralPath $Path).VersionInfo
    if (-not [string]::Equals(
        $versionInfo.ProductName,
        "BitQuarry",
        [System.StringComparison]::Ordinal
    )) {
        throw "Executable ProductName must be 'BitQuarry'; found '$($versionInfo.ProductName)'."
    }
    if (-not (Test-NumericVersionMetadata -Actual $versionInfo.FileVersion -Expected $ExpectedVersion)) {
        throw "Executable FileVersion '$($versionInfo.FileVersion)' does not match requested version '$ExpectedVersion'."
    }
    if (-not (Test-ProductVersionMetadata -Actual $versionInfo.ProductVersion -Expected $ExpectedVersion)) {
        throw "Executable ProductVersion '$($versionInfo.ProductVersion)' does not match requested version '$ExpectedVersion'."
    }
    [pscustomobject]@{
        ProductName = $versionInfo.ProductName
        FileVersion = $versionInfo.FileVersion
        ProductVersion = $versionInfo.ProductVersion
    }
}

function Assert-OutputPathUnderDist {
    param(
        [Parameter(Mandatory = $true)][string]$Candidate,
        [Parameter(Mandatory = $true)][string]$DistRoot
    )
    $rootFull = [System.IO.Path]::GetFullPath($DistRoot).TrimEnd(
        [System.IO.Path]::DirectorySeparatorChar,
        [System.IO.Path]::AltDirectorySeparatorChar
    )
    $candidateFull = [System.IO.Path]::GetFullPath($Candidate)
    $rootPrefix = $rootFull + [System.IO.Path]::DirectorySeparatorChar
    if (
        [string]::Equals($candidateFull, $rootFull, [System.StringComparison]::OrdinalIgnoreCase) -or
        -not $candidateFull.StartsWith($rootPrefix, [System.StringComparison]::OrdinalIgnoreCase)
    ) {
        throw "Refusing output path outside the dist directory: $candidateFull"
    }
}

function Assert-NotReparsePoint {
    param([Parameter(Mandatory = $true)][string]$Path)
    if (Test-Path -LiteralPath $Path) {
        $item = Get-Item -LiteralPath $Path -Force
        if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Refusing release path that is a reparse point: $($item.FullName)"
        }
    }
}

function Assert-DirectoryTreeHasNoReparsePoints {
    param([Parameter(Mandatory = $true)][string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Container)) {
        return
    }
    Assert-NotReparsePoint -Path $Path
    $pending = [System.Collections.Generic.Queue[string]]::new()
    $pending.Enqueue([System.IO.Path]::GetFullPath($Path))
    while ($pending.Count -gt 0) {
        $directory = $pending.Dequeue()
        foreach ($child in Get-ChildItem -LiteralPath $directory -Force) {
            if (($child.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                throw "Refusing release tree containing a reparse point: $($child.FullName)"
            }
            if ($child.PSIsContainer) {
                $pending.Enqueue($child.FullName)
            }
        }
    }
}

Assert-StrictSemVer -Value $Version

$repositoryRoot = [System.IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$desktopDirectory = Join-Path $repositoryRoot "apps\desktop"
$artifactDirectory = Join-Path $repositoryRoot "dist"
$targetDirectory = if ([string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
    Join-Path $repositoryRoot "target"
} else {
    [System.IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)
}
$builtExecutable = Join-Path $targetDirectory "release\BitQuarry.exe"
$artifactName = "BitQuarry-v$Version-windows-x64.exe"
$artifactPath = Join-Path $artifactDirectory $artifactName
$checksumPath = "$artifactPath.sha256"
$packageName = "BitQuarry-v$Version-windows-x64-portable"
$packageDirectory = Join-Path $artifactDirectory $packageName
$packageArchive = "$packageDirectory.zip"
$archiveChecksumPath = "$packageArchive.sha256"
$noticePath = Join-Path $repositoryRoot "THIRD-PARTY-NOTICES.txt"
$manifestPath = Join-Path $artifactDirectory "$packageName.manifest.json"

$packageArtifactPath = Join-Path $packageDirectory $artifactName
$packageChecksumPath = Join-Path $packageDirectory ([System.IO.Path]::GetFileName($checksumPath))
$packageManifestPath = Join-Path $packageDirectory ([System.IO.Path]::GetFileName($manifestPath))
$packageMitLicensePath = Join-Path $packageDirectory "LICENSE-MIT"
$packageApacheLicensePath = Join-Path $packageDirectory "LICENSE-APACHE"
$packageNoticePath = Join-Path $packageDirectory "THIRD-PARTY-NOTICES.txt"

$releaseOutputPaths = @(
    $artifactPath,
    $checksumPath,
    $packageDirectory,
    $packageArchive,
    $archiveChecksumPath,
    $manifestPath,
    $packageArtifactPath,
    $packageChecksumPath,
    $packageManifestPath,
    $packageMitLicensePath,
    $packageApacheLicensePath,
    $packageNoticePath
)
foreach ($outputPath in $releaseOutputPaths) {
    Assert-OutputPathUnderDist -Candidate $outputPath -DistRoot $artifactDirectory
}

Assert-NotReparsePoint -Path $artifactDirectory
foreach ($outputPath in $releaseOutputPaths) {
    Assert-NotReparsePoint -Path $outputPath
}
Assert-DirectoryTreeHasNoReparsePoints -Path $packageDirectory
Assert-NotReparsePoint -Path $noticePath

if (-not $SkipBuild) {
    $hadCi = Test-Path Env:\CI
    $previousCi = $env:CI
    Push-Location $desktopDirectory
    try {
        $env:CI = 'true'
        corepack pnpm@11.16.0 install --frozen-lockfile
        if ($LASTEXITCODE -ne 0) {
            throw "pnpm install failed with exit code $LASTEXITCODE"
        }
        & (Join-Path $desktopDirectory "node_modules\.bin\tauri.cmd") build --no-bundle -- --locked --no-default-features --features portable-build
        if ($LASTEXITCODE -ne 0) {
            throw "pnpm tauri build failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        Pop-Location
        if ($hadCi) { $env:CI = $previousCi }
        else { Remove-Item Env:\CI -ErrorAction SilentlyContinue }
    }
}

Assert-NotReparsePoint -Path $builtExecutable
$executableMetadata = Assert-ExecutableMetadata -Path $builtExecutable -ExpectedVersion $Version

New-Item -ItemType Directory -Path $artifactDirectory -Force | Out-Null
Assert-NotReparsePoint -Path $artifactDirectory

Copy-Item -LiteralPath $builtExecutable -Destination $artifactPath -Force
$checksum = (Get-FileHash -LiteralPath $artifactPath -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath $checksumPath -Value "$checksum  $artifactName" -Encoding ascii

$signature = Get-AuthenticodeSignature -LiteralPath $artifactPath
if ($RequireSignature -and $signature.Status -ne "Valid") {
    throw "A valid Authenticode signature is required; status is $($signature.Status)"
}

$manifest = [ordered]@{
    product = $executableMetadata.ProductName
    version = $Version
    distribution = "portable"
    fileVersion = $executableMetadata.FileVersion
    productVersion = $executableMetadata.ProductVersion
    platform = "windows-x64"
    executable = $artifactName
    bytes = (Get-Item -LiteralPath $artifactPath).Length
    sha256 = $checksum
    signatureStatus = $signature.Status.ToString()
    signer = if ($signature.SignerCertificate) { $signature.SignerCertificate.Subject } else { $null }
}
$manifestJson = $manifest | ConvertTo-Json
[System.IO.File]::WriteAllText(
    $manifestPath,
    $manifestJson,
    [System.Text.UTF8Encoding]::new($false)
)

& (Join-Path $PSScriptRoot "generate-third-party-notices.ps1") -OutputPath $noticePath

if (Test-Path -LiteralPath $packageDirectory) {
    Assert-DirectoryTreeHasNoReparsePoints -Path $packageDirectory
    Remove-Item -LiteralPath $packageDirectory -Recurse -Force
}
New-Item -ItemType Directory -Path $packageDirectory | Out-Null

Copy-Item -LiteralPath $artifactPath -Destination $packageArtifactPath
Copy-Item -LiteralPath $checksumPath -Destination $packageChecksumPath
Copy-Item -LiteralPath $manifestPath -Destination $packageManifestPath
Copy-Item -LiteralPath (Join-Path $repositoryRoot "LICENSE-MIT") -Destination $packageMitLicensePath
Copy-Item -LiteralPath (Join-Path $repositoryRoot "LICENSE-APACHE") -Destination $packageApacheLicensePath
Copy-Item -LiteralPath $noticePath -Destination $packageNoticePath

Compress-Archive -Path (Join-Path $packageDirectory "*") -DestinationPath $packageArchive -Force
$archiveChecksum = (Get-FileHash -LiteralPath $packageArchive -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath $archiveChecksumPath -Value "$archiveChecksum  $([System.IO.Path]::GetFileName($packageArchive))" -Encoding ascii

Get-Item -LiteralPath @(
    $artifactPath,
    $checksumPath,
    $manifestPath,
    $packageArchive,
    $archiveChecksumPath
)
