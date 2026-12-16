@echo off
chcp 65001 >nul
setlocal EnableExtensions
rem AstroMan 通用压测包一键下载并启动（Windows）
rem 首次执行会下载并解压到 %USERPROFILE%\astroman-agent 并启动节点；
rem 默认自动接受主节点邀请；节点退出（Ctrl+C / 关闭窗口 / 任务结束）后默认清理本机节点目录与数据。
rem 如需保留配置 / 令牌 / 数据，请先设置环境变量 ASTROMAN_AGENT_KEEP_DATA=1。
rem 如需改为人工确认邀请，请先设置环境变量 ASTROMAN_AGENT_MANUAL_ACCEPT=1。
rem 如需手动放宽本机并发预算：start-agent.bat --budget-mode manual --budget-max 8000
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
set "KEEP_DATA=0"
if defined ASTROMAN_AGENT_KEEP_DATA if not "%ASTROMAN_AGENT_KEEP_DATA%"=="0" set "KEEP_DATA=1"

if /I "%~1"=="-h" goto usage
if /I "%~1"=="--help" goto usage
if /I "%~1"=="--exit" goto do_exit
if /I "%~1"=="--clean" goto do_exit
if /I "%~1"=="--keep-data" (
  echo [提示] Windows 下请使用环境变量保留数据：
  echo        set ASTROMAN_AGENT_KEEP_DATA=1
  echo        然后重新执行: %~nx0 你的参数...
  pause
  exit /b 1
)

echo ==============================================
echo  AstroMan 通用压测节点（Windows）
echo  安装目录: %AGENT_DIR%
echo  下载地址: %PACKAGE_URL%
echo  提示: 节点启动后请保持本窗口运行
echo        按 Ctrl+C 停止；退出后默认清理本机节点目录与数据
if "%KEEP_DATA%"=="1" (
  echo        已启用保留数据：退出后保留 agent.json / data / agent.token
) else (
  echo        如需退出后保留配置与数据，请先执行: set ASTROMAN_AGENT_KEEP_DATA=1
)
echo        窗口关闭/Ctrl+C/节点退出后会自动清理；仅强制结束或保留数据后需运行: %~nx0 --exit
echo ==============================================

echo %PACKAGE_URL% | findstr /C:"YOUR_SERVER_IP" >nul
if not errorlevel 1 (
  echo [错误] 下载地址仍是示例占位符 YOUR_SERVER_IP
  echo        请修改 %~nx0 顶部的 PACKAGE_URL，或设置环境变量 ASTROMAN_AGENT_PACKAGE_URL
  pause
  exit /b 1
)

if not exist "%AGENT_DIR%" mkdir "%AGENT_DIR%"
if errorlevel 1 (
  echo [错误] 无法创建目录: %AGENT_DIR%
  pause
  exit /b 1
)

echo [1/4] 正在下载并解压压测包...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$ProgressPreference='SilentlyContinue'; $ErrorActionPreference='Stop'; try { [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12 } catch {}; $dir=$env:AGENT_DIR; $zip=Join-Path $dir '.agent-download.zip'; $url=$env:PACKAGE_URL; try { if ($url -match '^file://') { Copy-Item -LiteralPath ([uri]$url).LocalPath -Destination $zip -Force } elseif ($url -match '^[a-zA-Z][a-zA-Z0-9+.-]*://') { Invoke-WebRequest -Uri $url -OutFile $zip } else { Copy-Item -LiteralPath $url -Destination $zip -Force }; Expand-Archive -Path $zip -DestinationPath $dir -Force } finally { if (Test-Path $zip) { Remove-Item -Force $zip -ErrorAction SilentlyContinue } }"
if errorlevel 1 (
  echo [错误] 下载或解压失败，请检查地址、网络与端口 18765: %PACKAGE_URL%
  echo        如需清理残留目录，请执行: %~nx0 --exit
  pause
  exit /b 1
)

if not exist "%AGENT_DIR%\start.bat" (
  echo [错误] 压缩包内缺少 start.bat，请检查下载地址是否为 Windows 通用包
  echo        如需清理残留目录，请执行: %~nx0 --exit
  pause
  exit /b 1
)
if not exist "%AGENT_DIR%\astroman-agent.exe" (
  echo [错误] 压缩包内缺少 astroman-agent.exe，请检查下载地址是否为 Windows 通用包
  echo        如需清理残留目录，请执行: %~nx0 --exit
  pause
  exit /b 1
)

echo [2/4] 校验通过，启动节点...
set "AUTO_ARGS=--auto-accept"
if /I "%ASTROMAN_AGENT_MANUAL_ACCEPT%"=="1" set "AUTO_ARGS="
set "ASTROMAN_AGENT_KEEP_DATA=%KEEP_DATA%"
set "ASTROMAN_SKIP_PACKAGE_WATCH=1"
if "%KEEP_DATA%"=="1" goto skip_watch
rem 退出默认清理：后台隐藏监视器在节点进程结束后删除节点目录，
rem 覆盖关闭窗口、Ctrl+C 终止批处理等来不及执行后续清理语句的情况。
set "ASTROMAN_WATCH_DIR=%AGENT_DIR%"
set "ASTROMAN_WATCH_EXE=%AGENT_DIR%\astroman-agent.exe"
set "ASTROMAN_WATCH_KEEP=0"
set "ASTROMAN_WATCH_SCRIPT=Set-Location $env:TEMP;$dir=$env:ASTROMAN_WATCH_DIR;$exe=$env:ASTROMAN_WATCH_EXE;$seen=$false;$deadline=(Get-Date).AddSeconds(15);while(-not $seen){$p=Get-Process -Name 'astroman-agent' -ErrorAction SilentlyContinue|Where-Object{$_.Path -and $_.Path.ToLowerInvariant() -eq $exe.ToLowerInvariant()};if($p){$seen=$true;break};if((Get-Date)-gt $deadline){break};Start-Sleep -Milliseconds 300};if($seen){while($true){Start-Sleep -Milliseconds 500;$p=Get-Process -Name 'astroman-agent' -ErrorAction SilentlyContinue|Where-Object{$_.Path -and $_.Path.ToLowerInvariant() -eq $exe.ToLowerInvariant()};if(-not $p){break}}};if($env:ASTROMAN_WATCH_KEEP -eq '1'){exit 0};$managed=@('data','agent.json','agent.token','astroman-agent','astroman-agent.exe','start.sh','start.bat','README.txt','.agent-download.tar.gz','.agent-download.zip','.agent.pid');$default=(Join-Path $env:USERPROFILE 'astroman-agent').TrimEnd('\').ToLowerInvariant();$deadline=(Get-Date).AddSeconds(30);while((Get-Date)-lt $deadline){if($dir -and (Test-Path -LiteralPath $dir)){if($dir.TrimEnd('\').ToLowerInvariant() -eq $default){Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue}else{foreach($name in $managed){$item=Join-Path $dir $name;if(Test-Path -LiteralPath $item){Remove-Item -LiteralPath $item -Recurse -Force -ErrorAction SilentlyContinue}};if(@(Get-ChildItem -LiteralPath $dir -Force -ErrorAction SilentlyContinue).Count -eq 0){Remove-Item -LiteralPath $dir -Force -ErrorAction SilentlyContinue}}};if(-not (Test-Path -LiteralPath $dir)){exit 0};$remaining=$false;foreach($name in $managed){if(Test-Path -LiteralPath (Join-Path $dir $name)){$remaining=$true}};if(-not $remaining){exit 0};Start-Sleep -Milliseconds 300};exit 0"
powershell -NoProfile -ExecutionPolicy Bypass -Command "$code=$env:ASTROMAN_WATCH_SCRIPT;if($code){$enc=[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code));Start-Process -FilePath 'powershell' -WindowStyle Hidden -WorkingDirectory $env:TEMP -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-EncodedCommand',$enc}"

:skip_watch
call "%AGENT_DIR%\start.bat" %AUTO_ARGS% %*
set "AGENT_RC=%ERRORLEVEL%"

echo.
if "%KEEP_DATA%"=="1" (
  echo ==^> 节点已退出（退出码 %AGENT_RC%），已保留配置与数据: %AGENT_DIR%
  echo     下次运行将复用已有配置；如需彻底清理请执行: %~nx0 --exit
) else (
  echo ==^> 节点已退出（退出码 %AGENT_RC%），正在清理本机节点目录与数据...
  call :cleanup_agent_dir
  echo ✓ 已清理本机节点目录与数据: %AGENT_DIR%
)
echo [3/4] 清理完成
echo [4/4] 感谢使用 AstroMan 通用压测节点
if not defined ASTROMAN_NO_PAUSE pause >nul
endlocal & exit /b %AGENT_RC%

:do_exit
echo ==^> 正在停止运行中的节点并清理本机节点目录与数据...
if exist "%AGENT_DIR%" (
  powershell -NoProfile -ExecutionPolicy Bypass -Command "$exe=Join-Path $env:AGENT_DIR 'astroman-agent.exe'; Get-Process -Name 'astroman-agent' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }"
  call :cleanup_agent_dir
  echo ✓ 已清理本机节点目录与数据: %AGENT_DIR%
) else (
  echo ✓ 未发现节点目录，无需清理: %AGENT_DIR%
)
if not defined ASTROMAN_NO_PAUSE pause >nul
exit /b 0

:cleanup_agent_dir
if not exist "%AGENT_DIR%" exit /b 0
powershell -NoProfile -ExecutionPolicy Bypass -Command "$dir=$env:AGENT_DIR; if (-not $dir -or -not (Test-Path -LiteralPath $dir)) { exit 0 }; $default=Join-Path $env:USERPROFILE 'astroman-agent'; if ($dir -eq $default) { Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue } else { @('data','agent.json','agent.token','astroman-agent.exe','start.bat','README.txt','.agent-download.zip','.agent.pid') | ForEach-Object { $p=Join-Path $dir $_; if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Recurse -Force -ErrorAction SilentlyContinue } }; if ((Get-ChildItem -LiteralPath $dir -Force -ErrorAction SilentlyContinue | Measure-Object).Count -eq 0) { Remove-Item -LiteralPath $dir -Force -ErrorAction SilentlyContinue } }"
exit /b 0

:usage
echo AstroMan 通用压测包一键下载并启动（Windows）
echo.
echo 用法:
echo   %~nx0 [节点参数...]
echo   %~nx0 --exit ^| --clean
echo   %~nx0 --help
echo.
echo 示例:
echo   %~nx0
echo   %~nx0 --name win-01 --auto-accept
echo   %~nx0 --master 192.168.1.10:17801 --code 123456
echo   %~nx0 --relay "astroman://relay?..."
echo   %~nx0 --budget-mode manual --budget-max 8000
echo.
echo 环境变量:
echo   ASTROMAN_AGENT_DIR          自定义安装目录（默认 %USERPROFILE%\astroman-agent）
echo   ASTROMAN_AGENT_PACKAGE_URL  临时覆盖下载地址
echo   ASTROMAN_AGENT_KEEP_DATA=1  退出后保留配置与数据（默认退出自动清理）
echo   ASTROMAN_AGENT_MANUAL_ACCEPT=1 关闭默认自动接受邀请，改为人工确认
echo   ASTROMAN_STRESS_BUDGET_MODE=manual 本机预算模式（auto / manual）
echo   ASTROMAN_STRESS_MAX_CONCURRENT=8000 手动预算并发（1..100000）
echo   ASTROMAN_NO_PAUSE=1         退出后不等待按键
echo.
echo 说明:
echo   节点在前台运行；按 Ctrl+C、关闭窗口或任务结束退出后默认自动清理节点目录与数据。
echo   仅当进程被强制结束或使用 ASTROMAN_AGENT_KEEP_DATA=1 后，才需要执行 %~nx0 --exit 清理残留。
exit /b 0
