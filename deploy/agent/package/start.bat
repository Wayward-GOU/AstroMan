@echo off
rem AstroMan 通用压测包一键启动脚本（Windows）
rem 用法：
rem   start.bat
rem   start.bat --name win-01 --auto-accept
rem   start.bat --master 192.168.1.10:17801 --code 123456
rem   start.bat --relay "astroman://relay?url=..."
setlocal
cd /d "%~dp0"

if not exist "%~dp0astroman-agent.exe" (
  echo [ERROR] astroman-agent.exe not found in %~dp0
  exit /b 2
)

set "CONFIG=%~dp0agent.json"
if defined ASTROMAN_AGENT_CONFIG set "CONFIG=%ASTROMAN_AGENT_CONFIG%"

"%~dp0astroman-agent.exe" up --config "%CONFIG%" %*
exit /b %ERRORLEVEL%
