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
