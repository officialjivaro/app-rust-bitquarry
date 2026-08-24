[CmdletBinding()]
param(
    [string]$CurrentVersion = "0.5.0",
    [string]$FixtureVersion = "0.5.1",
    [switch]$SkipBuild
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$script:Utf8NoBom = [System.Text.UTF8Encoding]::new($false)

function Write-Utf8NoBom {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Value
    )
    [System.IO.File]::WriteAllText(
        [System.IO.Path]::GetFullPath($Path),
        $Value,
        $script:Utf8NoBom
    )
}

$repositoryRoot = [System.IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$desktopDirectory = Join-Path $repositoryRoot "apps\desktop"
$distDirectory = Join-Path $repositoryRoot "dist"
$targetDirectory = if ([string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
    Join-Path $repositoryRoot "target"
} else {
    [System.IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)
}
$artifact = Join-Path $distDirectory "BitQuarry-v$CurrentVersion-windows-x64-setup.exe"
$executable = Join-Path $targetDirectory "release\BitQuarry.exe"
$feed = Join-Path $distDirectory "latest.json"
$feedHash = "$feed.sha256"
$missingFeed = "$feed.missing-test"
$validFeedText = $null

if (-not (Test-Path -LiteralPath $artifact -PathType Leaf)) {
    throw "Build the installed fixture artifact first: $artifact"
}

& (Join-Path $PSScriptRoot "sign-update.ps1") `
    -ArtifactPath $artifact `
    -Version $FixtureVersion `
    -Notes "Local signed update fixture." `
    -BaseUrl "http://127.0.0.1:18420" `
    -AllowInsecureLocalhost `
    -OutputPath $feed | Out-Null

if (-not $SkipBuild) {
    Push-Location $desktopDirectory
    try {
        & (Join-Path $desktopDirectory "node_modules\.bin\tauri.cmd") build `
            --config src-tauri/tauri.updater-test.conf.json `
            --no-bundle -- `
            --locked --no-default-features --features installed-build
        if ($LASTEXITCODE -ne 0) { throw "Updater fixture build failed with exit code $LASTEXITCODE." }
    }
    finally {
        Pop-Location
    }
}

if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
    throw "Updater fixture executable is missing: $executable"
}

$server = Start-Job -ArgumentList $distDirectory -ScriptBlock {
    param($Root)
    $listener = [System.Net.HttpListener]::new()
    $listener.Prefixes.Add('http://127.0.0.1:18420/')
    $listener.Start()
    try {
        while ($true) {
            $context = $listener.GetContext()
            $name = [Uri]::UnescapeDataString($context.Request.Url.AbsolutePath.TrimStart('/'))
            if ($name -eq '__shutdown') {
                $context.Response.StatusCode = 204
                $context.Response.Close()
                break
            }
            $candidate = [System.IO.Path]::GetFullPath((Join-Path $Root $name))
            $rootFull = [System.IO.Path]::GetFullPath($Root).TrimEnd('\') + '\'
            if (-not $candidate.StartsWith($rootFull, [System.StringComparison]::OrdinalIgnoreCase) -or -not (Test-Path -LiteralPath $candidate -PathType Leaf)) {
                $context.Response.StatusCode = 404
                $context.Response.Close()
                continue
            }
            $bytes = [System.IO.File]::ReadAllBytes($candidate)
            $context.Response.ContentLength64 = $bytes.Length
            $context.Response.ContentType = if ($candidate.EndsWith('.json')) { 'application/json' } else { 'application/octet-stream' }
            $context.Response.OutputStream.Write($bytes, 0, $bytes.Length)
            $context.Response.Close()
        }
    }
    finally {
        $listener.Stop()
    }
}

function Invoke-UpdateVerification {
    param(
        [Parameter(Mandatory = $true)][string]$Scenario,
        [Parameter(Mandatory = $true)][bool]$ShouldSucceed
    )

    $process = Start-Process -FilePath $executable -ArgumentList '--verify-signed-update' -WindowStyle Hidden -Wait -PassThru
    $succeeded = $process.ExitCode -eq 0
    if ($succeeded -ne $ShouldSucceed) {
        $expectation = if ($ShouldSucceed) { 'accepted' } else { 'rejected' }
        throw "Update fixture scenario '$Scenario' was not $expectation (exit code $($process.ExitCode))."
    }
}

function Stop-FixtureServer {
    if ($server.State -ne 'Running') { return }
    try {
        $request = [System.Net.WebRequest]::CreateHttp('http://127.0.0.1:18420/__shutdown')
        $request.Timeout = 2000
        $response = $request.GetResponse()
        $response.Dispose()
    }
    catch {
        # Cleanup below still handles a listener that exited between the state check and request.
    }
    $null = Wait-Job -Job $server -Timeout 5
    if ($server.State -eq 'Running') {
        Stop-Job -Job $server -ErrorAction SilentlyContinue
    }
}

try {
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        Start-Sleep -Milliseconds 100
        $ready = try {
            $request = [System.Net.WebRequest]::CreateHttp('http://127.0.0.1:18420/latest.json')
            $request.Timeout = 500
            $response = $request.GetResponse()
            $response.Dispose()
            $true
        }
        catch { $false }
    } until ($ready -or [DateTime]::UtcNow -ge $deadline)
    if (-not $ready) { throw "Local update fixture server did not start." }

    $validFeedText = Get-Content -LiteralPath $feed -Raw
    Invoke-UpdateVerification -Scenario 'valid signed artifact' -ShouldSucceed $true

    $tampered = $validFeedText | ConvertFrom-Json
    $signatureText = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($tampered.signature))
    $signatureLines = @($signatureText -split '\r?\n')
    if ($signatureLines.Count -lt 2 -or $signatureLines[1].Length -lt 2) {
        throw 'The updater signature does not have the expected minisign structure.'
    }
    $replacement = if ($signatureLines[1][0] -eq 'A') { 'B' } else { 'A' }
    $signatureLines[1] = $replacement + $signatureLines[1].Substring(1)
    $tampered.signature = [Convert]::ToBase64String(
        [Text.Encoding]::UTF8.GetBytes($signatureLines -join "`n")
    )
    Write-Utf8NoBom -Path $feed -Value ($tampered | ConvertTo-Json)
    Invoke-UpdateVerification -Scenario 'tampered signature' -ShouldSucceed $false

    Write-Utf8NoBom -Path $feed -Value '{not-json'
    Invoke-UpdateVerification -Scenario 'malformed feed' -ShouldSucceed $false

    Write-Utf8NoBom -Path $feed -Value $validFeedText
    Move-Item -LiteralPath $feed -Destination $missingFeed
    try {
        Invoke-UpdateVerification -Scenario 'missing feed' -ShouldSucceed $false
    }
    finally {
        Move-Item -LiteralPath $missingFeed -Destination $feed
    }

    $downgrade = $validFeedText | ConvertFrom-Json
    $downgrade.version = '0.2.0'
    Write-Utf8NoBom -Path $feed -Value ($downgrade | ConvertTo-Json)
    Invoke-UpdateVerification -Scenario 'downgrade or replayed version' -ShouldSucceed $false

    $missingSize = $validFeedText | ConvertFrom-Json
    $missingSize.PSObject.Properties.Remove('size')
    Write-Utf8NoBom -Path $feed -Value ($missingSize | ConvertTo-Json)
    Invoke-UpdateVerification -Scenario 'missing bounded-size metadata' -ShouldSucceed $false

    Write-Utf8NoBom -Path $feed -Value $validFeedText
    Stop-FixtureServer
    Invoke-UpdateVerification -Scenario 'offline feed' -ShouldSucceed $false

    [pscustomobject][ordered]@{
        validSignedFixture = 'accepted'
        invalidSignature = 'rejected'
        malformedFeed = 'rejected'
        missingFeed = 'rejected'
        downgradeOrReplay = 'rejected'
        missingSize = 'rejected'
        offlineFeed = 'failed-closed'
        transport = 'local-test-only-http'
        productionTransport = 'https-only'
    }
}
finally {
    if (Test-Path -LiteralPath $missingFeed -PathType Leaf) {
        if (Test-Path -LiteralPath $feed -PathType Leaf) {
            Remove-Item -LiteralPath $feed -Force
        }
        Move-Item -LiteralPath $missingFeed -Destination $feed
    }
    Stop-FixtureServer
    Remove-Job -Job $server -Force -ErrorAction SilentlyContinue
    if ($null -ne $validFeedText) {
        Write-Utf8NoBom -Path $feed -Value $validFeedText
        $hash = (Get-FileHash -LiteralPath $feed -Algorithm SHA256).Hash.ToLowerInvariant()
        Set-Content -LiteralPath $feedHash -Value "$hash  latest.json" -Encoding ascii
    }
}
