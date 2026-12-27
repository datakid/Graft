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
$rid = ([xml](Get-Content C:\Windows\System32\Recovery\ReAgent.xml -Raw)).WindowsRE.WinreBCD.id
function Out2($tag, [scriptblock]$what) { & $what 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "$tag $_" } } }
function Info($tag) { Out2 $tag { reagentc.exe /info | Select-String 'status:|location|identifier' } }
function Log($tag, $n) { Out2 $tag { Get-Content C:\Windows\Logs\ReAgent\ReAgent.log | Where-Object { $_ -notmatch 'DISM|-----|Parameters|Enter |Exit ' } | Select-Object -Last $n | ForEach-Object { $_ -replace ', (Info|Warning|Error)\s+\[ReAgentc\.exe\]', ' $1' } } }
Info 'F0'
Log 'F0LOG' 60
Out2 'XML' { Get-Content C:\Windows\System32\Recovery\ReAgent.xml | Select-String 'WinreBCD|WinreLocation|InstallState|Staged|Scheduled' }
Out2 'CFILES' { Get-ChildItem C:\Windows\System32\Recovery, C:\Recovery -Recurse -Force | ForEach-Object { "$($_.Length) $($_.Attributes) $($_.FullName)" } }
$re = Get-Partition -DiskNumber $disk.Number | Where-Object { $_.GptType -eq '{de94bba4-06d1-4d40-a16a-bfd50179d6ac}' }
Say "RE number=$($re.PartitionNumber) guid=$($re.Guid) offset=$($re.Offset) paths=$($re.AccessPaths -join ' ')"
Out2 'MNT' { mountvol.exe }
Add-PartitionAccessPath -DiskNumber $disk.Number -PartitionNumber $re.PartitionNumber -AccessPath R:\
Out2 'RFILES' { cmd.exe /c "dir /a /s R:\" }
Out2 'RVOL' { fsutil.exe fsinfo ntfsinfo R: }
Info 'F1'
$opt = ((bcdedit.exe /enum $rid /v) | Select-String 'ramdisk=.*(\{[0-9a-f-]+\})').Matches[0].Groups[1].Value
Out2 'OPTRAW' { reg.exe query "HKLM\BCD00000000\Objects\$opt" /s }
Out2 'E1' { bcdedit.exe /set $rid device "ramdisk=[R:]\Recovery\WindowsRE\Winre.wim,$opt" }
Out2 'E1' { bcdedit.exe /set $rid osdevice "ramdisk=[R:]\Recovery\WindowsRE\Winre.wim,$opt" }
Out2 'E1' { bcdedit.exe /set $opt ramdisksdidevice partition=R: }
Info 'E1'
Log 'E1LOG' 6
Remove-PartitionAccessPath -DiskNumber $disk.Number -PartitionNumber $re.PartitionNumber -AccessPath R:\
Info 'E2'
Log 'E2LOG' 6
Out2 'E3' { reagentc.exe /disable }
Out2 'E3' { reagentc.exe /enable }
Info 'E3'
Log 'E3LOG' 40
reagentc.exe /boottore 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "BOOTTORE $_" } }
shutdown.exe /r /t 15
exit
