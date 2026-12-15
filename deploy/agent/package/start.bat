@echo off
rem AstroMan 通用压测包一键启动脚本（Windows）
rem 用法：
rem   start.bat
rem   start.bat --name win-01 --auto-accept
rem   start.bat --master 192.168.1.10:17801 --code 123456
rem   start.bat --relay "astroman://relay?url=..."
rem 默认自动接受邀请；退出（Ctrl+C / 关闭窗口 / 任务结束）后默认清理本包目录，
rem 需要保留配置与数据请先设置环境变量 ASTROMAN_AGENT_KEEP_DATA=1。
setlocal EnableExtensions
cd /d "%~dp0"

if not exist "%~dp0astroman-agent.exe" (
  echo [ERROR] astroman-agent.exe not found in %~dp0
  exit /b 2
)

set "AGENT_DIR=%~dp0"
for %%I in ("%~dp0.") do set "AGENT_DIR=%%~fI"
set "KEEP_DATA=0"
if defined ASTROMAN_AGENT_KEEP_DATA if not "%ASTROMAN_AGENT_KEEP_DATA%"=="0" set "KEEP_DATA=1"
set "AUTO_ARGS=--auto-accept"
if /I "%ASTROMAN_AGENT_MANUAL_ACCEPT%"=="1" set "AUTO_ARGS=--no-auto-accept"

set "CONFIG=%~dp0agent.json"
if defined ASTROMAN_AGENT_CONFIG set "CONFIG=%ASTROMAN_AGENT_CONFIG%"

if /I "%~1"=="-h" goto passthrough
if /I "%~1"=="--help" goto passthrough
if /I "%~1"=="--version" goto passthrough
if /I "%~1"=="-V" goto passthrough

if "%KEEP_DATA%"=="1" goto run_agent
if defined ASTROMAN_SKIP_PACKAGE_WATCH goto run_agent

rem 退出默认清理：后台隐藏监视器在节点进程结束后删除本包目录，
rem 覆盖关闭窗口、Ctrl+C 终止批处理等来不及执行后续清理语句的情况。
set "ASTROMAN_WATCH_DIR=%AGENT_DIR%"
set "ASTROMAN_WATCH_EXE=%AGENT_DIR%\astroman-agent.exe"
set "ASTROMAN_WATCH_KEEP=0"
set "ASTROMAN_WATCH_SCRIPT=Set-Location $env:TEMP;$dir=$env:ASTROMAN_WATCH_DIR;$exe=$env:ASTROMAN_WATCH_EXE;$seen=$false;$deadline=(Get-Date).AddSeconds(15);while(-not $seen){$p=Get-Process -Name 'astroman-agent' -ErrorAction SilentlyContinue|Where-Object{$_.Path -and $_.Path.ToLowerInvariant() -eq $exe.ToLowerInvariant()};if($p){$seen=$true;break};if((Get-Date)-gt $deadline){break};Start-Sleep -Milliseconds 300};if($seen){while($true){Start-Sleep -Milliseconds 500;$p=Get-Process -Name 'astroman-agent' -ErrorAction SilentlyContinue|Where-Object{$_.Path -and $_.Path.ToLowerInvariant() -eq $exe.ToLowerInvariant()};if(-not $p){break}}};if($env:ASTROMAN_WATCH_KEEP -eq '1'){exit 0};$managed=@('data','agent.json','agent.token','astroman-agent','astroman-agent.exe','start.sh','start.bat','README.txt','.agent-download.tar.gz','.agent-download.zip','.agent.pid');$default=(Join-Path $env:USERPROFILE 'astroman-agent').TrimEnd('\').ToLowerInvariant();$deadline=(Get-Date).AddSeconds(30);while((Get-Date)-lt $deadline){if($dir -and (Test-Path -LiteralPath $dir)){if($dir.TrimEnd('\').ToLowerInvariant() -eq $default){Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue}else{foreach($name in $managed){$item=Join-Path $dir $name;if(Test-Path -LiteralPath $item){Remove-Item -LiteralPath $item -Recurse -Force -ErrorAction SilentlyContinue}};if(@(Get-ChildItem -LiteralPath $dir -Force -ErrorAction SilentlyContinue).Count -eq 0){Remove-Item -LiteralPath $dir -Force -ErrorAction SilentlyContinue}}};if(-not (Test-Path -LiteralPath $dir)){exit 0};$remaining=$false;foreach($name in $managed){if(Test-Path -LiteralPath (Join-Path $dir $name)){$remaining=$true}};if(-not $remaining){exit 0};Start-Sleep -Milliseconds 300};exit 0"
powershell -NoProfile -ExecutionPolicy Bypass -Command "$code=$env:ASTROMAN_WATCH_SCRIPT;if($code){$enc=[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code));Start-Process -FilePath 'powershell' -WindowStyle Hidden -WorkingDirectory $env:TEMP -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-EncodedCommand',$enc}"

:run_agent
"%~dp0astroman-agent.exe" up --config "%CONFIG%" %AUTO_ARGS% %*
exit /b %ERRORLEVEL%

:passthrough
"%~dp0astroman-agent.exe" up --config "%CONFIG%" %AUTO_ARGS% %*
exit /b %ERRORLEVEL%
