[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$InstallerPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$installer = (Resolve-Path -LiteralPath $InstallerPath).Path
$installDirectory = Join-Path $env:LOCALAPPDATA "BitQuarry"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\BitQuarry"
$torrentClass = "HKCU:\Software\Classes\Jivaro.BitQuarry.torrent"
$magnetClass = "HKCU:\Software\Classes\Jivaro.BitQuarry.magnet"
$torrentExtension = "HKCU:\Software\Classes\.torrent"
$directMagnet = "HKCU:\Software\Classes\magnet"
$capabilities = "HKCU:\Software\Jivaro\BitQuarry\Capabilities"
$registeredApplications = "HKCU:\Software\RegisteredApplications"
$dataDirectory = Join-Path $env:USERPROFILE "Jivaro\BitQuarry"

foreach ($path in @($installDirectory, $uninstallKey, $torrentClass, $magnetClass, $capabilities)) {
    if (Test-Path -LiteralPath $path) {
        throw "Integration testing requires a clean BitQuarry installation state: $path"
    }
}

function Get-RegistryDefault {
    param([Parameter(Mandatory = $true)][string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { return $null }
    return (Get-Item -LiteralPath $Path).GetValue('', $null, 'DoNotExpandEnvironmentNames')
}

function Invoke-SilentExecutable {
    param([Parameter(Mandatory = $true)][string]$Path)
    $process = Start-Process -FilePath $Path -ArgumentList '/S' -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0) {
        throw "$([System.IO.Path]::GetFileName($Path)) failed with exit code $($process.ExitCode)."
    }
}

$torrentDefaultBefore = Get-RegistryDefault -Path $torrentExtension
$magnetDefaultBefore = Get-RegistryDefault -Path $directMagnet
$dataExistedBefore = Test-Path -LiteralPath $dataDirectory
$installedByTest = $false

try {
    Invoke-SilentExecutable -Path $installer
    $installedByTest = $true

    foreach ($path in @($uninstallKey, $torrentClass, $magnetClass, $capabilities)) {
        if (-not (Test-Path -LiteralPath $path)) { throw "Installer did not create required key: $path" }
    }
    if ((Get-RegistryDefault -Path $torrentExtension) -cne $torrentDefaultBefore) {
        throw "Installer changed the .torrent default handler."
    }
    if ((Get-RegistryDefault -Path $directMagnet) -cne $magnetDefaultBefore) {
        throw "Installer changed the direct magnet default handler."
    }
    $openWith = Get-ItemPropertyValue -LiteralPath "$torrentExtension\OpenWithProgids" -Name "Jivaro.BitQuarry.torrent"
    if ($null -ne $openWith -and $openWith -cne '') { throw "Unexpected .torrent OpenWithProgids data." }
    $registered = Get-ItemPropertyValue -LiteralPath $registeredApplications -Name "BitQuarry"
    if ($registered -cne "Software\Jivaro\BitQuarry\Capabilities") {
        throw "BitQuarry was not registered through Windows capabilities."
    }

    # Re-running the same installer exercises the per-user upgrade/repair path.
    Invoke-SilentExecutable -Path $installer
    if (-not (Test-Path -LiteralPath (Join-Path $installDirectory 'BitQuarry.exe'))) {
        throw "Installed executable is missing after the upgrade test."
    }

    $uninstaller = Join-Path $installDirectory "uninstall.exe"
    Invoke-SilentExecutable -Path $uninstaller
    $installedByTest = $false

    foreach ($path in @($installDirectory, $uninstallKey, $torrentClass, $magnetClass, $capabilities)) {
        if (Test-Path -LiteralPath $path) { throw "Uninstall left a BitQuarry-owned path: $path" }
    }
    if ((Get-RegistryDefault -Path $torrentExtension) -cne $torrentDefaultBefore) {
        throw "Uninstall did not restore the .torrent default handler."
    }
    if ((Get-RegistryDefault -Path $directMagnet) -cne $magnetDefaultBefore) {
        throw "Uninstall changed the magnet default handler."
    }
    if ($dataExistedBefore -and -not (Test-Path -LiteralPath $dataDirectory)) {
        throw "Uninstall removed the existing BitQuarry user-data directory."
    }

    [pscustomobject][ordered]@{
        installer = $installer
        installMode = 'currentUser'
        upgrade = 'passed'
        torrentDefaultPreserved = $true
        magnetDefaultPreserved = $true
        userDataPreserved = (-not $dataExistedBefore) -or (Test-Path -LiteralPath $dataDirectory)
        uninstall = 'passed'
    }
}
finally {
    if ($installedByTest -and (Test-Path -LiteralPath (Join-Path $installDirectory 'uninstall.exe'))) {
        Invoke-SilentExecutable -Path (Join-Path $installDirectory 'uninstall.exe')
    }
}
