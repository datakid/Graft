param([string]$Letter)
$out = "$($Letter):\log"
New-Item -ItemType Directory -Force -Path $out | Out-Null

function Graft([string]$name, [string[]]$arguments) {
    Say "STEP $name"
    & C:\graft-test\graft.exe @arguments 2>&1 | ForEach-Object {
        $line = "$_"
        Add-Content -Path "$out\$name.txt" -Value $line
        Say "$name $line"
    }
    $code = $LASTEXITCODE
    Say "EXIT $name=$code"
    return $code
}

New-Item -ItemType Directory -Force -Path C:\graft-test\payload | Out-Null
$random = New-Object System.Random 7
$lines = foreach ($index in 1..24) {
    $bytes = New-Object byte[] (($index * 1048576) + $index)
    $random.NextBytes($bytes)
    $path = "C:\graft-test\payload\file$index.bin"
    [System.IO.File]::WriteAllBytes($path, $bytes)
    "$((Get-FileHash $path -Algorithm SHA256).Hash) $path"
}
Set-Content -Path C:\graft-test\payload.sha256 -Value $lines

Get-Disk | ForEach-Object { Say "DISK number=$($_.Number) size=$($_.Size) style=$($_.PartitionStyle) serial=$($_.SerialNumber)" }
$target = Get-Disk | Where-Object { $_.Size -eq 85899345920 } | Select-Object -First 1
if (-not $target) { Say "ERROR no destination disk"; return }
$number = "$($target.Number)"

$null = Graft "probe" @("probe", "--destination", $number)
$found = Get-Content "$out\probe.txt" | Where-Object { $_ -match "^\s+disk $number .*serial (.+)$" } | Select-Object -First 1
if (-not ($found -match "serial (.+)$")) { Say "ERROR no serial in the probe output"; return }
$serial = $Matches[1].Trim()
Say "SERIAL $serial"

. C:\graft-test\winre-probe.ps1
Show-State "SOURCE"
Get-Partition | ForEach-Object { Say "PART disk=$($_.DiskNumber) number=$($_.PartitionNumber) guid=$($_.Guid) offset=$($_.Offset)" }
$null = Graft "plan" @("plan", "--destination", $number)
$run = @(Graft "run" @("run", "--destination", $number, "--confirm-serial", $serial, "--confirm-destroy", "ERASE $serial", "--accept-warnings", $serial, "--evidence", "$($Letter):\evidence"))[-1]
$verify = -1
$record = Get-ChildItem "$($Letter):\evidence" -Recurse -Filter manifest.tsv -ErrorAction SilentlyContinue | Select-Object -First 1
if ($record) {
    $verify = @(Graft "verify" @("verify", "--evidence", $record.DirectoryName, "--destination", $number))[-1]
}
Offline-Probe
Copy-Item C:\graft-test\agent.log "$out\agent.log" -Force
Say "MIGRATED run=$run verify=$verify"
