$ErrorActionPreference = "Stop"

$directories = (Join-Path $env:RUNNER_TEMP "a"), (Join-Path $env:RUNNER_TEMP "a-second-longer-directory")
$binaries = @()
foreach ($directory in $directories) {
    git clone --quiet --no-hardlinks . $directory
    if ($LASTEXITCODE -ne 0) { throw "clone into $directory failed" }
    Push-Location $directory
    cargo build --release --locked -p graft-cli
    if ($LASTEXITCODE -ne 0) { throw "release build in $directory failed" }
    Pop-Location
    $binaries += Join-Path $directory "target\release\graft.exe"
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
$dumpbin = & $vswhere -latest -products * -find "VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe" | Select-Object -First 1
if (-not $dumpbin) { throw "dumpbin not found" }
$imports = & $dumpbin /nologo /dependents $binaries[0]
if ($LASTEXITCODE -ne 0) { throw "dumpbin failed" }
$imports
if (-not ($imports -match "KERNEL32\.dll")) { throw "T-SEC-01: the import list is not understood" }
$network = @($imports -match "(ws2_32|wsock32|mswsock|wininet|winhttp|dnsapi|urlmon|iphlpapi)\.dll")
if ($network.Count -ne 0) { throw "T-SEC-01: network imports: $network" }

$hashes = @($binaries | ForEach-Object { (Get-FileHash $_ -Algorithm SHA256).Hash })
"first build  $($hashes[0])"
"second build $($hashes[1])"
if ($hashes[0] -ne $hashes[1]) {
    $left = [IO.File]::ReadAllBytes($binaries[0])
    $right = [IO.File]::ReadAllBytes($binaries[1])
    "sizes $($left.Length) $($right.Length)"
    $readable = { param($bytes) [regex]::Matches([Text.Encoding]::ASCII.GetString($bytes), "[ -~]{6,}") | ForEach-Object { $_.Value } | Where-Object { $_ -match "[\\/]|\.rs|\.c|graft" } | Sort-Object -Unique }
    Compare-Object (& $readable $left) (& $readable $right) | Select-Object -First 20 | ForEach-Object { "$($_.SideIndicator) $($_.InputObject.Substring(0, [Math]::Min(200, $_.InputObject.Length)))" }
    throw "T-REL-03: the two builds differ"
}
