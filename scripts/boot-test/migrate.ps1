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

Show "SRC-WINRE" { reagentc.exe /info }
Show "SRC-XML" { Get-Content C:\Windows\System32\Recovery\ReAgent.xml }
Show "SRC-BCD" { bcdedit.exe /enum all }
$xmlBefore = (Get-FileHash C:\Windows\System32\Recovery\ReAgent.xml).Hash
$current = (bcdedit.exe /enum "{current}" | Select-String "recoverysequence\s+(\{[0-9a-fA-F-]+\})" | Select-Object -First 1)
$sourceRecovery = if ($current) { $current.Matches[0].Groups[1].Value } else { "" }

Get-Disk | ForEach-Object { Say "DISK number=$($_.Number) size=$($_.Size) style=$($_.PartitionStyle) serial=$($_.SerialNumber)" }
$target = Get-Disk | Where-Object { $_.Size -eq 85899345920 } | Select-Object -First 1
if (-not $target) { Say "ERROR no destination disk"; return }
$number = "$($target.Number)"

$null = Graft "probe" @("probe", "--destination", $number)
$found = Get-Content "$out\probe.txt" | Where-Object { $_ -match "^\s+disk $number .*serial (.+)$" } | Select-Object -First 1
if (-not ($found -match "serial (.+)$")) { Say "ERROR no serial in the probe output"; return }
$serial = $Matches[1].Trim()
Say "SERIAL $serial"

$null = Graft "plan" @("plan", "--destination", $number)
$run = @(Graft "run" @("run", "--destination", $number, "--confirm-serial", $serial, "--confirm-destroy", "ERASE $serial", "--accept-warnings", $serial, "--evidence", "$($Letter):\evidence"))[-1]
$verify = -1
$record = Get-ChildItem "$($Letter):\evidence" -Recurse -Filter manifest.tsv -ErrorAction SilentlyContinue | Select-Object -First 1
if ($record) {
    $verify = @(Graft "verify" @("verify", "--evidence", $record.DirectoryName, "--destination", $number))[-1]
}
$parts = Get-Partition -DiskNumber $number
$letters = @{
    S = $parts | Where-Object { $_.GptType -eq "{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}" }
    W = $parts | Where-Object { $_.GptType -eq "{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}" } | Sort-Object Size -Descending | Select-Object -First 1
    R = $parts | Where-Object { $_.GptType -eq "{de94bba4-06d1-4d40-a16a-bfd50179d6ac}" } | Select-Object -First 1
}
foreach ($letter in $letters.Keys) {
    if ($letters[$letter]) {
        "select disk $number", "select partition $($letters[$letter].PartitionNumber)", "assign letter=$letter" | Set-Content C:\graft-test\assign.txt
        Show "ASSIGN" { diskpart.exe /s C:\graft-test\assign.txt }
    }
}
Show "DST-RE" { cmd.exe /c "dir /a /s /b R:\" }
Show "DST-XML-BEFORE" { Get-Content W:\Windows\System32\Recovery\ReAgent.xml }
Show "SETRE" { reagentc.exe /setreimage /path R:\Recovery\WindowsRE /target W:\Windows }
Say "SETREEXIT $LASTEXITCODE"
Show "DST-XML-AFTER" { Get-Content W:\Windows\System32\Recovery\ReAgent.xml }
$store = "S:\EFI\Microsoft\Boot\BCD"
Show "DST-BCD-BEFORE" { bcdedit.exe /store $store /enum all }
$written = Get-Content W:\Windows\System32\Recovery\ReAgent.xml -Raw
$id = $sourceRecovery
if ($written -match 'WinreBCD id="(\{[0-9a-fA-F-]+\})"' -and $Matches[1] -notmatch "^\{0{8}-") { $id = $Matches[1] }
Say "RECOVERYID $id"
if ($id) {
    $image = "ramdisk=[R:]\Recovery\WindowsRE\Winre.wim,{ramdiskoptions}"
    Show "BCDW" { bcdedit.exe /store $store /create "{ramdiskoptions}" }
    Show "BCDW" { bcdedit.exe /store $store /set "{ramdiskoptions}" ramdisksdidevice partition=R: }
    Show "BCDW" { bcdedit.exe /store $store /set "{ramdiskoptions}" ramdisksdipath \Recovery\WindowsRE\boot.sdi }
    Show "BCDW" { bcdedit.exe /store $store /create $id /d "Windows Recovery Environment" /application osloader }
    Show "BCDW" { bcdedit.exe /store $store /set $id device $image }
    Show "BCDW" { bcdedit.exe /store $store /set $id osdevice $image }
    Show "BCDW" { bcdedit.exe /store $store /set $id path \windows\system32\winload.efi }
    Show "BCDW" { bcdedit.exe /store $store /set $id systemroot \windows }
    Show "BCDW" { bcdedit.exe /store $store /set $id nx OptIn }
    Show "BCDW" { bcdedit.exe /store $store /set $id detecthal yes }
    Show "BCDW" { bcdedit.exe /store $store /set $id winpe yes }
    Show "BCDW" { bcdedit.exe /store $store /set "{default}" recoverysequence $id }
    Show "BCDW" { bcdedit.exe /store $store /set "{default}" recoveryenabled yes }
}
Show "DST-BCD-AFTER" { bcdedit.exe /store $store /enum all }
Show "SRC-WINRE-AFTER" { reagentc.exe /info }
Show "SRC-BCD-AFTER" { bcdedit.exe /enum all }
Say "SRCXML unchanged=$($xmlBefore -eq (Get-FileHash C:\Windows\System32\Recovery\ReAgent.xml).Hash)"
Copy-Item C:\graft-test\agent.log "$out\agent.log" -Force
Say "MIGRATED run=$run verify=$verify"
