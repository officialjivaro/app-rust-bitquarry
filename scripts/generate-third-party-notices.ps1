[CmdletBinding()]
param(
    [string]$OutputPath
)

$ErrorActionPreference = "Stop"
$repositoryRoot = Split-Path -Parent $PSScriptRoot
$desktopDirectory = Join-Path $repositoryRoot "apps\desktop"

function Get-OptionalPropertyValue {
    param(
        [AllowNull()][object]$InputObject,
        [Parameter(Mandatory = $true)][string]$Name
    )

    if ($null -eq $InputObject) {
        return $null
    }
    $property = $InputObject.PSObject.Properties[$Name]
    if ($null -eq $property) {
        return $null
    }
    return $property.Value
}

if ([string]::IsNullOrWhiteSpace($OutputPath)) {
    $OutputPath = Join-Path $repositoryRoot "THIRD-PARTY-NOTICES.txt"
}

$lines = [System.Collections.Generic.List[string]]::new()
$lines.Add("BitQuarry third-party software notices")
$lines.Add("Generated from the locked Rust and JavaScript dependency graphs.")
$lines.Add("")
$lines.Add("Rust dependencies")
$lines.Add("-----------------")

Push-Location $repositoryRoot
try {
    $cargoJson = & cargo metadata --locked --filter-platform x86_64-pc-windows-msvc --format-version 1
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata failed"
    }
}
finally {
    Pop-Location
}

$cargoPackages = ($cargoJson | ConvertFrom-Json).packages |
    Where-Object { $_.source }

$rustLineSet = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)
foreach ($package in $cargoPackages) {
    $license = if ($package.license) { $package.license } else { "See package source" }
    $source = if ($package.repository) { $package.repository } else { $package.source }
    [void]$rustLineSet.Add("$($package.name) $($package.version) | $license | $source")
}
$rustLines = [string[]]$rustLineSet
[System.Array]::Sort($rustLines, [System.StringComparer]::Ordinal)
foreach ($line in $rustLines) {
    $lines.Add($line)
}

$lines.Add("")
$lines.Add("JavaScript dependencies (including build and test tooling)")
$lines.Add("--------------------------------------------------------")

# Enumerating installed package manifests works offline and supports both
# pnpm's isolated and hoisted layouts. Over-including build tools is
# intentional: a notice file may list more software than the shipped
# executable uses.
$nodeModules = Join-Path $desktopDirectory "node_modules"
if (-not (Test-Path -LiteralPath $nodeModules -PathType Container)) {
    throw "frontend dependencies are not installed; run pnpm install --frozen-lockfile"
}

$javascriptPackages = Get-ChildItem -LiteralPath $nodeModules -Recurse -File -Filter package.json |
    ForEach-Object {
        try {
            Get-Content -LiteralPath $_.FullName -Raw | ConvertFrom-Json
        }
        catch {
            $null
        }
    } |
    Where-Object {
        $_ -and
        (Get-OptionalPropertyValue -InputObject $_ -Name "name") -and
        (Get-OptionalPropertyValue -InputObject $_ -Name "version")
    }

if (-not $javascriptPackages) {
    throw "no frontend package manifests were found under $nodeModules"
}

$javascriptLineSet = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)
foreach ($package in $javascriptPackages) {
    $licenseValue = Get-OptionalPropertyValue -InputObject $package -Name "license"
    $licensesValue = Get-OptionalPropertyValue -InputObject $package -Name "licenses"
    $repositoryValue = Get-OptionalPropertyValue -InputObject $package -Name "repository"
    $repositoryUrlValue = Get-OptionalPropertyValue -InputObject $repositoryValue -Name "url"
    $homepageValue = Get-OptionalPropertyValue -InputObject $package -Name "homepage"

    $license = if ($licenseValue -is [string]) {
        $licenseValue
    }
    elseif ($licensesValue) {
        ($licensesValue | ForEach-Object {
            if ($_ -is [string]) {
                $_
            }
            else {
                Get-OptionalPropertyValue -InputObject $_ -Name "type"
            }
        }) -join " OR "
    }
    else {
        "See package source"
    }
    $source = if ($repositoryValue -is [string]) {
        $repositoryValue
    }
    elseif ($repositoryUrlValue) {
        $repositoryUrlValue
    }
    elseif ($homepageValue) {
        $homepageValue
    }
    else {
        "npm registry"
    }
    [void]$javascriptLineSet.Add("$($package.name) $($package.version) | $license | $source")
}
$javascriptLines = [string[]]$javascriptLineSet
[System.Array]::Sort($javascriptLines, [System.StringComparer]::Ordinal)
foreach ($line in $javascriptLines) {
    $lines.Add($line)
}

$lines.Add("")
$lines.Add("The complete license texts remain available from each source package.")
$lines.Add("BitQuarry itself is licensed under MIT OR Apache-2.0; see LICENSE-MIT and LICENSE-APACHE.")

$parent = Split-Path -Parent $OutputPath
New-Item -ItemType Directory -Path $parent -Force | Out-Null
$content = ($lines -join "`n") + "`n"
[System.IO.File]::WriteAllText(
    [System.IO.Path]::GetFullPath($OutputPath),
    $content,
    [System.Text.UTF8Encoding]::new($false)
)
Get-Item -LiteralPath $OutputPath
