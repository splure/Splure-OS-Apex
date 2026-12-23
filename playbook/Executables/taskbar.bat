@echo off
rem Runs once from the Startup folder at the first sign-in after setup, then deletes itself.
set "pins=%APPDATA%\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
if exist "%pins%\Outlook*.lnk" call :unpin
del /f /s /q "%TEMP%\*" >nul 2>&1
(goto) 2>nul & del "%~f0"

:unpin
taskkill /im explorer.exe /f >nul 2>&1
del /f /q "%pins%\Outlook.lnk" "%pins%\Outlook (new).lnk" >nul 2>&1
start "" explorer.exe
exit /b
