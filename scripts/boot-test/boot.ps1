$disk = Get-Partition -DriveLetter C | Get-Disk
Say "BOOT size=$($disk.Size) serial=$($disk.SerialNumber) disks=$(@(Get-Disk).Count)"
Get-Partition -DiskNumber $disk.Number | ForEach-Object { Say "PARTITION number=$($_.PartitionNumber) type=$($_.GptType) size=$($_.Size) letter=$($_.DriveLetter)" }
Dump-Table "BOOT" $disk.Number
$good = 0
$bad = 0
foreach ($line in Get-Content C:\graft-test\payload.sha256) {
    $hash, $path = $line -split " ", 2
    if ((Get-FileHash $path -Algorithm SHA256 -ErrorAction SilentlyContinue).Hash -eq $hash) { $good++ } else { $bad++ }
}
Say "PAYLOAD good=$good bad=$bad"
$layout = @(Get-Layout $disk.Number)
$layout | ForEach-Object { Say "COPYLAYOUT $_" }
$wanted = @(Get-Content C:\graft-test\layout.txt)
Say "LAYOUT partitions=$($wanted.Count) same=$([int](($layout -join '|') -eq ($wanted -join '|')))"
$letter = "$((Get-Volume | Where-Object { $_.FileSystemLabel -eq "GRAFTDATA" } | Select-Object -First 1).DriveLetter)"
$good = 0
$bad = 0
foreach ($line in Get-Content C:\graft-test\data.sha256) {
    $hash, $path = $line -split " ", 2
    if ($letter -and (Get-FileHash "$($letter):\$path" -Algorithm SHA256 -ErrorAction SilentlyContinue).Hash -eq $hash) { $good++ } else { $bad++ }
}
Say "DATA good=$good bad=$bad"
Say "DATALETTER $letter"
foreach ($part in @(Get-Partition -DiskNumber $disk.Number | Where-Object { $_.Size -in 300MB, 500MB })) {
    Set-Partition -DiskNumber $disk.Number -PartitionNumber $part.PartitionNumber -GptType "{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}"
    Set-Partition -DiskNumber $disk.Number -PartitionNumber $part.PartitionNumber -IsHidden $false -NoDefaultDriveLetter $false
    Add-PartitionAccessPath -DiskNumber $disk.Number -PartitionNumber $part.PartitionNumber -AssignDriveLetter
}
$good = 0
$bad = 0
foreach ($line in Get-Content C:\graft-test\vendor.sha256) {
    $hash, $label = $line -split " ", 2
    $found = Get-VendorHash $label
    if ($found -eq $hash) { $good++ } else { $bad++; Say "VENDORBAD $label $found" }
}
Say "VENDOR good=$good bad=$bad"
try { Say "SECUREBOOT $(Confirm-SecureBootUEFI)" } catch { Say "SECUREBOOT unknown $_" }
reagentc.exe /info 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "WINRE $_" } }
bcdedit.exe /enum "{current}" 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "BCD $_" } }
chkdsk.exe C: /scan 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "CHKDSK $_" } }
Say "CHKDSKEXIT $LASTEXITCODE"
$off = [bool](mountvol.exe | Select-String 'not mounted automatically')
Say "AUTOMOUNT off=$([int]$off)"
Say "DONE-BOOT"
