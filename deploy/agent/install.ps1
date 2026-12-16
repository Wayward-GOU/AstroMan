# AstroMan 通用压测包 astroman-agent 安装脚本（Windows / PowerShell）
#
# 用法（管理员 PowerShell）：
#   .\install.ps1 -Lan -AutoAccept -Name "web-01"
#   .\install.ps1 -Master 192.168.1.10:17801 -Code 123456
#   .\install.ps1 -Relay "astroman://relay?url=...&org=...&ticket=...&tunnel=8443&fp=..."
#   .\install.ps1 -Offline .\astroman-agent-2.0.1-windows-x86_64.zip -Lan
#   .\install.ps1 -Lan -BudgetMode manual -BudgetMax 8000
#   （预算参数会写入系统环境变量，供计划任务启动的节点进程读取）
#   .\install.ps1 -Uninstall [-Purge]
param(
  [switch]$Lan,
  [string]$Master = "",
  [string]$Code = "",
  [switch]$Request,
  [string]$Relay = "",
  [switch]$AutoAccept,
  [string]$Name = "",
  [string]$Labels = "",
  [int]$MaxConcurrency = 0,
  [string]$BudgetMode = "",
  [int]$BudgetMax = 0,
  [string]$Trust = "owned",
  [string]$Version = "",
  [string]$Mirror = $env:ASTROMAN_AGENT_MIRROR,
  [string]$Offline = "",
  [string]$Config = "$env:ProgramData\AstroMan\Agent\agent.json",
  [string]$DataDir = "$env:ProgramData\AstroMan\Agent\data",
  [string]$InstallDir = "$env:ProgramFiles\AstroMan Agent",
  [switch]$NoStart,
  [switch]$Uninstall,
  [switch]$Purge
)

$ErrorActionPreference = "Stop"
$TaskName = "AstroManAgent"
$ExeName = "astroman-agent.exe"

function Fail([string]$message) {
  Write-Error $message
  exit 2
}

function Test-Admin {
  $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
  $principal = New-Object Security.Principal.WindowsPrincipal($identity)
  return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

if (-not (Test-Admin)) {
  Fail "请使用管理员 PowerShell 运行：右键「以管理员身份运行」后重试"
}
if ([string]::IsNullOrWhiteSpace($Mirror)) {
  $Mirror = ""
}

$BudgetMode = if ($BudgetMode) { $BudgetMode.Trim().ToLowerInvariant() } else { "" }
if ($BudgetMode -and $BudgetMode -notin @("auto", "manual")) {
  Fail "-BudgetMode 只能是 auto 或 manual"
}
if ($BudgetMax -ne 0) {
  if ($BudgetMax -lt 1 -or $BudgetMax -gt 100000) {
    Fail "-BudgetMax 需为 1..100000 的整数"
  }
  if (-not $BudgetMode) { $BudgetMode = "manual" }
}
if ($BudgetMode -eq "auto" -and $BudgetMax -ne 0) {
  Fail "-BudgetMax 不能与 -BudgetMode auto 同时使用"
}
if ($BudgetMode) { $env:ASTROMAN_STRESS_BUDGET_MODE = $BudgetMode }
if ($BudgetMax -gt 0) { $env:ASTROMAN_STRESS_MAX_CONCURRENT = "$BudgetMax" }

if ($Uninstall) {
  schtasks /End /TN $TaskName 2>$null | Out-Null
  schtasks /Delete /TN $TaskName /F 2>$null | Out-Null
  $installed = Join-Path $InstallDir $ExeName
  if (Test-Path $installed) { Remove-Item $installed -Force }
  if ($Purge) {
    if (Test-Path $Config) { Remove-Item $Config -Force }
    if (Test-Path $DataDir) { Remove-Item $DataDir -Recurse -Force }
    Write-Host "已卸载并清理配置、令牌与数据"
  } else {
    Write-Host "已卸载服务与二进制（保留配置与数据）"
  }
  exit 0
}

$machine = $env:PROCESSOR_ARCHITECTURE
if ($machine -notin @("AMD64", "ARM64")) {
  Fail "不支持的 CPU 架构：$machine（当前支持 x64 / arm64）"
}
if ($machine -eq "ARM64") {
  Write-Warning "当前通用包仅发布 windows-x86_64，Windows ARM64 将以 x64 模拟方式运行"
}

$tmp = Join-Path $env:TEMP ("astroman-agent-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tmp | Out-Null
$package = ""
$expected = ""

if (-not [string]::IsNullOrWhiteSpace($Offline)) {
  if (-not (Test-Path $Offline)) { Fail "离线包不存在：$Offline" }
  $package = $Offline
  if (Test-Path "$Offline.sha256") {
    $expected = (Get-Content "$Offline.sha256" -TotalCount 1).Split(" ")[0]
  }
} else {
  if ([string]::IsNullOrWhiteSpace($Mirror)) {
    Fail "需要 -Mirror <URL> 或 -Offline <zip>；分发包目录需包含 manifest.json 与安装包"
  }
  $Mirror = $Mirror.TrimEnd("/")
  $manifestPath = Join-Path $tmp "manifest.json"
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  Invoke-WebRequest "$Mirror/manifest.json" -UseBasicParsing -OutFile $manifestPath
  $manifest = Get-Content $manifestPath -Raw | ConvertFrom-Json
  $resolved = if ([string]::IsNullOrWhiteSpace($Version)) { [string]$manifest.latest } else { $Version }
  if ([string]::IsNullOrWhiteSpace($resolved)) { Fail "无法解析版本，请用 -Version 指定" }
  $file = "astroman-agent-$resolved-windows-x86_64.zip"
  $package = Join-Path $tmp $file
  Invoke-WebRequest "$Mirror/$file" -UseBasicParsing -OutFile $package
  $shaPath = Join-Path $tmp "$file.sha256"
  Invoke-WebRequest "$Mirror/$file.sha256" -UseBasicParsing -OutFile $shaPath
  $expected = (Get-Content $shaPath -TotalCount 1).Split(" ")[0]
}

if (-not [string]::IsNullOrWhiteSpace($expected)) {
  $actual = (Get-FileHash -Algorithm SHA256 $package).Hash.ToLower()
  if ($actual -ne $expected.ToLower()) {
    Fail "安装包校验失败：期望 $expected，实际 $actual"
  }
  Write-Host "==> 安装包 sha256 校验通过"
}

$extract = Join-Path $tmp "extract"
Expand-Archive -Path $package -DestinationPath $extract -Force
$exeSrc = Get-ChildItem -Path $extract -Recurse -Filter $ExeName | Select-Object -First 1
if (-not $exeSrc) { Fail "安装包中未找到 $ExeName" }
New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
$exe = Join-Path $InstallDir $ExeName
Copy-Item $exeSrc.FullName $exe -Force
$versionText = & $exe --version 2>$null
Write-Host "==> 已安装 $versionText 到 $InstallDir"

function Invoke-InitConfig {
  $argsList = @("init-config", "--config", $Config, "--data-dir", $DataDir)
  if ($Name) { $argsList += @("--name", $Name) }
  if ($Labels) { $argsList += @("--labels", $Labels) }
  if ($AutoAccept) { $argsList += "--auto-accept" }
  if ($MaxConcurrency -gt 0) { $argsList += @("--max-concurrency", "$MaxConcurrency") }
  if ($Trust) { $argsList += @("--trust", $Trust) }
  & $exe @argsList
  if ($LASTEXITCODE -ne 0) { Fail "写配置失败" }
}

if ($Relay) {
  $enroll = @("enroll", "--relay", $Relay, "--config", $Config, "--data-dir", $DataDir)
  if ($Name) { $enroll += @("--name", $Name) }
  if ($Labels) { $enroll += @("--labels", $Labels) }
  if ($AutoAccept) { $enroll += "--auto-accept" }
  if ($MaxConcurrency -gt 0) { $enroll += @("--max-concurrency", "$MaxConcurrency") }
  if ($Trust) { $enroll += @("--trust", $Trust) }
  & $exe @enroll
  if ($LASTEXITCODE -ne 0) { Fail "relay 登记失败" }
} elseif ($Master) {
  $join = @("join", "--master", $Master)
  if ($Request) {
    $join += "--request"
  } else {
    if (-not $Code) { Fail "-Master 需要 -Code <6位配对码> 或 -Request" }
    $join += @("--code", $Code)
  }
  if ($Name) { $join += @("--name", $Name) }
  & $exe @join
  exit $LASTEXITCODE
} else {
  Invoke-InitConfig
}

if ($BudgetMode -or $BudgetMax -gt 0) {
  [Environment]::SetEnvironmentVariable("ASTROMAN_STRESS_BUDGET_MODE", $BudgetMode, "Machine")
  if ($BudgetMax -gt 0) {
    [Environment]::SetEnvironmentVariable("ASTROMAN_STRESS_MAX_CONCURRENT", "$BudgetMax", "Machine")
  }
}

$action = New-ScheduledTaskAction -Execute $exe -Argument "run --config `"$Config`""
$trigger = New-ScheduledTaskTrigger -AtStartup
Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger -User "SYSTEM" -RunLevel Highest -Force | Out-Null
if (-not $NoStart) {
  Start-ScheduledTask -TaskName $TaskName
  Start-Sleep -Seconds 1
}

Write-Host ""
Write-Host "AstroMan 施压节点已安装"
Write-Host "  节点名  ：$(if ($Name) { $Name } else { $env:COMPUTERNAME })"
Write-Host "  配置    ：$Config"
Write-Host "  数据目录：$DataDir"
Write-Host "  计划任务：$TaskName（$(if ($NoStart) { '已注册未启动' } else { '已启动，开机自启' })）"
Write-Host "  常用命令：astroman-agent start | stop | restart | status | logs | uninstall"
