@echo off
REM Lance CheckMate 0.2 (Rust, un seul exe). Recree le raccourci CheckMate.lnk vers CheckMate.exe.
setlocal
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -Command "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('%~dp0CheckMate.lnk'); $s.TargetPath='%~dp0CheckMate.exe'; $s.WorkingDirectory='%~dp0'; $s.IconLocation='%~dp0CheckMate.exe,0'; $s.Save()" >nul 2>&1
start "" "%~dp0CheckMate.exe" %*
