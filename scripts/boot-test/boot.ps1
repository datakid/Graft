$disk = Get-Partition -DriveLetter C | Get-Disk
Say "BOOT size=$($disk.Size) serial=$($disk.SerialNumber) disks=$(@(Get-Disk).Count)"
Get-Partition -DiskNumber $disk.Number | ForEach-Object { Say "PARTITION number=$($_.PartitionNumber) type=$($_.GptType) size=$($_.Size) letter=$($_.DriveLetter)" }
$good = 0
$bad = 0
foreach ($line in Get-Content C:\graft-test\payload.sha256) {
    $hash, $path = $line -split " ", 2
    if ((Get-FileHash $path -Algorithm SHA256 -ErrorAction SilentlyContinue).Hash -eq $hash) { $good++ } else { $bad++ }
}
Say "PAYLOAD good=$good bad=$bad"
try { Say "SECUREBOOT $(Confirm-SecureBootUEFI)" } catch { Say "SECUREBOOT unknown $_" }
reagentc.exe /info 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "WINRE $_" } }
bcdedit.exe /enum "{current}" 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "BCD $_" } }
chkdsk.exe C: /scan 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "CHKDSK $_" } }
Say "CHKDSKEXIT $LASTEXITCODE"
. C:\graft-test\winre-probe.ps1
Show-State "COPY"
Show "ENABLE" (reagentc.exe /enable 2>&1)
Say "ENABLE-EXIT $LASTEXITCODE"
Show-State "ENABLED"
Say "DONE-BOOT"
