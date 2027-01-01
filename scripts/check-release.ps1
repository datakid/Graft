$ErrorActionPreference = "Stop"

$directories = (Join-Path $env:RUNNER_TEMP "a"), (Join-Path $env:RUNNER_TEMP "a-second-longer-directory")
foreach ($directory in $directories) {
    git clone --quiet --no-hardlinks . $directory
    if ($LASTEXITCODE -ne 0) { throw "clone into $directory failed" }
    Push-Location $directory
    ./scripts/build-release.ps1
    Pop-Location
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
$dumpbin = & $vswhere -latest -products * -find "VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe" | Select-Object -First 1
if (-not $dumpbin) { throw "dumpbin not found" }

$failures = @()
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME ".cargo" }
foreach ($binary in "target\release\graft.exe", "target\release\graft-gui.exe") {
    $copies = @($directories | ForEach-Object { Join-Path $_ $binary })
    $imports = & $dumpbin /nologo /dependents $copies[0]
    if ($LASTEXITCODE -ne 0) { throw "dumpbin failed for $binary" }
    $imports
    if (-not ($imports -match "KERNEL32\.dll")) { throw "T-SEC-01: the import list of $binary is not understood" }
    $network = @($imports -match "(ws2_32|wsock32|mswsock|wininet|winhttp|dnsapi|urlmon|iphlpapi)\.dll")
    if ($network.Count -ne 0) { $failures += "T-SEC-01: $binary has network imports: $network" }

    $text = [System.Text.Encoding]::GetEncoding(28591).GetString([System.IO.File]::ReadAllBytes($copies[0]))
    if ($text.Contains($cargo)) { $failures += "T-REL-03: $binary names the Cargo home $cargo" }

    $hashes = @($copies | ForEach-Object { (Get-FileHash $_ -Algorithm SHA256).Hash })
    "$binary first build  $($hashes[0])"
    "$binary second build $($hashes[1])"
    if ($hashes[0] -ne $hashes[1]) { $failures += "T-REL-03: the two builds of $binary differ" }
}
if ($failures.Count -ne 0) { throw ($failures -join "; ") }
