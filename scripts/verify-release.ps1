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

function Assert-UpdaterMetadata {
    param(
        [Parameter(Mandatory = $true)][System.IO.FileInfo]$Artifact,
        [Parameter(Mandatory = $true)][string]$Version,
        [Parameter(Mandatory = $true)][string]$SignaturePath,
        [Parameter(Mandatory = $true)][string]$FeedPath
    )

    if (-not (Test-Path -LiteralPath $SignaturePath -PathType Leaf)) {
        throw "Missing updater signature: $SignaturePath"
    }
    $signatureFile = Get-Item -LiteralPath $SignaturePath
    if ($signatureFile.Length -le 0 -or $signatureFile.Length -gt 16384) {
        throw 'Updater signature size is outside the expected bounds.'
    }
    $signature = (Get-Content -LiteralPath $signatureFile.FullName -Raw).Trim()
    try {
        $decodedSignature = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($signature))
    }
    catch {
        throw 'Updater signature is not valid base64.'
    }
    if ($decodedSignature -notmatch '^untrusted comment:.*\r?\n[A-Za-z0-9+/=]+\r?\ntrusted comment:') {
        throw 'Updater signature is not a minisign document.'
    }

    if (-not (Test-Path -LiteralPath $FeedPath -PathType Leaf)) {
        throw "Missing updater feed: $FeedPath"
    }
    $feedFile = Get-Item -LiteralPath $FeedPath
    if ($feedFile.Length -le 0 -or $feedFile.Length -gt 32768) {
        throw 'Updater feed size is outside the expected bounds.'
    }
    $feedHash = Assert-ExactChecksum -Artifact $feedFile
    try {
        $feed = Get-Content -LiteralPath $feedFile.FullName -Raw | ConvertFrom-Json
    }
    catch {
        throw "Updater feed is not valid JSON: $($_.Exception.Message)"
    }
    if ($null -eq $feed -or $feed -is [array]) {
        throw 'Updater feed must be a JSON object.'
    }
    Assert-ManifestProperties -Manifest $feed -ExpectedProperties @(
        'version', 'notes', 'pub_date', 'url', 'signature', 'size'
    )
    if ($feed.version -cne $Version) {
        throw "Updater feed version '$($feed.version)' does not match '$Version'."
    }
    if ($feed.notes -isnot [string] -or $feed.notes.Length -gt 2000) {
        throw 'Updater release notes must be a string no longer than 2,000 characters.'
    }
    $publishedAt = [DateTimeOffset]::MinValue
    if (-not [DateTimeOffset]::TryParse($feed.pub_date, [ref]$publishedAt)) {
        throw 'Updater pub_date must be a valid timestamp.'
    }
    $updateUri = $null
    if (-not [Uri]::TryCreate($feed.url, [UriKind]::Absolute, [ref]$updateUri) -or $updateUri.Scheme -cne [Uri]::UriSchemeHttps) {
        throw 'Production updater artifact URLs must use HTTPS.'
    }
    if (-not [string]::IsNullOrEmpty($updateUri.UserInfo)) {
        throw 'Updater artifact URLs cannot contain credentials.'
    }
    $updateFilename = [Uri]::UnescapeDataString($updateUri.Segments[-1])
    if ($updateFilename -cne $Artifact.Name) {
        throw 'Updater artifact URL filename does not match the installer.'
    }
    if ($feed.signature -cne $signature) {
        throw 'Updater feed signature does not match the detached signature.'
    }
    if (
        ($feed.size -isnot [int] -and $feed.size -isnot [long]) -or
        [int64]$feed.size -ne $Artifact.Length
    ) {
        throw 'Updater feed size does not match the installer.'
    }

    [pscustomobject][ordered]@{
        signature = $signatureFile.Name
        feed = $feedFile.Name
        feedSha256 = $feedHash
        artifactUrl = $updateUri.AbsoluteUri
    }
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
            'product', 'version', 'distribution', 'fileVersion', 'productVersion', 'platform',
            'executable', 'bytes', 'sha256', 'signatureStatus', 'signer'
        )
        Assert-ManifestProperties -Manifest $manifest -ExpectedProperties $manifestProperties

        if ($manifest.product -cne 'BitQuarry') {
            throw "Release manifest product must be 'BitQuarry'."
        }
        if ($manifest.version -cne $Version) {
            throw "Release manifest version '$($manifest.version)' does not match '$Version'."
        }
        if ($manifest.distribution -cne 'portable') {
            throw "Release manifest distribution must be 'portable'."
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

function Test-InstalledArchive {
    param(
        [Parameter(Mandatory = $true)][System.IO.FileInfo]$Archive,
        [Parameter(Mandatory = $true)][string]$Version,
        [Parameter(Mandatory = $true)][bool]$SignatureRequired,
        [Parameter(Mandatory = $true)][string]$ArchiveHash
    )

    $installerName = "BitQuarry-v$Version-windows-x64-setup.exe"
    $manifestName = "BitQuarry-v$Version-windows-x64-installed.manifest.json"
    $expectedEntries = @(
        $installerName,
        "$installerName.sha256",
        "$installerName.sig",
        'latest.json',
        'latest.json.sha256',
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
        if ($entries.Count -ne 9) {
            throw "Installed archive must contain exactly nine entries; found $($entries.Count)."
        }
        $seen = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)
        [int64]$uncompressedBytes = 0
        foreach ($entry in $entries) {
            if ([string]::IsNullOrEmpty($entry.Name) -or $entry.FullName -cne $entry.Name) {
                throw "Installed archive entries must be flat files; found '$($entry.FullName)'."
            }
            if (-not $seen.Add($entry.FullName) -or $expectedEntries -cnotcontains $entry.FullName) {
                throw "Installed archive contains an unexpected or duplicate entry '$($entry.FullName)'."
            }
            $uncompressedBytes += $entry.Length
            if ($uncompressedBytes -gt 536870912) {
                throw 'Installed archive exceeds the 512 MiB verification limit.'
            }
        }
        foreach ($expectedEntry in $expectedEntries) {
            if (-not $seen.Contains($expectedEntry)) {
                throw "Installed archive is missing '$expectedEntry'."
            }
        }
    }
    finally {
        if ($null -ne $zip) { $zip.Dispose() }
    }

    $temporaryRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath())
    $temporaryDirectory = Join-Path $temporaryRoot ("BitQuarry-verify-" + [guid]::NewGuid().ToString('N'))
    try {
        Expand-Archive -LiteralPath $Archive.FullName -DestinationPath $temporaryDirectory
        $installer = Get-Item -LiteralPath (Join-Path $temporaryDirectory $installerName)
        if ($installer.Length -gt 268435456) { throw 'Installer exceeds the 256 MiB verification limit.' }
        $installerHash = Assert-ExactChecksum -Artifact $installer
        $updater = Assert-UpdaterMetadata `
            -Artifact $installer `
            -Version $Version `
            -SignaturePath (Join-Path $temporaryDirectory "$installerName.sig") `
            -FeedPath (Join-Path $temporaryDirectory 'latest.json')
        $signature = Get-AuthenticodeSignature -LiteralPath $installer.FullName
        if ($SignatureRequired -and $signature.Status -ne 'Valid') {
            throw "A valid Authenticode signature is required; status is $($signature.Status)"
        }

        try {
            $manifest = Get-Content -LiteralPath (Join-Path $temporaryDirectory $manifestName) -Raw | ConvertFrom-Json
        }
        catch {
            throw "Release manifest is not valid JSON: $($_.Exception.Message)"
        }
        if ($null -eq $manifest -or $manifest -is [array]) {
            throw 'Release manifest must be a JSON object.'
        }
        $properties = @(
            'product', 'version', 'distribution', 'platform', 'installer', 'publisher',
            'installMode', 'bytes', 'sha256', 'updaterSignature', 'updateFeed',
            'updateFeedSha256', 'signatureStatus', 'signer'
        )
        Assert-ManifestProperties -Manifest $manifest -ExpectedProperties $properties
        if ($manifest.product -cne 'BitQuarry' -or $manifest.version -cne $Version) {
            throw 'Installed manifest product or version is incorrect.'
        }
        if ($manifest.distribution -cne 'installed' -or $manifest.platform -cne 'windows-x64') {
            throw 'Installed manifest distribution or platform is incorrect.'
        }
        if ($manifest.installer -cne $installerName -or $manifest.publisher -cne 'Jivaro LLC') {
            throw 'Installed manifest filename or publisher is incorrect.'
        }
        if ($manifest.installMode -cne 'currentUser') {
            throw "Installed manifest installMode must be 'currentUser'."
        }
        if ([int64]$manifest.bytes -ne $installer.Length -or $manifest.sha256 -cne $installerHash) {
            throw 'Installed manifest size or SHA-256 does not match the installer.'
        }
        if (
            $manifest.updaterSignature -cne "$installerName.sig" -or
            $manifest.updateFeed -cne 'latest.json' -or
            $manifest.updateFeedSha256 -cne $updater.feedSha256
        ) {
            throw 'Installed manifest updater metadata does not match the signed feed.'
        }
        if ($manifest.signatureStatus -cne $signature.Status.ToString()) {
            throw 'Installed manifest signature status does not match the installer.'
        }
        $signer = if ($signature.SignerCertificate) { $signature.SignerCertificate.Subject } else { $null }
        if ($manifest.signer -cne $signer) {
            throw 'Installed manifest signer does not match the installer.'
        }

        [pscustomobject][ordered]@{
            name = $Archive.Name
            distribution = 'installed'
            bytes = $Archive.Length
            sha256 = $ArchiveHash
            expectedVersion = $Version
            entries = 9
            installer = $installerName
            installerBytes = $installer.Length
            installerSha256 = $installerHash
            updaterSignature = $updater.signature
            updateFeed = $updater.feed
            updateFeedSha256 = $updater.feedSha256
            signatureStatus = $signature.Status.ToString()
            signer = $signer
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
    $artifactPattern = '^BitQuarry-v(?<version>' + $script:StrictSemVerBody + ')-windows-x64(?<setup>-setup)?\.exe$'
    if ($artifact.Name -cnotmatch $artifactPattern) {
        throw "Executable filename is not a strict BitQuarry release name: '$($artifact.Name)'."
    }
    $filenameVersion = $Matches.version
    $isSetup = $Matches.ContainsKey('setup') -and -not [string]::IsNullOrEmpty($Matches['setup'])
    if ([string]::IsNullOrWhiteSpace($ExpectedVersion)) {
        $ExpectedVersion = $filenameVersion
    }
    else {
        Assert-StrictSemVer -Value $ExpectedVersion
        if ($ExpectedVersion -cne $filenameVersion) {
            throw "Executable filename version '$filenameVersion' does not match '$ExpectedVersion'."
        }
    }

    $signature = Get-AuthenticodeSignature -LiteralPath $artifact.FullName
    if ($RequireSignature -and $signature.Status -ne 'Valid') {
        throw "A valid Authenticode signature is required; status is $($signature.Status)"
    }
    if ($isSetup) {
        if ($artifact.Length -gt 268435456) { throw 'Installer exceeds the 256 MiB verification limit.' }
        $updater = Assert-UpdaterMetadata `
            -Artifact $artifact `
            -Version $ExpectedVersion `
            -SignaturePath "$($artifact.FullName).sig" `
            -FeedPath (Join-Path $artifact.DirectoryName 'latest.json')
        [pscustomobject][ordered]@{
            name = $artifact.Name
            distribution = 'installed'
            bytes = $artifact.Length
            sha256 = $actualHash
            expectedVersion = $ExpectedVersion
            updaterSignature = $updater.signature
            updateFeed = $updater.feed
            updateFeedSha256 = $updater.feedSha256
            signatureStatus = $signature.Status.ToString()
            signer = if ($signature.SignerCertificate) { $signature.SignerCertificate.Subject } else { $null }
        }
    }
    else {
        $metadata = Assert-ExecutableMetadata -Artifact $artifact -Version $ExpectedVersion
        [pscustomobject][ordered]@{
            name = $artifact.Name
            distribution = 'portable'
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
}
elseif ($artifact.Extension -ieq '.zip') {
    $archivePattern = '^BitQuarry-v(?<version>' + $script:StrictSemVerBody + ')-windows-x64-(?<distribution>portable|installed)\.zip$'
    if ($artifact.Name -cnotmatch $archivePattern) {
        throw "Archive filename is not a strict BitQuarry portable release name: '$($artifact.Name)'."
    }
    $filenameVersion = $Matches.version
    $distribution = $Matches.distribution
    if ([string]::IsNullOrWhiteSpace($ExpectedVersion)) {
        $ExpectedVersion = $filenameVersion
    }
    else {
        Assert-StrictSemVer -Value $ExpectedVersion
        if ($ExpectedVersion -cne $filenameVersion) {
            throw "Archive filename version '$filenameVersion' does not match '$ExpectedVersion'."
        }
    }
    if ($distribution -ceq 'portable') {
        Test-PortableArchive `
            -Archive $artifact `
            -Version $ExpectedVersion `
            -SignatureRequired $RequireSignature.IsPresent `
            -ArchiveHash $actualHash
    }
    else {
        Test-InstalledArchive `
            -Archive $artifact `
            -Version $ExpectedVersion `
            -SignatureRequired $RequireSignature.IsPresent `
            -ArchiveHash $actualHash
    }
}
else {
    throw 'Release artifact must be a versioned BitQuarry executable or release ZIP.'
}
