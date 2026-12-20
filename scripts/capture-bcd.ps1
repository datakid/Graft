param([Parameter(Mandatory = $true)][string]$Out)
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$work = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
$system = Join-Path $env:SystemRoot 'System32'
$result = Join-Path $Out 'RESULT.txt'

function Note([string]$text) {
    Add-Content -Path $result -Value $text -Encoding ascii
}

function Run([string]$name, [string]$command) {
    $file = Join-Path $Out ($name + '.txt')
    cmd /c "$command > `"$file`" 2>&1"
    Note ("{0}: exit {1}: {2}" -f $name, $LASTEXITCODE, $command)
}

Set-Content -Path $result -Value 'capture-bcd' -Encoding ascii
$firmware = (Get-ItemProperty 'HKLM:\System\CurrentControlSet\Control').PEFirmwareType
Note "PEFirmwareType: $firmware (1 bios, 2 uefi)"
Note ("os: " + (Get-CimInstance Win32_OperatingSystem).Caption)

$vhd = Join-Path $work 'graft-bcd-capture.vhd'
$lines = @(
    "create vdisk file=`"$vhd`" maximum=256 type=expandable",
    "select vdisk file=`"$vhd`"",
    'attach vdisk'
)
$script = Join-Path $work 'diskpart-bcd-capture.txt'
Set-Content -Path $script -Value $lines -Encoding ascii
$dpOut = Join-Path $Out 'diskpart.txt'
cmd /c "diskpart /s `"$script`" > `"$dpOut`" 2>&1"
Note "diskpart: exit $LASTEXITCODE"
$disk = Get-DiskImage -ImagePath $vhd | Get-Disk
Note ("esp disk before: number={0} style={1} bus={2}" -f $disk.Number, $disk.PartitionStyle, $disk.BusType)
try {
    Initialize-Disk -Number $disk.Number -PartitionStyle GPT
    $esp = New-Partition -DiskNumber $disk.Number -Size 100MB -GptType '{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}'
    Format-Volume -Partition $esp -FileSystem FAT32 -NewFileSystemLabel GRAFTESP -Confirm:$false | Out-Null
    Add-PartitionAccessPath -DiskNumber $disk.Number -PartitionNumber $esp.PartitionNumber -AccessPath 'T:\'
} catch {
    Note ("partitioning failed: " + $_.Exception.Message)
}
if (-not (Test-Path 'T:\')) {
    Note 'ESP letter T: missing, stopping'
    Get-Disk | Out-String | Add-Content -Path $result -Encoding ascii
    Get-Partition -DiskNumber $disk.Number | Out-String | Add-Content -Path $result -Encoding ascii
    exit 0
}

Run 'fw_before' "`"$system\bcdedit.exe`" /enum firmware"
Run 'fw_before_v' "`"$system\bcdedit.exe`" /enum {fwbootmgr} /v"
Run 'bcdboot_help' "`"$system\bcdboot.exe`" /?"
Run 'bcdboot_run' "`"$system\bcdboot.exe`" $env:SystemRoot /s T: /f UEFI"
Run 'fw_after' "`"$system\bcdedit.exe`" /enum firmware"
Run 'fw_after_v' "`"$system\bcdedit.exe`" /enum {fwbootmgr} /v"
Run 'enum_all_v' "`"$system\bcdedit.exe`" /store T:\EFI\Microsoft\Boot\BCD /enum all /v"
Run 'enum_all' "`"$system\bcdedit.exe`" /store T:\EFI\Microsoft\Boot\BCD /enum all"
Run 'enum_bootmgr_v' "`"$system\bcdedit.exe`" /store T:\EFI\Microsoft\Boot\BCD /enum {bootmgr} /v"
Run 'enum_osloader_v' "`"$system\bcdedit.exe`" /store T:\EFI\Microsoft\Boot\BCD /enum osloader /v"
Run 'tree' 'dir T:\ /s /a'

$files = Get-ChildItem -Path 'T:\' -Recurse -File -Force -ErrorAction SilentlyContinue
$hashes = $files | ForEach-Object {
    $h = (Get-FileHash -Path $_.FullName -Algorithm SHA256).Hash
    "{0} {1} {2}" -f $h, $_.Length, $_.FullName
}
Set-Content -Path (Join-Path $Out 'hashes.txt') -Value $hashes -Encoding ascii

$loader = 'T:\EFI\Microsoft\Boot\bootmgfw.efi'
if (Test-Path $loader) {
    New-Item -ItemType Directory -Force -Path 'T:\EFI\Boot' | Out-Null
    Copy-Item -Path $loader -Destination 'T:\EFI\Boot\bootx64.efi'
    $a = (Get-FileHash -Path $loader -Algorithm SHA256).Hash
    $b = (Get-FileHash -Path 'T:\EFI\Boot\bootx64.efi' -Algorithm SHA256).Hash
    Note "fallback copy identical: $($a -eq $b)"
}
Run 'enum_after_fallback_v' "`"$system\bcdedit.exe`" /store T:\EFI\Microsoft\Boot\BCD /enum all /v"

$disk = Get-DiskImage -ImagePath $vhd | Get-Disk
Note ("esp disk: number={0} style={1} bus={2}" -f $disk.Number, $disk.PartitionStyle, $disk.BusType)
$part = Get-Partition -DiskNumber $disk.Number | Where-Object { $_.DriveLetter -eq 'T' }
Note ("esp partition: guid={0} type={1} offset={2} size={3}" -f $part.Guid, $part.GptType, $part.Offset, $part.Size)
$sys = Get-Partition -DriveLetter ($env:SystemDrive.Substring(0, 1))
Note ("system partition: guid={0} disk={1} number={2}" -f $sys.Guid, $sys.DiskNumber, $sys.PartitionNumber)
$sysDisk = Get-Disk -Number $sys.DiskNumber
Note ("system disk guid={0} style={1}" -f $sysDisk.Guid, $sysDisk.PartitionStyle)
Note ("esp disk guid={0}" -f $disk.Guid)
