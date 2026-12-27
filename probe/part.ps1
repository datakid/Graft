$ErrorActionPreference = 'Continue'
function Out2($tag, [scriptblock]$what) { & $what 2>&1 | ForEach-Object { if ("$_".Trim()) { Write-Host "$tag $_" } } }
Add-Type -Namespace W -Name K -MemberDefinition '[DllImport("kernel32.dll", CharSet=CharSet.Unicode)] public static extern uint QueryDosDevice(string name, System.Text.StringBuilder target, uint max);'
function DeviceName($volumePath) {
    $sb = New-Object System.Text.StringBuilder 512
    [void][W.K]::QueryDosDevice($volumePath.TrimEnd('\').Substring(4), $sb, 512)
    $sb.ToString()
}
$xml = 'C:\Windows\System32\Recovery\ReAgent.xml'
$doc = [xml](Get-Content $xml -Raw)
$loader = $doc.WindowsRE.WinreBCD.id
$options = '{' + [guid]::NewGuid().ToString() + '}'
$current = ((bcdedit.exe /enum '{current}' /v) | Select-String '^identifier\s+(\{.+\})').Matches[0].Groups[1].Value
$resume = ((bcdedit.exe /enum '{current}' /v) | Select-String '^resumeobject\s+(\{.+\})').Matches[0].Groups[1].Value
$old = ((bcdedit.exe /enum $loader /v) | Select-String 'ramdisk=.*(\{[0-9a-f-]+\})').Matches[0].Groups[1].Value
function State($tag) {
    Out2 $tag { reagentc.exe /info | Select-String 'status:|location' }
    Out2 "$tag LOG" { Get-Content C:\Windows\Logs\ReAgent\ReAgent.log -Tail 30 | Where-Object { $_ -match 'Warning|Error|returning|disabled|installed' } | Select-Object -Last 4 }
}
State 'Q0'
$os = Get-Partition -DriveLetter C
Resize-Partition -DriveLetter C -Size ($os.Size - 2GB)
$p = New-Partition -DiskNumber $os.DiskNumber -Size 1500MB -DriveLetter R
Format-Volume -DriveLetter R -FileSystem NTFS -Confirm:$false | Out-Null
New-Item -ItemType Directory R:\Recovery\WindowsRE | Out-Null
foreach ($f in 'Winre.wim', 'boot.sdi') {
    $src = "C:\Recovery\WindowsRE\$f"
    cmd /c "attrib -s -h $src"
    Copy-Item -Force -LiteralPath $src R:\Recovery\WindowsRE\$f
}
$volumePath = (Get-Partition -DriveLetter R | Get-Volume).Path
Remove-PartitionAccessPath -DiskNumber $os.DiskNumber -PartitionNumber $p.PartitionNumber -AccessPath R:\
Set-Partition -DiskNumber $os.DiskNumber -PartitionNumber $p.PartitionNumber -GptType '{de94bba4-06d1-4d40-a16a-bfd50179d6ac}'
$volume = DeviceName $volumePath
$diskGuid = (Get-Disk -Number $os.DiskNumber).Guid
$offset = (Get-Partition -DiskNumber $os.DiskNumber -PartitionNumber $p.PartitionNumber).Offset
Write-Host "PLAN volume=$volume disk=$diskGuid offset=$offset partition=$($p.PartitionNumber)"
Out2 'DEL' { bcdedit.exe /delete $loader /f }
Out2 'DEL' { bcdedit.exe /delete $old /f }
$image = "ramdisk=[$volume]\Recovery\WindowsRE\Winre.wim,$options"
$commands = @(
    @('/create', $options, '/d', 'Windows Recovery', '/device'),
    @('/set', $options, 'ramdisksdidevice', "partition=$volume"),
    @('/set', $options, 'ramdisksdipath', '\Recovery\WindowsRE\boot.sdi'),
    @('/create', $loader, '/d', 'Windows Recovery Environment', '/application', 'osloader'),
    @('/set', $loader, 'device', $image),
    @('/set', $loader, 'path', '\windows\system32\winload.efi'),
    @('/set', $loader, 'inherit', '{bootloadersettings}'),
    @('/set', $loader, 'displaymessage', 'Recovery'),
    @('/set', $loader, 'osdevice', $image),
    @('/set', $loader, 'systemroot', '\windows'),
    @('/set', $loader, 'nx', 'OptIn'),
    @('/set', $loader, 'bootmenupolicy', 'Standard'),
    @('/set', $loader, 'winpe', 'yes'),
    @('/set', $loader, 'custom:46000010', 'yes'),
    @('/set', $loader, 'locale', 'en-us'),
    @('/set', '{default}', 'recoverysequence', $loader),
    @('/set', '{default}', 'recoveryenabled', 'yes'),
    @('/set', '{default}', 'displaymessageoverride', 'Recovery'),
    @('/set', $resume, 'recoverysequence', $loader),
    @('/set', $resume, 'recoveryenabled', 'yes'))
foreach ($c in $commands) { Out2 'MAKE' { bcdedit.exe @c } }
State 'Q1'
$doc.WindowsRE.WinreLocation.guid = $diskGuid.ToLower()
$doc.WindowsRE.WinreLocation.offset = "$offset"
$doc.Save($xml)
State 'Q2'
Out2 'DIR' { cmd /c "dir /a \\?\GLOBALROOT$volume\Recovery\WindowsRE" }
Rename-Item C:\Recovery\WindowsRE C:\Recovery\moved
State 'Q3'
