@echo off
rem AstroMan 通用压测包一键启动脚本（Windows）
rem 用法：
rem   start.bat
rem   start.bat --name win-01 --auto-accept
rem   start.bat --master 192.168.1.10:17801 --code 123456
rem   start.bat --relay "astroman://relay?url=..."
rem 默认自动接受邀请；本脚本退出后保留本包目录（停用隐藏 PowerShell 监视器，避免杀软误报）。
setlocal EnableExtensions
cd /d "%~dp0"

if not exist "%~dp0astroman-agent.exe" (
  echo [ERROR] astroman-agent.exe not found in %~dp0
  exit /b 2
)

set "AGENT_DIR=%~dp0"
for %%I in ("%~dp0.") do set "AGENT_DIR=%%~fI"
set "AUTO_ARGS=--auto-accept"
if /I "%ASTROMAN_AGENT_MANUAL_ACCEPT%"=="1" set "AUTO_ARGS=--no-auto-accept"

set "CONFIG=%~dp0agent.json"
if defined ASTROMAN_AGENT_CONFIG set "CONFIG=%ASTROMAN_AGENT_CONFIG%"

if /I "%~1"=="-h" goto passthrough
if /I "%~1"=="--help" goto passthrough
if /I "%~1"=="--version" goto passthrough
if /I "%~1"=="-V" goto passthrough

rem 不再启动隐藏 PowerShell 监视器自动删除目录：编码命令 + 隐藏进程 + 递归删除
rem 会被 Windows Defender 启发式误报为木马。退出后的清理交给一键下载脚本（正常退出时）
rem 或用户手工执行；直接运行本脚本时保留配置与数据。

:run_agent
"%~dp0astroman-agent.exe" up --config "%CONFIG%" %AUTO_ARGS% %*
exit /b %ERRORLEVEL%

:passthrough
"%~dp0astroman-agent.exe" up --config "%CONFIG%" %AUTO_ARGS% %*
exit /b %ERRORLEVEL%
