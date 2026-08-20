[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$ArtifactPath,
    [string]$ExpectedVersion,
    [switch]$RequireSignature
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$script:StrictSemVerBody = '(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-(?:(?:0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*))*))?(?:\+(?:[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?'
$script:StrictSemVerPattern = '^' + $script:StrictSemVerBody + '$'

function Assert-StrictSemVer {
    param([Parameter(Mandatory = $true)][string]$Value)
    if ([string]::IsNullOrWhiteSpace($Value) -or $Value -cnotmatch $script:StrictSemVerPattern) {
        throw "ExpectedVersion must be a strict SemVer 2.0.0 value."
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
        [Parameter(Mandatory = $true)][System.IO.FileInfo]$Artifact,
        [Parameter(Mandatory = $true)][string]$Version
    )
    $versionInfo = $Artifact.VersionInfo
    if (-not [string]::Equals(
        $versionInfo.ProductName,
        "BitQuarry",
        [System.StringComparison]::Ordinal
    )) {
        throw "Executable ProductName must be 'BitQuarry'; found '$($versionInfo.ProductName)'."
    }
    if (-not (Test-NumericVersionMetadata -Actual $versionInfo.FileVersion -Expected $Version)) {
        throw "Executable FileVersion '$($versionInfo.FileVersion)' does not match expected version '$Version'."
    }
    if (-not (Test-ProductVersionMetadata -Actual $versionInfo.ProductVersion -Expected $Version)) {
        throw "Executable ProductVersion '$($versionInfo.ProductVersion)' does not match expected version '$Version'."
    }
    [pscustomobject]@{
        ProductName = $versionInfo.ProductName
        FileVersion = $versionInfo.FileVersion
        ProductVersion = $versionInfo.ProductVersion
    }
}

function Assert-ExactChecksum {
    param([Parameter(Mandatory = $true)][System.IO.FileInfo]$Artifact)

    $checksumPath = "$($Artifact.FullName).sha256"
    if (-not (Test-Path -LiteralPath $checksumPath -PathType Leaf)) {
        throw "Missing checksum file: $checksumPath"
    }
    $checksumText = Get-Content -LiteralPath $checksumPath -Raw
    $checksumMatch = [regex]::Match(
        $checksumText,
        '\A(?<hash>[0-9A-Fa-f]{64})  (?<name>[^\r\n]+)(?:\r?\n)?\z',
        [System.Text.RegularExpressions.RegexOptions]::CultureInvariant
    )
    if (-not $checksumMatch.Success) {
        throw "Checksum file must contain exactly one SHA-256 and filename line: $checksumPath"
    }
    if ($checksumMatch.Groups['name'].Value -cne $Artifact.Name) {
        throw "Checksum filename does not match '$($Artifact.Name)'."
    }

    $actualHash = (Get-FileHash -LiteralPath $Artifact.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($checksumMatch.Groups['hash'].Value -ine $actualHash) {
        throw "SHA-256 mismatch for $($Artifact.Name)"
    }
    return $actualHash
}

function Assert-ManifestProperties {
    param(
        [Parameter(Mandatory = $true)][psobject]$Manifest,
        [Parameter(Mandatory = $true)][string[]]$ExpectedProperties
    )

    $actualProperties = @($Manifest.PSObject.Properties.Name)
    if ($actualProperties.Count -ne $ExpectedProperties.Count) {
        throw "Release manifest must contain exactly: $($ExpectedProperties -join ', ')."
    }
    foreach ($property in $ExpectedProperties) {
        if ($actualProperties -cnotcontains $property) {
            throw "Release manifest is missing '$property'."
        }
    }
}

function Remove-VerificationDirectory {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$TemporaryRoot
    )

    $pathFull = [System.IO.Path]::GetFullPath($Path).TrimEnd('\', '/')
    $rootFull = [System.IO.Path]::GetFullPath($TemporaryRoot).TrimEnd('\', '/')
    $leaf = [System.IO.Path]::GetFileName($pathFull)
    if (
        [System.IO.Path]::GetDirectoryName($pathFull) -ine $rootFull -or
        $leaf -cnotmatch '^BitQuarry-verify-[0-9a-f]{32}$'
    ) {
        throw "Refusing to clean an unexpected verification directory: $pathFull"
    }
    if (-not (Test-Path -LiteralPath $pathFull)) {
        return
    }

    $directory = Get-Item -LiteralPath $pathFull -Force
    if (
        -not $directory.PSIsContainer -or
        ($directory.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0
    ) {
        throw "Refusing to clean a verification path that is not a regular directory: $pathFull"
    }
    $children = @(Get-ChildItem -LiteralPath $pathFull -Force)
    if ($children | Where-Object {
        $_.PSIsContainer -or
        ($_.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0
    }) {
        throw "Refusing cleanup because the verification directory contains a nested or linked entry."
    }
    foreach ($child in $children) {
        Remove-Item -LiteralPath $child.FullName -Force
    }
    Remove-Item -LiteralPath $pathFull -Force
}

function Test-PortableArchive {
    param(
        [Parameter(Mandatory = $true)][System.IO.FileInfo]$Archive,
        [Parameter(Mandatory = $true)][string]$Version,
        [Parameter(Mandatory = $true)][bool]$SignatureRequired,
        [Parameter(Mandatory = $true)][string]$ArchiveHash
    )

    $executableName = "BitQuarry-v$Version-windows-x64.exe"
    $manifestName = "BitQuarry-v$Version-windows-x64-portable.manifest.json"
    $expectedEntries = @(
        $executableName,
        "$executableName.sha256",
        $manifestName,
        'LICENSE-MIT',
        'LICENSE-APACHE',
        'THIRD-PARTY-NOTICES.txt'
    )

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = $null
    try {
        $zip = [System.IO.Compression.ZipFile]::OpenRead($Archive.FullName)
        $entries = @($zip.Entries)
        if ($entries.Count -ne 6) {
            throw "Portable archive must contain exactly six entries; found $($entries.Count)."
        }
        $seen = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)
        [int64]$uncompressedBytes = 0
        foreach ($entry in $entries) {
            if (
                [string]::IsNullOrEmpty($entry.Name) -or
                $entry.FullName -cne $entry.Name -or
                $entry.FullName.Contains('/') -or
                $entry.FullName.Contains('\')
            ) {
                throw "Portable archive entries must be flat files; found '$($entry.FullName)'."
            }
            if (-not $seen.Add($entry.FullName)) {
                throw "Portable archive contains duplicate entry '$($entry.FullName)'."
            }
            if ($expectedEntries -cnotcontains $entry.FullName) {
                throw "Portable archive contains unexpected entry '$($entry.FullName)'."
            }
            $uncompressedBytes += $entry.Length
            if ($uncompressedBytes -gt 536870912) {
                throw 'Portable archive exceeds the 512 MiB verification limit.'
            }
        }
        foreach ($expectedEntry in $expectedEntries) {
            if (-not $seen.Contains($expectedEntry)) {
                throw "Portable archive is missing '$expectedEntry'."
            }
        }
    }
    finally {
        if ($null -ne $zip) {
            $zip.Dispose()
        }
    }

    $temporaryRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath())
    $temporaryDirectory = Join-Path $temporaryRoot ("BitQuarry-verify-" + [guid]::NewGuid().ToString('N'))
    try {
        Expand-Archive -LiteralPath $Archive.FullName -DestinationPath $temporaryDirectory
        $embeddedExecutable = Join-Path $temporaryDirectory $executableName
        $executableResult = & $PSCommandPath `
            -ArtifactPath $embeddedExecutable `
            -ExpectedVersion $Version `
            -RequireSignature:$SignatureRequired

        $manifestPath = Join-Path $temporaryDirectory $manifestName
        try {
            $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
        }
        catch {
            throw "Release manifest is not valid JSON: $($_.Exception.Message)"
        }
        if ($null -eq $manifest -or $manifest -is [array]) {
            throw 'Release manifest must be a JSON object.'
        }
        $manifestProperties = @(
            'product', 'version', 'fileVersion', 'productVersion', 'platform',
            'executable', 'bytes', 'sha256', 'signatureStatus', 'signer'
        )
        Assert-ManifestProperties -Manifest $manifest -ExpectedProperties $manifestProperties

        if ($manifest.product -cne 'BitQuarry') {
            throw "Release manifest product must be 'BitQuarry'."
        }
        if ($manifest.version -cne $Version) {
            throw "Release manifest version '$($manifest.version)' does not match '$Version'."
        }
        if ($manifest.fileVersion -cne $executableResult.fileVersion) {
            throw 'Release manifest FileVersion does not match the embedded executable.'
        }
        if ($manifest.productVersion -cne $executableResult.productVersion) {
            throw 'Release manifest ProductVersion does not match the embedded executable.'
        }
        if ($manifest.platform -cne 'windows-x64') {
            throw "Release manifest platform must be 'windows-x64'."
        }
        if ($manifest.executable -cne $executableName) {
            throw "Release manifest executable does not match '$executableName'."
        }
        if (
            ($manifest.bytes -isnot [int] -and $manifest.bytes -isnot [long]) -or
            [int64]$manifest.bytes -ne [int64]$executableResult.bytes
        ) {
            throw 'Release manifest byte count does not match the embedded executable.'
        }
        if ($manifest.sha256 -cnotmatch '^[0-9a-f]{64}$' -or $manifest.sha256 -cne $executableResult.sha256) {
            throw 'Release manifest SHA-256 does not match the embedded executable.'
        }
        if ($manifest.signatureStatus -cne $executableResult.signatureStatus) {
            throw 'Release manifest signature status does not match the embedded executable.'
        }
        if ($null -eq $executableResult.signer) {
            if ($null -ne $manifest.signer) {
                throw 'Release manifest signer does not match the embedded executable.'
            }
        }
        elseif ($manifest.signer -cne $executableResult.signer) {
            throw 'Release manifest signer does not match the embedded executable.'
        }

        [pscustomobject][ordered]@{
            name = $Archive.Name
            bytes = $Archive.Length
            sha256 = $ArchiveHash
            expectedVersion = $Version
            entries = 6
            executable = $executableName
            executableBytes = $executableResult.bytes
            executableSha256 = $executableResult.sha256
            productName = $executableResult.productName
            fileVersion = $executableResult.fileVersion
            productVersion = $executableResult.productVersion
            signatureStatus = $executableResult.signatureStatus
            signer = $executableResult.signer
        }
    }
    finally {
        Remove-VerificationDirectory -Path $temporaryDirectory -TemporaryRoot $temporaryRoot
    }
}

if (-not (Test-Path -LiteralPath $ArtifactPath -PathType Leaf)) {
    throw "Release artifact does not exist: $ArtifactPath"
}

$artifact = Get-Item -LiteralPath $ArtifactPath
$actualHash = Assert-ExactChecksum -Artifact $artifact

if ($artifact.Extension -ieq '.exe') {
    $artifactPattern = '^BitQuarry-v(?<version>' + $script:StrictSemVerBody + ')-windows-x64\.exe$'
    if ($artifact.Name -cnotmatch $artifactPattern) {
        throw "Executable filename is not a strict BitQuarry release name: '$($artifact.Name)'."
    }
    $filenameVersion = $Matches.version
    if ([string]::IsNullOrWhiteSpace($ExpectedVersion)) {
        $ExpectedVersion = $filenameVersion
    }
    else {
        Assert-StrictSemVer -Value $ExpectedVersion
        if ($ExpectedVersion -cne $filenameVersion) {
            throw "Executable filename version '$filenameVersion' does not match '$ExpectedVersion'."
        }
    }

    $metadata = Assert-ExecutableMetadata -Artifact $artifact -Version $ExpectedVersion
    $signature = Get-AuthenticodeSignature -LiteralPath $artifact.FullName
    if ($RequireSignature -and $signature.Status -ne 'Valid') {
        throw "A valid Authenticode signature is required; status is $($signature.Status)"
    }
    [pscustomobject][ordered]@{
        name = $artifact.Name
        bytes = $artifact.Length
        sha256 = $actualHash
        expectedVersion = $ExpectedVersion
        productName = $metadata.ProductName
        fileVersion = $metadata.FileVersion
        productVersion = $metadata.ProductVersion
        signatureStatus = $signature.Status.ToString()
        signer = if ($signature.SignerCertificate) {
            $signature.SignerCertificate.Subject
        }
        else {
            $null
        }
    }
}
elseif ($artifact.Extension -ieq '.zip') {
    $archivePattern = '^BitQuarry-v(?<version>' + $script:StrictSemVerBody + ')-windows-x64-portable\.zip$'
    if ($artifact.Name -cnotmatch $archivePattern) {
        throw "Archive filename is not a strict BitQuarry portable release name: '$($artifact.Name)'."
    }
    $filenameVersion = $Matches.version
    if ([string]::IsNullOrWhiteSpace($ExpectedVersion)) {
        $ExpectedVersion = $filenameVersion
    }
    else {
        Assert-StrictSemVer -Value $ExpectedVersion
        if ($ExpectedVersion -cne $filenameVersion) {
            throw "Archive filename version '$filenameVersion' does not match '$ExpectedVersion'."
        }
    }
    Test-PortableArchive `
        -Archive $artifact `
        -Version $ExpectedVersion `
        -SignatureRequired $RequireSignature.IsPresent `
        -ArchiveHash $actualHash
}
else {
    throw 'Release artifact must be a versioned BitQuarry .exe or portable .zip file.'
}