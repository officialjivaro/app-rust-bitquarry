[CmdletBinding()]
param(
    [string]$KeyDirectory = (Join-Path $env:USERPROFILE "Jivaro\ReleaseKeys\BitQuarry"),
    [string]$BackupDirectory
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$keyDirectoryFull = [System.IO.Path]::GetFullPath($KeyDirectory)
$privateKey = Join-Path $keyDirectoryFull "updater.key"
$publicKey = "$privateKey.pub"
$credentialFile = Join-Path $keyDirectoryFull "updater.password.dpapi"
$metadataFile = Join-Path $keyDirectoryFull "key-metadata.json"

foreach ($path in @($privateKey, $publicKey, $credentialFile, $metadataFile)) {
    if (Test-Path -LiteralPath $path) {
        throw "Refusing to replace an existing updater key asset: $path"
    }
}

New-Item -ItemType Directory -Path $keyDirectoryFull -Force | Out-Null
$identity = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
$acl = [System.Security.AccessControl.DirectorySecurity]::new()
$acl.SetAccessRuleProtection($true, $false)
$rule = [System.Security.AccessControl.FileSystemAccessRule]::new(
    $identity,
    [System.Security.AccessControl.FileSystemRights]::FullControl,
    [System.Security.AccessControl.InheritanceFlags]'ContainerInherit, ObjectInherit',
    [System.Security.AccessControl.PropagationFlags]::None,
    [System.Security.AccessControl.AccessControlType]::Allow
)
$acl.AddAccessRule($rule)
Set-Acl -LiteralPath $keyDirectoryFull -AclObject $acl

$random = [byte[]]::new(32)
[System.Security.Cryptography.RandomNumberGenerator]::Fill($random)
$password = [Convert]::ToBase64String($random).TrimEnd('=').Replace('+', '-').Replace('/', '_')
$securePassword = ConvertTo-SecureString -String $password -AsPlainText -Force
$protectedPassword = ConvertFrom-SecureString -SecureString $securePassword
Set-Content -LiteralPath $credentialFile -Value $protectedPassword -Encoding ascii

$repositoryRoot = [System.IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$desktopDirectory = Join-Path $repositoryRoot "apps\desktop"
$tauri = Join-Path $desktopDirectory "node_modules\.bin\tauri.cmd"
if (-not (Test-Path -LiteralPath $tauri -PathType Leaf)) {
    throw "The pinned Tauri CLI is missing; run pnpm install in apps/desktop."
}
Push-Location $desktopDirectory
try {
    $null = & $tauri signer generate --ci --password $password --write-keys $privateKey 2>&1
    if ($LASTEXITCODE -ne 0) { throw "Tauri updater key generation failed with exit code $LASTEXITCODE." }
}
finally {
    Pop-Location
    $password = $null
    [Array]::Clear($random, 0, $random.Length)
}

if (-not (Test-Path -LiteralPath $privateKey -PathType Leaf) -or -not (Test-Path -LiteralPath $publicKey -PathType Leaf)) {
    throw "Tauri did not create the expected updater key pair."
}

$publicKeyText = (Get-Content -LiteralPath $publicKey -Raw).Trim()
$metadata = [ordered]@{
    product = "BitQuarry"
    owner = "Jivaro LLC"
    purpose = "Tauri updater artifact signatures"
    createdAt = (Get-Date).ToUniversalTime().ToString('o')
    privateKey = $privateKey
    publicKey = $publicKey
    credential = $credentialFile
    publicKeyValue = $publicKeyText
    offlineBackup = if ($BackupDirectory) { "created" } else { "required" }
}
$metadata | ConvertTo-Json | Set-Content -LiteralPath $metadataFile -Encoding utf8

if ($BackupDirectory) {
    $backupFull = [System.IO.Path]::GetFullPath($BackupDirectory)
    if ([System.IO.Path]::GetPathRoot($backupFull) -eq [System.IO.Path]::GetPathRoot($keyDirectoryFull)) {
        throw "BackupDirectory must be on a different volume so the recovery copy is genuinely offline-capable."
    }
    New-Item -ItemType Directory -Path $backupFull -Force | Out-Null
    Copy-Item -LiteralPath $privateKey, $publicKey, $metadataFile -Destination $backupFull
    $recoveryPassword = ConvertFrom-SecureString -SecureString $securePassword -AsPlainText
    Set-Content -LiteralPath (Join-Path $backupFull "RECOVERY-PASSWORD.txt") -Value $recoveryPassword -Encoding ascii
    $recoveryPassword = $null
}

[pscustomobject][ordered]@{
    keyDirectory = $keyDirectoryFull
    publicKey = $publicKeyText
    privateKeyProtected = $true
    localCredentialProtectedWithDpapi = $true
    offlineBackup = if ($BackupDirectory) { "created" } else { "required" }
}
