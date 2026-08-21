[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$ArtifactPath,
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Notes = "A new BitQuarry release is available.",
    [string]$BaseUrl = "https://jtorrent.net/bitquarry/updates",
    [string]$OutputPath,
    [string]$KeyDirectory = (Join-Path $env:USERPROFILE "Jivaro\ReleaseKeys\BitQuarry"),
    [switch]$AllowInsecureLocalhost
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if ($Version -cnotmatch '^(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$') {
    throw "Version must be strict SemVer."
}
if ($Notes.Length -gt 2000) { throw "Release notes cannot exceed 2,000 characters." }

$baseUri = $null
if (-not [Uri]::TryCreate($BaseUrl, [UriKind]::Absolute, [ref]$baseUri)) {
    throw "BaseUrl must be an absolute URL."
}
if (
    -not [string]::IsNullOrEmpty($baseUri.UserInfo) -or
    -not [string]::IsNullOrEmpty($baseUri.Query) -or
    -not [string]::IsNullOrEmpty($baseUri.Fragment)
) {
    throw "BaseUrl cannot contain credentials, a query, or a fragment."
}
$isSecure = $baseUri.Scheme -ceq [Uri]::UriSchemeHttps
$isAllowedLocalTest = (
    $AllowInsecureLocalhost -and
    $baseUri.Scheme -ceq [Uri]::UriSchemeHttp -and
    $baseUri.Host -ceq '127.0.0.1'
)
if (-not $isSecure -and -not $isAllowedLocalTest) {
    throw "Updater feeds require HTTPS; only explicit 127.0.0.1 test fixtures may use HTTP."
}

$artifact = Get-Item -LiteralPath (Resolve-Path -LiteralPath $ArtifactPath)
if ($artifact.Length -le 0 -or $artifact.Length -gt 268435456) {
    throw "Updater artifact size must be between 1 byte and 256 MiB."
}
$privateKey = Join-Path $KeyDirectory "updater.key"
$credentialFile = Join-Path $KeyDirectory "updater.password.dpapi"
if (-not (Test-Path -LiteralPath $privateKey -PathType Leaf) -or -not (Test-Path -LiteralPath $credentialFile -PathType Leaf)) {
    throw "The external BitQuarry updater key or DPAPI credential is missing."
}

$protectedPassword = (Get-Content -LiteralPath $credentialFile -Raw).Trim()
$securePassword = ConvertTo-SecureString $protectedPassword
$protectedPassword = $null
$pointer = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($securePassword)
try {
    $password = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($pointer)
    $repositoryRoot = [System.IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
    $desktopDirectory = Join-Path $repositoryRoot "apps\desktop"
    $tauri = Join-Path $desktopDirectory "node_modules\.bin\tauri.cmd"
    if (-not (Test-Path -LiteralPath $tauri -PathType Leaf)) {
        throw "The pinned Tauri CLI is missing; run pnpm install in apps/desktop."
    }
    Push-Location $desktopDirectory
    try {
        $null = & $tauri signer sign --private-key-path $privateKey --password $password $artifact.FullName 2>&1
        if ($LASTEXITCODE -ne 0) { throw "Tauri updater signing failed with exit code $LASTEXITCODE." }
    }
    finally {
        Pop-Location
    }
}
finally {
    if ($pointer -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($pointer) }
    $password = $null
}

$signaturePath = "$($artifact.FullName).sig"
if (-not (Test-Path -LiteralPath $signaturePath -PathType Leaf)) {
    throw "The detached updater signature was not created."
}
$signature = (Get-Content -LiteralPath $signaturePath -Raw).Trim()
if ([string]::IsNullOrWhiteSpace($OutputPath)) {
    $OutputPath = Join-Path $artifact.DirectoryName "latest.json"
}
$outputFull = [System.IO.Path]::GetFullPath($OutputPath)
$feed = [ordered]@{
    version = $Version
    notes = $Notes
    pub_date = (Get-Date).ToUniversalTime().ToString('o')
    url = "$($baseUri.AbsoluteUri.TrimEnd('/'))/$([Uri]::EscapeDataString($artifact.Name))"
    signature = $signature
    size = $artifact.Length
}
$feedJson = $feed | ConvertTo-Json
[System.IO.File]::WriteAllText(
    $outputFull,
    $feedJson,
    [System.Text.UTF8Encoding]::new($false)
)
$feedHash = (Get-FileHash -LiteralPath $outputFull -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath "$outputFull.sha256" -Value "$feedHash  $([System.IO.Path]::GetFileName($outputFull))" -Encoding ascii

[pscustomobject][ordered]@{
    artifact = $artifact.FullName
    signature = $signaturePath
    feed = $outputFull
    version = $Version
    bytes = $artifact.Length
    feedSha256 = $feedHash
}
