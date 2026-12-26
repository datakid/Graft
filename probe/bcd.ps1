$ErrorActionPreference = 'Continue'
function Out2($tag, [scriptblock]$what) {
    & $what 2>&1 | ForEach-Object { if ("$_".Trim()) { Write-Host "$tag $_" } }
}
$xml = 'C:\Windows\System32\Recovery\ReAgent.xml'
function State($tag) {
    Out2 $tag { reagentc.exe /info }
}
$wim = 'C:\Windows\System32\Recovery\Winre.wim'
State 'P0'
Out2 'FIND' { Get-ChildItem C:\Windows\System32\Recovery, C:\Recovery -Recurse -Force -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Length) $($_.FullName)" } }
if (-not ((reagentc.exe /info) -match 'status:\s+Enabled') -and -not (Test-Path $wim)) {
    Out2 'ADK' { choco install windows-adk-winpe -y --no-progress | Select-Object -Last 8 }
    $pe = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit\Windows Preinstallation Environment' -Recurse -Filter winpe.wim -ErrorAction SilentlyContinue | Sort-Object { $_.FullName -notmatch $env:PROCESSOR_ARCHITECTURE.ToLower() } | Select-Object -First 1
    if ($pe) { New-Item -ItemType Directory -Force (Split-Path $wim) | Out-Null; Copy-Item $pe.FullName $wim -Force; Write-Host "ADK using $($pe.FullName)" }
    Out2 'ADK' { reagentc.exe /setreimage /path C:\Windows\System32\Recovery }
}
State 'S0'
Out2 'PART' { Get-Partition | Format-Table DiskNumber, PartitionNumber, DriveLetter, Offset, Size, Type -AutoSize | Out-String -Width 200 }
if (-not ((reagentc.exe /info) -match 'status:\s+Enabled')) {
    Out2 'EN' { reagentc.exe /enable }
    State 'S1'
}
Out2 'XML' { Get-Content $xml }
Out2 'BCD' { bcdedit.exe /enum all /v }
function Raw($tag, $id) { Out2 $tag { reg.exe query "HKLM\BCD00000000\Objects\$id" /s } }
$loader = ([xml](Get-Content $xml -Raw)).WindowsRE.WinreBCD.id
$entry = (bcdedit.exe /enum $loader /v) -join "`n"
if ($entry -notmatch 'device\s+ramdisk=\[(.+?)\](.*)\\Winre\.wim,(\{[0-9a-f-]+\})') { Write-Host "NOENTRY $loader"; exit 0 }
$volume = $Matches[1]; $directory = $Matches[2]; $options = $Matches[3]
Write-Host "PLAN loader=$loader volume=$volume directory=$directory options=$options"
$current = ((bcdedit.exe /enum '{current}' /v) | Select-String '^identifier\s+(\{.+\})').Matches[0].Groups[1].Value
$resume = ((bcdedit.exe /enum '{current}' /v) | Select-String '^resumeobject\s+(\{.+\})').Matches[0].Groups[1].Value
Raw 'RAWL' $loader
Raw 'RAWO' $options
Raw 'RAWC' $current
function Make($store, $opt) {
    $s = @(); if ($store) { $s = @('/store', $store) }
    $image = "ramdisk=[$volume]$directory\Winre.wim,$opt"
    $commands = @(
        @('/create', $opt, '/d', 'Windows Recovery', '/device'),
        @('/set', $opt, 'ramdisksdidevice', "partition=$volume"),
        @('/set', $opt, 'ramdisksdipath', "$directory\boot.sdi"),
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
        @('/set', $loader, 'locale', 'en-us'),
        @('/set', '{default}', 'recoverysequence', $loader),
        @('/set', '{default}', 'recoveryenabled', 'yes'),
        @('/set', '{default}', 'displaymessageoverride', 'Recovery'),
        @('/set', $resume, 'recoverysequence', $loader),
        @('/set', $resume, 'recoveryenabled', 'yes'))
    foreach ($c in $commands) { Out2 'MAKE' { bcdedit.exe @s @c } }
}
function Remove($opt) {
    Out2 'DEL' { bcdedit.exe /delete $loader /f }
    Out2 'DEL' { bcdedit.exe /delete $opt /f }
}
Remove $options
State 'S2'
$mine = '{' + [guid]::NewGuid().ToString() + '}'
Make $null $mine
State 'S3'
Raw 'NEWL' $loader
Raw 'NEWO' $mine
Raw 'NEWC' $current
Remove $mine
State 'S4'
bcdedit.exe /export C:\store.bcd | Out-Null
$mine = '{' + [guid]::NewGuid().ToString() + '}'
Make 'C:\store.bcd' $mine
Out2 'IMP' { bcdedit.exe /import C:\store.bcd }
State 'S5'
Raw 'IMPL' $loader
Out2 'BCD5' { bcdedit.exe /enum all /v }
Out2 'LOG' { Get-Content C:\Windows\Logs\ReAgent\ReAgent.log -Tail 60 | Where-Object { $_ -notmatch 'DISM|-----' } }
Out2 'MARK' { bcdedit.exe /set $loader custom:46000010 yes }
State 'S6'
Raw 'MARKL' $loader
Remove $mine
State 'S7'
bcdedit.exe /export C:\store2.bcd | Out-Null
$mine = '{' + [guid]::NewGuid().ToString() + '}'
Make 'C:\store2.bcd' $mine
Out2 'MARK' { bcdedit.exe /store C:\store2.bcd /set $loader custom:46000010 yes }
Out2 'IMP' { bcdedit.exe /import C:\store2.bcd }
State 'S8'
