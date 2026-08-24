[CmdletBinding()]
param(
    [string]$Version = "0.5.0",
    [switch]$SkipBuild,
    [switch]$RequireSignature,
    [string]$ReleaseNotes = "A new BitQuarry release is available.",
    [string]$UpdateBaseUrl = "https://jtorrent.net/bitquarry/updates",
    [string]$KeyDirectory = (Join-Path $env:USERPROFILE "Jivaro\ReleaseKeys\BitQuarry")
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if ($Version -cnotmatch '^(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$') {
    throw "Version must be a strict SemVer 2.0.0 value."
}

function Assert-UnderDist {
    param(
        [Parameter(Mandatory = $true)][string]$Candidate,
        [Parameter(Mandatory = $true)][string]$DistRoot
    )
    $root = [System.IO.Path]::GetFullPath($DistRoot).TrimEnd('\', '/')
    $path = [System.IO.Path]::GetFullPath($Candidate)
    if (-not $path.StartsWith($root + [System.IO.Path]::DirectorySeparatorChar, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing output path outside the dist directory: $path"
    }
}

function Assert-RegularPath {
    param([Parameter(Mandatory = $true)][string]$Path)
    if (Test-Path -LiteralPath $Path) {
        $item = Get-Item -LiteralPath $Path -Force
        if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Refusing release path that is a reparse point: $($item.FullName)"
        }
    }
}

$repositoryRoot = [System.IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$desktopDirectory = Join-Path $repositoryRoot "apps\desktop"
$targetDirectory = if ([string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
    Join-Path $repositoryRoot "target"
} else {
    [System.IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)
}
$bundleDirectory = Join-Path $targetDirectory "release\bundle\nsis"
$distDirectory = Join-Path $repositoryRoot "dist"
$artifactName = "BitQuarry-v$Version-windows-x64-setup.exe"
$artifactPath = Join-Path $distDirectory $artifactName
$checksumPath = "$artifactPath.sha256"
$updaterSignaturePath = "$artifactPath.sig"
$feedPath = Join-Path $distDirectory "latest.json"
$feedChecksumPath = "$feedPath.sha256"
$packageName = "BitQuarry-v$Version-windows-x64-installed"
$packageDirectory = Join-Path $distDirectory $packageName
$packageArchive = "$packageDirectory.zip"
$archiveChecksumPath = "$packageArchive.sha256"
$manifestPath = Join-Path $distDirectory "$packageName.manifest.json"
$noticePath = Join-Path $repositoryRoot "THIRD-PARTY-NOTICES.txt"

foreach ($path in @($artifactPath, $checksumPath, $updaterSignaturePath, $feedPath, $feedChecksumPath, $packageDirectory, $packageArchive, $archiveChecksumPath, $manifestPath)) {
    Assert-UnderDist -Candidate $path -DistRoot $distDirectory
    Assert-RegularPath -Path $path
}

if (-not $SkipBuild) {
    $privateKey = Join-Path $KeyDirectory "updater.key"
    $credentialFile = Join-Path $KeyDirectory "updater.password.dpapi"
    if (-not (Test-Path -LiteralPath $privateKey -PathType Leaf) -or -not (Test-Path -LiteralPath $credentialFile -PathType Leaf)) {
        throw "The external BitQuarry updater key or DPAPI credential is missing."
    }
    $protectedPassword = (Get-Content -LiteralPath $credentialFile -Raw).Trim()
    $securePassword = ConvertTo-SecureString $protectedPassword
    $protectedPassword = $null
    $pointer = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($securePassword)
    $hadPrivateKey = Test-Path Env:\TAURI_SIGNING_PRIVATE_KEY
    $hadPrivateKeyPassword = Test-Path Env:\TAURI_SIGNING_PRIVATE_KEY_PASSWORD
    $hadCi = Test-Path Env:\CI
    $previousPrivateKey = $env:TAURI_SIGNING_PRIVATE_KEY
    $previousPrivateKeyPassword = $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD
    $previousCi = $env:CI
    $password = $null
    Push-Location $desktopDirectory
    try {
        $password = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($pointer)
        $env:TAURI_SIGNING_PRIVATE_KEY = $privateKey
        $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $password
        $env:CI = 'true'
        corepack pnpm@11.16.0 install --frozen-lockfile
        if ($LASTEXITCODE -ne 0) { throw "pnpm install failed with exit code $LASTEXITCODE" }
        & (Join-Path $desktopDirectory "node_modules\.bin\tauri.cmd") build --config src-tauri/tauri.installed.conf.json --bundles nsis -- --locked --no-default-features --features installed-build
        if ($LASTEXITCODE -ne 0) { throw "pnpm tauri build failed with exit code $LASTEXITCODE" }
    }
    finally {
        Pop-Location
        if ($hadPrivateKey) { $env:TAURI_SIGNING_PRIVATE_KEY = $previousPrivateKey }
        else { Remove-Item Env:\TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue }
        if ($hadPrivateKeyPassword) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $previousPrivateKeyPassword }
        else { Remove-Item Env:\TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue }
        if ($hadCi) { $env:CI = $previousCi }
        else { Remove-Item Env:\CI -ErrorAction SilentlyContinue }
        if ($pointer -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($pointer) }
        $password = $null
        $previousPrivateKey = $null
        $previousPrivateKeyPassword = $null
        $previousCi = $null
    }
}

$builtVersionPattern = [regex]::Escape($Version)
$builtInstallers = @(
    Get-ChildItem -LiteralPath $bundleDirectory -File -Filter '*.exe' |
        Where-Object { $_.Name -cmatch "^BitQuarry_${builtVersionPattern}_x64-setup\.exe$" }
)
if ($builtInstallers.Count -ne 1) {
    throw "Expected exactly one BitQuarry $Version x64 NSIS installer in $bundleDirectory; found $($builtInstallers.Count)."
}
$builtUpdaterSignature = "$($builtInstallers[0].FullName).sig"
if (-not (Test-Path -LiteralPath $builtUpdaterSignature -PathType Leaf)) {
    throw "The Tauri build did not create the required updater signature: $builtUpdaterSignature"
}

New-Item -ItemType Directory -Path $distDirectory -Force | Out-Null
Copy-Item -LiteralPath $builtInstallers[0].FullName -Destination $artifactPath -Force
$artifact = Get-Item -LiteralPath $artifactPath
if ($artifact.Length -gt 268435456) { throw "Installer exceeds the 256 MiB release limit." }
$checksum = (Get-FileHash -LiteralPath $artifactPath -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath $checksumPath -Value "$checksum  $artifactName" -Encoding ascii

$signature = Get-AuthenticodeSignature -LiteralPath $artifactPath
if ($RequireSignature -and $signature.Status -ne "Valid") {
    throw "A valid Authenticode signature is required; status is $($signature.Status)"
}

$update = & (Join-Path $PSScriptRoot "sign-update.ps1") `
    -ArtifactPath $artifactPath `
    -Version $Version `
    -Notes $ReleaseNotes `
    -BaseUrl $UpdateBaseUrl `
    -OutputPath $feedPath `
    -KeyDirectory $KeyDirectory
$feedChecksum = $update.feedSha256

$manifest = [ordered]@{
    product = "BitQuarry"
    version = $Version
    distribution = "installed"
    platform = "windows-x64"
    installer = $artifactName
    publisher = "Jivaro LLC"
    installMode = "currentUser"
    bytes = $artifact.Length
    sha256 = $checksum
    updaterSignature = [System.IO.Path]::GetFileName($updaterSignaturePath)
    updateFeed = [System.IO.Path]::GetFileName($feedPath)
    updateFeedSha256 = $feedChecksum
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
    Assert-RegularPath -Path $packageDirectory
    Remove-Item -LiteralPath $packageDirectory -Recurse -Force
}
New-Item -ItemType Directory -Path $packageDirectory | Out-Null
Copy-Item -LiteralPath $artifactPath -Destination (Join-Path $packageDirectory $artifactName)
Copy-Item -LiteralPath $checksumPath -Destination (Join-Path $packageDirectory ([System.IO.Path]::GetFileName($checksumPath)))
Copy-Item -LiteralPath $updaterSignaturePath -Destination (Join-Path $packageDirectory ([System.IO.Path]::GetFileName($updaterSignaturePath)))
Copy-Item -LiteralPath $feedPath -Destination (Join-Path $packageDirectory ([System.IO.Path]::GetFileName($feedPath)))
Copy-Item -LiteralPath $feedChecksumPath -Destination (Join-Path $packageDirectory ([System.IO.Path]::GetFileName($feedChecksumPath)))
Copy-Item -LiteralPath $manifestPath -Destination (Join-Path $packageDirectory ([System.IO.Path]::GetFileName($manifestPath)))
Copy-Item -LiteralPath (Join-Path $repositoryRoot "LICENSE-MIT") -Destination (Join-Path $packageDirectory "LICENSE-MIT")
Copy-Item -LiteralPath (Join-Path $repositoryRoot "LICENSE-APACHE") -Destination (Join-Path $packageDirectory "LICENSE-APACHE")
Copy-Item -LiteralPath $noticePath -Destination (Join-Path $packageDirectory "THIRD-PARTY-NOTICES.txt")
Compress-Archive -Path (Join-Path $packageDirectory '*') -DestinationPath $packageArchive -Force
$archiveChecksum = (Get-FileHash -LiteralPath $packageArchive -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath $archiveChecksumPath -Value "$archiveChecksum  $([System.IO.Path]::GetFileName($packageArchive))" -Encoding ascii

Get-Item -LiteralPath @($artifactPath, $checksumPath, $updaterSignaturePath, $feedPath, $feedChecksumPath, $manifestPath, $packageArchive, $archiveChecksumPath)
