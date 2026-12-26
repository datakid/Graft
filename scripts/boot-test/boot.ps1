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
function Show([string]$tag, $lines) {
    foreach ($line in $lines) { if ("$line".Trim()) { Say "$tag $("$line".TrimEnd())" } }
}
function State([string]$n) {
    Show "INFO$n" (reagentc.exe /info 2>&1)
    Show "XML$n" (Get-Content C:\Windows\System32\Recovery\ReAgent.xml -ErrorAction SilentlyContinue)
    Show "BCD$n" (bcdedit.exe /enum all 2>&1)
    Show "LOG$n" (Get-Content C:\Windows\Logs\ReAgent\ReAgent.log -Tail 70 -ErrorAction SilentlyContinue)
}
State "1"
$re = Get-Partition | Where-Object { $_.GptType -eq "{de94bba4-06d1-4d40-a16a-bfd50179d6ac}" } | Select-Object -First 1
Say "REPART disk=$($re.DiskNumber) number=$($re.PartitionNumber) guid=$($re.Guid) offset=$($re.Offset)"
Say "DISKGUID $((Get-Disk -Number $re.DiskNumber).Guid)"
Add-PartitionAccessPath -DiskNumber $re.DiskNumber -PartitionNumber $re.PartitionNumber -AccessPath "R:\"
Start-Sleep -Seconds 5
Show "REXML" (Get-Content R:\Recovery\WindowsRE\ReAgent.xml -ErrorAction SilentlyContinue)
Remove-PartitionAccessPath -DiskNumber $re.DiskNumber -PartitionNumber $re.PartitionNumber -AccessPath "R:\"
Show "DISABLE" (reagentc.exe /disable 2>&1)
State "2"
Show "ENABLE" (reagentc.exe /enable 2>&1)
State "3"
Show "SETRE" (reagentc.exe /setreimage /path "\\?\GLOBALROOT\device\harddisk$($re.DiskNumber)\partition$($re.PartitionNumber)\Recovery\WindowsRE" 2>&1)
Show "ENABLE2" (reagentc.exe /enable 2>&1)
State "4"
Say "DONE-BOOT"
