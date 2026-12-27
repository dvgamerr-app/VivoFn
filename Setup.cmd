@echo off
setlocal
cd /d "%~dp0"
if not exist "dist\VivoFn-Setup-x64.msi" (
  echo Building VivoFn offline with Rust...
  "%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -File "%~dp0packaging\Build-Msi.ps1"
  if errorlevel 1 goto :failed
)
echo VivoFn for ASUS K6500ZE - Windows x64
echo Close any older VivoFn console before setup.
echo Installs the automatic VivoFn service and your desktop hotkey agent.
set "LOG=%TEMP%\VivoFn-setup.log"
set "APP=%ProgramFiles%\VivoFn\VivoFn.exe"
if defined ProgramW6432 set "APP=%ProgramW6432%\VivoFn\VivoFn.exe"
"%SystemRoot%\System32\msiexec.exe" /i "%~dp0dist\VivoFn-Setup-x64.msi" /norestart /L*v "%LOG%"
set "RC=%ERRORLEVEL%"
if "%RC%"=="3010" (
  echo Restart Windows to finish setup.
  pause
  exit /b 3010
)
if not "%RC%"=="0" goto :failed
if not exist "%APP%" goto :failed
start "" "%APP%" --agent
for /l %%I in (1,1,12) do (
  start "" /wait "%APP%" --check-link
  if not errorlevel 1 goto :connected
  timeout /t 1 /nobreak >nul
)
echo The desktop agent has not connected to the service.
sc.exe query VivoFn
goto :failed
:connected
echo VivoFn service and desktop agent are connected. Try the keyboard light key.
start "" "%APP%" --info
exit /b 0
:failed
echo Setup did not finish or could not verify the connection. Exit code %RC%
echo MSI log: %TEMP%\VivoFn-setup.log
pause
exit /b 1
