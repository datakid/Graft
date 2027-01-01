$ErrorActionPreference = "Continue"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Say([string]$text) {
    Add-Content -Path C:\graft-test\agent.log -Value $text
    try {
        $port = New-Object System.IO.Ports.SerialPort "COM1", 115200
        $port.Encoding = [System.Text.Encoding]::UTF8
        $port.Open()
        $port.WriteLine("GRAFT-$text")
        $port.Close()
    } catch {
        Add-Content -Path C:\graft-test\agent.log -Value "serial: $_"
    }
}

function Get-Layout([int]$number) {
    Get-Partition -DiskNumber $number | Sort-Object Offset | ForEach-Object {
        "$($_.GptType) $($_.Size) hidden=$([int]$_.IsHidden) noletter=$([int]$_.NoDefaultDriveLetter)"
    }
}

function Get-VendorHash([string]$label) {
    $volume = Get-Volume | Where-Object { $_.FileSystemLabel -eq $label } | Select-Object -First 1
    if (-not $volume) { return "missing" }
    try {
        $stream = [System.IO.File]::OpenRead("$($volume.Path)vendor.bin")
        try { return (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash } finally { $stream.Dispose() }
    } catch {
        return "unreadable $_"
    }
}

function Stop-Machine {
    Say "SHUTDOWN"
    shutdown.exe /s /t 5
}

Add-Type -Namespace Probe -Name Raw -MemberDefinition '[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern Microsoft.Win32.SafeHandles.SafeFileHandle CreateFile(string name, uint access, uint share, System.IntPtr security, uint disposition, uint flags, System.IntPtr template);'

function Dump-Table([string]$tag, [int]$number) {
    Get-Partition -DiskNumber $number -ErrorAction SilentlyContinue | Sort-Object Offset | ForEach-Object {
        $volume = $_ | Get-Volume -ErrorAction SilentlyContinue
        Say "DUMP $tag OS n=$($_.PartitionNumber) first=$($_.Offset / 512) size=$($_.Size) label=$($volume.FileSystemLabel) letter=$($_.DriveLetter)"
    }
    try {
        $handle = [Probe.Raw]::CreateFile("\\.\PhysicalDrive$number", [uint32]2147483648, 3, [IntPtr]::Zero, 3, 0, [IntPtr]::Zero)
        $stream = New-Object System.IO.FileStream($handle, [System.IO.FileAccess]::Read)
        $bytes = New-Object byte[] 17408
        $null = $stream.Read($bytes, 0, 17408)
        $stream.Dispose()
        foreach ($slot in 0..127) {
            $at = 1024 + $slot * 128
            $type = New-Object System.Guid (,[byte[]]$bytes[$at..($at + 15)])
            if ($type -ne [guid]::Empty) {
                Say "DUMP $tag RAW slot=$slot first=$([BitConverter]::ToUInt64($bytes, $at + 32)) last=$([BitConverter]::ToUInt64($bytes, $at + 40)) name=$([System.Text.Encoding]::Unicode.GetString($bytes, $at + 56, 72).Trim([char]0))"
            }
        }
    } catch {
        Say "DUMP $tag RAW unreadable $_"
    }
}
