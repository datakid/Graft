. C:\graft-test\common.ps1
powercfg.exe /change monitor-timeout-ac 0
Start-Sleep -Seconds 120
Set-Content -Path C:\graft-test\ready -Value ready
$build = (Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion").CurrentBuildNumber
$task = (Get-ScheduledTask -TaskName graft-agent -ErrorAction SilentlyContinue).State
Say "INSTALLED build=$build task=$task"
Stop-Machine
