@echo off
chcp 65001 >nul
setlocal EnableExtensions
rem AstroMan 通用压测包一键下载并启动（Windows）
rem 首次执行会下载并解压到 %USERPROFILE%\astroman-agent；
rem 以后重复执行即自动升级，已有的 agent.json、data\、agent.token 不会被覆盖。
rem
rem ===== 每次发版只需修改下面这一行地址 =====
rem 把 YOUR_SERVER_IP 换成你的服务器地址；使用固定最新别名 astroman-agent-windows-x86_64.zip 时通常无需修改。
set "PACKAGE_URL=http://YOUR_SERVER_IP:18765/api/version/download/astroman-agent-windows-x86_64.zip"

if defined ASTROMAN_AGENT_PACKAGE_URL set "PACKAGE_URL=%ASTROMAN_AGENT_PACKAGE_URL%"
if defined ASTROMAN_AGENT_DIR (
  set "AGENT_DIR=%ASTROMAN_AGENT_DIR%"
) else (
  set "AGENT_DIR=%USERPROFILE%\astroman-agent"
)
if not exist "%AGENT_DIR%" mkdir "%AGENT_DIR%"
if errorlevel 1 (
  echo [错误] 无法创建目录: %AGENT_DIR%
  pause
  exit /b 1
)

echo ==^> 下载压测包: %PACKAGE_URL%
powershell -NoProfile -ExecutionPolicy Bypass -Command "$ProgressPreference='SilentlyContinue'; $ErrorActionPreference='Stop'; try { [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12 } catch {}; $dir=$env:AGENT_DIR; $zip=Join-Path $dir '.agent-download.zip'; $url=$env:PACKAGE_URL; try { if ($url -match '^file://') { Copy-Item -LiteralPath ([uri]$url).LocalPath -Destination $zip -Force } elseif ($url -match '^[a-zA-Z][a-zA-Z0-9+.-]*://') { Invoke-WebRequest -Uri $url -OutFile $zip } else { Copy-Item -LiteralPath $url -Destination $zip -Force }; Expand-Archive -Path $zip -DestinationPath $dir -Force } finally { if (Test-Path $zip) { Remove-Item -Force $zip } }"
if errorlevel 1 (
  echo [错误] 下载或解压失败，请检查地址: %PACKAGE_URL%
  pause
  exit /b 1
)

if not exist "%AGENT_DIR%\start.bat" (
  echo [错误] 压缩包内缺少 start.bat，请检查下载地址是否为 Windows 通用包
  pause
  exit /b 1
)
if not exist "%AGENT_DIR%\astroman-agent.exe" (
  echo [错误] 压缩包内缺少 astroman-agent.exe，请检查下载地址是否为 Windows 通用包
  pause
  exit /b 1
)
echo ==^> 解压完成，启动节点（目录: %AGENT_DIR%）
call "%AGENT_DIR%\start.bat" %*
endlocal
