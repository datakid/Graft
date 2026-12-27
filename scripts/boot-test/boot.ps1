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
bcdedit.exe /enum all 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "ALLBCD $_" } }
Say "DONE-BOOT"
$auto = (Get-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Services\mountmgr -Name NoAutoMount -ErrorAction SilentlyContinue).NoAutoMount
Say "AUTOMOUNT NoAutoMount=$auto"
mountvol.exe | Select-String 'NOT MOUNTABLE|NOT mounted automatically|not mounted automatically' | ForEach-Object { Say "MNT $_" }
if ((reagentc.exe /info) -notmatch 'status:\s+Enabled') {
    Get-Content C:\Windows\Logs\ReAgent\ReAgent.log | Where-Object { $_ -match 'Warning|Error' -and $_ -notmatch 'DISM' } | Select-Object -Last 8 | ForEach-Object { Say "REAGENTLOG $_" }
}
reagentc.exe /boottore 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "BOOTTORE $_" } }
shutdown.exe /r /t 15
exit
