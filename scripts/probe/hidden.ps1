$ErrorActionPreference = "Continue"
Add-Type -Namespace Graft -Name Raw -MemberDefinition @'
[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern Microsoft.Win32.SafeHandles.SafeFileHandle CreateFile(string name, uint access, uint share, System.IntPtr security, uint disposition, uint flags, System.IntPtr template);
[DllImport("kernel32.dll", SetLastError = true)] public static extern bool DeviceIoControl(Microsoft.Win32.SafeHandles.SafeFileHandle handle, uint code, System.IntPtr input, uint inputSize, System.IntPtr output, uint outputSize, out uint returned, System.IntPtr overlapped);
'@

function Vhd([string]$path, [string[]]$commands) {
    Set-Content -Path "$env:TEMP\vhd.txt" -Value (@("select vdisk file=""$path""") + $commands)
    $null = diskpart.exe /s "$env:TEMP\vhd.txt"
}

function New-Vhd([string]$path) {
    Set-Content -Path "$env:TEMP\vhd.txt" -Value @("create vdisk file=""$path"" maximum=1024 type=fixed", "select vdisk file=""$path""", "attach vdisk")
    $null = diskpart.exe /s "$env:TEMP\vhd.txt"
    return (Get-DiskImage -ImagePath $path | Get-Disk).Number
}

function Read-Disk([int]$number, [long]$offset, [int]$length) {
    $handle = [Graft.Raw]::CreateFile("\\.\PhysicalDrive$number", [uint32]2147483648, 3, [IntPtr]::Zero, 3, 0, [IntPtr]::Zero)
    $stream = New-Object System.IO.FileStream($handle, [System.IO.FileAccess]::Read)
    $null = $stream.Seek($offset, "Begin")
    $bytes = New-Object byte[] $length
    $done = 0
    while ($done -lt $length) {
        $count = $stream.Read($bytes, $done, $length - $done)
        if ($count -le 0) { break }
        $done += $count
    }
    $stream.Dispose()
    return ,$bytes
}

function Write-Disk([int]$number, [long]$offset, [byte[]]$bytes) {
    $handle = [Graft.Raw]::CreateFile("\\.\PhysicalDrive$number", [uint32]3221225472, 3, [IntPtr]::Zero, 3, 0, [IntPtr]::Zero)
    $stream = New-Object System.IO.FileStream($handle, [System.IO.FileAccess]::Write)
    $null = $stream.Seek($offset, "Begin")
    $stream.Write($bytes, 0, $bytes.Length)
    $stream.Flush()
    $stream.Dispose()
}

function Count-Changed([byte[]]$left, [byte[]]$right) {
    $sectors = @()
    $total = 0
    for ($i = 0; $i -lt $left.Length; $i += 512) {
        if ([BitConverter]::ToString($left, $i, 512) -ne [BitConverter]::ToString($right, $i, 512)) {
            $total++
            if ($sectors.Count -lt 24) { $sectors += $i / 512 }
        }
    }
    return "$total first=$($sectors -join ',')"
}

foreach ($variant in "asis", "locked") {
    Write-Host "==== $variant"
    $random = New-Object System.Random 7
    $sourcePath = "$env:TEMP\src-$variant.vhd"
    $copyPath = "$env:TEMP\dst-$variant.vhd"
    mountvol.exe /E
    $source = New-Vhd $sourcePath
    Initialize-Disk -Number $source -PartitionStyle GPT
    $part = New-Partition -DiskNumber $source -Size 500MB -AssignDriveLetter
    $letter = "$($part.DriveLetter)"
    $null = $part | Format-Volume -FileSystem NTFS -NewFileSystemLabel "OEMRESTORE" -Confirm:$false
    $data = New-Object byte[] 3145729
    $random.NextBytes($data)
    [System.IO.File]::WriteAllBytes("$($letter):\vendor.bin", $data)
    $hash = (Get-FileHash "$($letter):\vendor.bin").Hash
    Remove-PartitionAccessPath -DiskNumber $source -PartitionNumber $part.PartitionNumber -AccessPath "$($letter):\"
    Set-Partition -DiskNumber $source -PartitionNumber $part.PartitionNumber -GptType "{de94bba4-06d1-4d40-a16a-bfd50179d6ac}" -IsHidden $true -NoDefaultDriveLetter $true
    $part = Get-Partition -DiskNumber $source -PartitionNumber $part.PartitionNumber
    Write-Host "source hidden=$($part.IsHidden) noletter=$($part.NoDefaultDriveLetter) paths=$($part.AccessPaths -join ' ')"
    Write-Host "graft probe sees:"
    & .\target\debug\graft.exe probe 2>&1 | ForEach-Object { "  $_" } | Select-String -Pattern "disk $source |OEMRESTORE|no volumes" | ForEach-Object { Write-Host $_ }
    $volume = @($part.AccessPaths | Where-Object { $_ -like "\\?\Volume*" })[0]
    if ($variant -eq "locked" -and $volume) {
        $handle = [Graft.Raw]::CreateFile($volume.TrimEnd("\"), [uint32]2147483648, 3, [IntPtr]::Zero, 3, 0, [IntPtr]::Zero)
        $returned = [uint32]0
        $locked = [Graft.Raw]::DeviceIoControl($handle, 0x00090018, [IntPtr]::Zero, 0, [IntPtr]::Zero, 0, [ref]$returned, [IntPtr]::Zero)
        $dismounted = [Graft.Raw]::DeviceIoControl($handle, 0x00090020, [IntPtr]::Zero, 0, [IntPtr]::Zero, 0, [ref]$returned, [IntPtr]::Zero)
        Write-Host "locked=$locked dismounted=$dismounted"
    }
    $offset = $part.Offset
    $whole = Read-Disk $source 0 (1024MB)
    if ($handle) { $handle.Dispose(); $handle = $null }
    Vhd $sourcePath @("detach vdisk")
    mountvol.exe /N
    $copy = New-Vhd $copyPath
    Write-Disk $copy 0 $whole
    mountvol.exe /E
    Update-Disk -Number $copy
    Set-Disk -Number $copy -IsOffline $false
    Start-Sleep -Seconds 30
    $before = New-Object byte[] (500MB)
    [Array]::Copy($whole, $offset, $before, 0, 500MB)
    $after = Read-Disk $copy $offset (500MB)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $same = [BitConverter]::ToString($sha.ComputeHash($before)) -eq [BitConverter]::ToString($sha.ComputeHash($after))
    Write-Host "after 30 s on the copy: unchanged=$same"
    if (-not $same) {
        foreach ($chunk in 0..124) {
            $a = New-Object byte[] (4MB); $b = New-Object byte[] (4MB)
            [Array]::Copy($before, $chunk * 4MB, $a, 0, 4MB)
            [Array]::Copy($after, $chunk * 4MB, $b, 0, 4MB)
            if ([BitConverter]::ToString($sha.ComputeHash($a)) -ne [BitConverter]::ToString($sha.ComputeHash($b))) {
                Write-Host "chunk $chunk changed sectors=$(Count-Changed $a $b)"
            }
        }
    }
    $found = Get-Partition -DiskNumber $copy | Where-Object { $_.Offset -eq $offset }
    Set-Partition -DiskNumber $copy -PartitionNumber $found.PartitionNumber -GptType "{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}" -IsHidden $false -NoDefaultDriveLetter $false
    Add-PartitionAccessPath -DiskNumber $copy -PartitionNumber $found.PartitionNumber -AssignDriveLetter
    Start-Sleep -Seconds 5
    $seen = Get-Partition -DiskNumber $copy -PartitionNumber $found.PartitionNumber | Get-Volume
    Write-Host "copy label=$($seen.FileSystemLabel) fs=$($seen.FileSystem) letter=$($seen.DriveLetter)"
    $there = (Get-FileHash "$($seen.DriveLetter):\vendor.bin" -ErrorAction SilentlyContinue).Hash
    Write-Host "vendor.bin present=$([bool]$there) same=$($there -eq $hash)"
    Vhd $copyPath @("detach vdisk")
}
mountvol.exe /E
