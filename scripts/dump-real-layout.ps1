param([string]$Out = (Join-Path (Get-Location) "graft-real-layout.txt"))
$ErrorActionPreference = "Stop"

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { throw "run this from an elevated PowerShell" }

Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class RawDiskRead {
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

function Hex-Block([byte[]]$Bytes) {
    $hex = ([BitConverter]::ToString($Bytes)).Replace('-', '').ToLowerInvariant()
    $lines = for ($i = 0; $i -lt $hex.Length; $i += 64) { $hex.Substring($i, [Math]::Min(64, $hex.Length - $i)) }
    return ($lines -join "`n")
}

$systemPartition = Get-Partition -DriveLetter ($env:SystemDrive.TrimEnd(':'))
$disk = Get-Disk -Number $systemPartition.DiskNumber
$sector = [int]$disk.LogicalSectorSize
$total = [int64]($disk.Size / $sector)
$path = "\\.\PhysicalDrive$($disk.Number)"

$head = [RawDiskRead]::Read($path, 0, 34 * $sector)
$tail = [RawDiskRead]::Read($path, ($total - 33) * $sector, 33 * $sector)

$report = New-Object System.Collections.Generic.List[string]
$report.Add("graft real layout dump, read only")
$report.Add("os $([Environment]::OSVersion.VersionString)")
$report.Add("disk_number $($disk.Number)")
$report.Add("bus $($disk.BusType)")
$report.Add("partition_style $($disk.PartitionStyle)")
$report.Add("logical_sector_size $sector")
$report.Add("physical_sector_size $($disk.PhysicalSectorSize)")
$report.Add("size_bytes $($disk.Size)")
$report.Add("total_sectors $total")
$report.Add("")
$report.Add("partitions")
foreach ($p in (Get-Partition -DiskNumber $disk.Number | Sort-Object Offset)) {
    $report.Add("$($p.PartitionNumber)`t$($p.Offset)`t$($p.Size)`t$($p.GptType)`t$($p.Guid)`t$($p.Type)`t$($p.IsBoot)`t$($p.IsSystem)")
}
$report.Add("")
$report.Add("head_lba0_to_33")
$report.Add((Hex-Block $head))
$report.Add("")
$report.Add("tail_last_33_sectors")
$report.Add((Hex-Block $tail))

Set-Content -Path $Out -Value $report -Encoding ascii
Write-Host "wrote $Out"
