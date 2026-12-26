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

function Show([string]$tag, [scriptblock]$command) {
    & $command 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "$tag $_" } }
}

function Stop-Machine {
    Say "SHUTDOWN"
    shutdown.exe /s /t 5
}
