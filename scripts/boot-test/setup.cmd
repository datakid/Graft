@echo off
mkdir C:\graft-test
copy /y %~d0\*.ps1 C:\graft-test\
copy /y %~d0\graft.exe C:\graft-test\
schtasks /create /tn graft-agent /sc onstart /ru SYSTEM /rl highest /f /tr "powershell -NoProfile -ExecutionPolicy Bypass -File C:\graft-test\agent.ps1"
reg add HKLM\SYSTEM\CurrentControlSet\Control\BitLocker /v PreventDeviceEncryption /t REG_DWORD /d 1 /f
reg add HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE /v BypassNRO /t REG_DWORD /d 1 /f
exit /b 0
