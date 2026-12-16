AstroMan 通用压测包（astroman-agent）
=====================================

解压后目录内容：
  astroman-agent / astroman-agent.exe  压测节点主程序
  start.sh（Linux / macOS）或 start.bat（Windows）  一键启动脚本
  agent.json                           本地配置（首次启动自动生成，之后可自行修改）
  data/                                运行期数据（首次启动自动创建）

说明：升级时直接覆盖二进制与启动脚本即可，已有 agent.json / data / agent.token 不会被覆盖。
Linux / macOS 的 start.sh 仍在正常退出后自动清理；Windows 直接运行 start.bat 时保留目录
（旧版隐藏 PowerShell 监视器已移除，避免被 Windows Defender 误报为木马）。

一、最快启动（默认局域网在线池常驻）
  Linux / macOS：
    ./start.sh
  常见选项：
    ./start.sh --name node-01 --auto-accept
    ./start.sh --name node-01 --labels web,prod
    ./start.sh --max-concurrency 6000
    ./start.sh --budget-mode manual --budget-max 8000
    ./start.sh --master 192.168.1.10:17801 --code 123456
    ./start.sh --master 192.168.1.10:17801 --request
    ./start.sh --relay 'astroman://relay?url=...&org=...&ticket=...'
    ./start.sh --task ABCD2345 --relay-url relay.example.com:18443

  Windows（PowerShell 或 cmd）：
    .\start.bat
    .\start.bat --name win-01 --auto-accept
    .\start.bat --budget-mode manual --budget-max 8000
    .\start.bat --master 192.168.1.10:17801 --code 123456
    .\start.bat --relay "astroman://relay?url=..."
    .\start.bat --task ABCD2345 --relay-url relay.example.com:18443

  Linux / macOS：启动后当前终端保持运行，按 Ctrl+C 停止；退出（Ctrl+C、关闭窗口或任务结束）
  后默认清理本包目录与数据，需要保留配置/令牌请先设置 ASTROMAN_AGENT_KEEP_DATA=1。
  Windows：直接运行 start.bat 时退出后保留目录；使用一键下载脚本 start-agent.bat 时，
  节点正常退出后会清理目录。需要保留配置 / 令牌请设置 ASTROMAN_AGENT_KEEP_DATA=1；
  窗口被关闭或进程被强制结束后的残留，用 start-agent.bat --exit 清理。
  如 Defender 把 start.bat 误报为木马（如 HEUR:Trojan/Vei.la），先核对发布页 / manifest.json
  的 sha256，确认是可信发布包后可在 Windows 安全中心恢复并只排除节点目录，或直接运行
  .\astroman-agent.exe up --auto-accept --name win-01（该方式不会自动清理目录）。
  --max-concurrency 只是对外节点并发硬上限，不会抬高本机预算；需要手动放宽本机预算时
  使用 --budget-mode manual --budget-max N，或设置环境变量
  ASTROMAN_STRESS_BUDGET_MODE / ASTROMAN_STRESS_MAX_CONCURRENT。参数是进程级的，
  不会写入 agent.json；长期后台运行请在服务启动命令或服务环境中带上。
  主控（桌面端）在同一局域网「在线设备」中可看到本节点；
  默认自动接受邀请（自动加入），需要人工确认请设置 ASTROMAN_AGENT_MANUAL_ACCEPT=1
  或把 agent.json 中的 policy.autoAccept 改为 false。

二、常用管理（在包目录内执行）
  ./astroman-agent status
  ./astroman-agent invites
  ./astroman-agent accept <邀请ID>
  ./astroman-agent pause
  ./astroman-agent resume
  Windows 把 ./astroman-agent 换成 .\astroman-agent.exe

三、长期后台运行（可选）
  从分发站下载与安装包同目录的安装脚本（install.sh / install-mac.sh / install.ps1）：
  Linux systemd：curl -fsSLO <分发地址>/install.sh && sudo bash install.sh --lan --auto-accept --name linux-01 --mirror <分发地址>
  macOS launchd：curl -fsSLO <分发地址>/install-mac.sh && bash install-mac.sh --user --lan --auto-accept --name mac-01 --mirror <分发地址>
  Windows 计划任务：Invoke-WebRequest <分发地址>/install.ps1 -OutFile install.ps1; .\install.ps1 -Lan -AutoAccept -Name win-01 -Mirror <分发地址>

备注：本包不依赖桌面端 / Tauri / GTK / WebKit；Linux 需要系统基础库
（libssl3、ca-certificates，Ubuntu 22.04+ / Debian 12+）。
