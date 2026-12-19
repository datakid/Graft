param([Parameter(Mandatory = $true)][string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path

Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class RawDisk {
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern SafeFileHandle CreateFileW(string name, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool SetFilePointerEx(SafeFileHandle handle, long distance, out long position, uint method);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool ReadFile(SafeFileHandle handle, byte[] buffer, uint count, out uint read, IntPtr overlapped);
    public static byte[] Read(string path, long offset, int length) {
        using (SafeFileHandle handle = CreateFileW(path, 0x80000000u, 3u, IntPtr.Zero, 3u, 0u, IntPtr.Zero)) {
            if (handle.IsInvalid) throw new IOException("CreateFile failed " + Marshal.GetLastWin32Error());
            long position;
            if (!SetFilePointerEx(handle, offset, out position, 0u)) throw new IOException("SetFilePointerEx failed " + Marshal.GetLastWin32Error());
            byte[] buffer = new byte[length];
            uint read;
            if (!ReadFile(handle, buffer, (uint)length, out read, IntPtr.Zero)) throw new IOException("ReadFile failed " + Marshal.GetLastWin32Error());
            if (read != length) throw new IOException("short read " + read);
            return buffer;
        }
    }
}
'@

function Save-Vector([string]$Kind, [byte[]]$Bytes) {
    $hex = ([BitConverter]::ToString($Bytes)).Replace('-', '').ToLowerInvariant()
    $lines = for ($i = 0; $i -lt $hex.Length; $i += 64) { $hex.Substring($i, [Math]::Min(64, $hex.Length - $i)) }
    Set-Content -Path (Join-Path $Out "$Kind.hex") -Value $lines -Encoding ascii
    $sha = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($Bytes)).Replace('-', '').ToLowerInvariant()
    Set-Content -Path (Join-Path $Out "$Kind.sha256") -Value $sha -Encoding ascii
    Write-Host "$Kind $($Bytes.Length) bytes sha256 $sha"
}

$vhd = Join-Path $env:RUNNER_TEMP 'graft-vector.vhd'
if (Test-Path $vhd) { Remove-Item $vhd -Force }
$create = @"
create vdisk file="$vhd" maximum=128 type=fixed
select vdisk file="$vhd"
attach vdisk
convert gpt
create partition efi size=100
format quick fs=fat32 label="SYSTEM"
create partition msr size=16
create partition primary
format quick fs=ntfs label="Windows"
detail disk
list partition
"@
$scriptPath = Join-Path $env:RUNNER_TEMP 'graft-diskpart-create.txt'
Set-Content -Path $scriptPath -Value $create -Encoding ascii
diskpart /s $scriptPath | Tee-Object -FilePath (Join-Path $Out 'diskpart.txt')
if ($LASTEXITCODE -ne 0) { throw "diskpart failed with exit code $LASTEXITCODE" }

$disk = Get-DiskImage -ImagePath $vhd | Get-Disk
$number = $disk.Number
$sector = [int]$disk.LogicalSectorSize
if ($sector -ne 512) { throw "expected 512 byte sectors, found $sector" }
$sectors = [long]($disk.Size / $sector)
$path = "\\.\PhysicalDrive$number"

$disk | Format-List * | Out-File -FilePath (Join-Path $Out 'get-disk.txt') -Encoding ascii
Get-Partition -DiskNumber $number | Format-List * | Out-File -FilePath (Join-Path $Out 'get-partition.txt') -Encoding ascii
$os = Get-CimInstance Win32_OperatingSystem
@(
    "os $($os.Caption) $($os.Version) build $($os.BuildNumber)",
    "image $($env:ImageOS) $($env:ImageVersion)",
    "disk number $number sector size $sector sectors $sectors",
    "tool diskpart $((Get-Item "$env:SystemRoot\System32\diskpart.exe").VersionInfo.FileVersion)"
) | Set-Content -Path (Join-Path $Out 'provenance.txt') -Encoding ascii

Save-Vector 'protective_mbr' ([RawDisk]::Read($path, 0, $sector))
Save-Vector 'gpt_header_512' ([RawDisk]::Read($path, [long]$sector, $sector))
Save-Vector 'gpt_entries_512' ([RawDisk]::Read($path, [long]2 * $sector, 32 * $sector))
Save-Vector 'backup_header' ([RawDisk]::Read($path, ($sectors - 1) * $sector, $sector))
$esp = Get-Partition -DiskNumber $number | Where-Object { $_.GptType -eq '{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}' } | Select-Object -First 1
if ($null -eq $esp) { throw 'no EFI system partition found' }
Save-Vector 'fat32_esp_boot' ([RawDisk]::Read($path, [long]$esp.Offset, $sector))

$detach = @"
select vdisk file="$vhd"
detach vdisk
"@
$detachPath = Join-Path $env:RUNNER_TEMP 'graft-diskpart-detach.txt'
Set-Content -Path $detachPath -Value $detach -Encoding ascii
diskpart /s $detachPath | Out-Null

$lines = New-Object System.Collections.Generic.List[string]
for ($i = 1; $i -le 50; $i++) {
    $file = Join-Path $env:RUNNER_TEMP "graft-guid-$i.vhd"
    if (Test-Path $file) { Remove-Item $file -Force }
    $attach = @"
create vdisk file="$file" maximum=8 type=fixed
select vdisk file="$file"
attach vdisk
convert gpt
detail disk
"@
    $attachPath = Join-Path $env:RUNNER_TEMP "graft-guid-attach-$i.txt"
    Set-Content -Path $attachPath -Value $attach -Encoding ascii
    $text = (diskpart /s $attachPath | Out-String)
    if ($LASTEXITCODE -ne 0) { throw "diskpart failed for disk $i" }
    $match = [regex]::Match($text, 'Disk ID: (\{[0-9A-Fa-f-]{36}\})')
    if (-not $match.Success) { throw "no Disk ID in diskpart output for disk $i" }
    $number = (Get-DiskImage -ImagePath $file | Get-Disk).Number
    $header = [RawDisk]::Read("\\.\PhysicalDrive$number", 512, 512)
    $wire = ([BitConverter]::ToString($header, 56, 16)).Replace('-', '').ToLowerInvariant()
    $lines.Add("$wire`t$($match.Groups[1].Value)")
    $detach = @"
select vdisk file="$file"
detach vdisk
"@
    $detachPath = Join-Path $env:RUNNER_TEMP "graft-guid-detach-$i.txt"
    Set-Content -Path $detachPath -Value $detach -Encoding ascii
    diskpart /s $detachPath | Out-Null
    Remove-Item $file -Force
}
$body = (($lines -join "`n") + "`n")
[IO.File]::WriteAllText((Join-Path $Out 'guid_pairs.txt'), $body, (New-Object Text.ASCIIEncoding))
$digest = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([Text.Encoding]::ASCII.GetBytes($body))).Replace('-', '').ToLowerInvariant()
Set-Content -Path (Join-Path $Out 'guid_pairs.sha256') -Value $digest -Encoding ascii
Write-Host "guid_pairs $($lines.Count) lines sha256 $digest"
