@echo off
if exist "%~dp0generated\u\swap.txt" (
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\update.ps1" -Root "%~dp0." -Recover -Lock >nul 2>&1
if not exist "%~dp0generated\u\swap.txt" (start "" "%~dp0rac3-play.exe" & exit /b 0)
echo The last update is not finished yet: close the game and any setup window, then start Play again ^(if that does not help, restart the PC^).
pause
exit /b 1
)
start "" "%~dp0rac3-play.exe"
