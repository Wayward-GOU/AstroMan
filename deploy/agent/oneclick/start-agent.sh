#!/usr/bin/env bash
# AstroMan 通用压测包一键下载并启动（macOS / Linux）
#
# 首次执行会下载并解压到 ~/astroman-agent 并启动节点；
# 节点退出（Ctrl+C 或任务结束）后默认清理本机节点目录与数据。
# 如需保留配置 / 令牌 / 数据，请加 --keep-data 或设置 ASTROMAN_AGENT_KEEP_DATA=1。
#
# 用法：
#   bash start-agent.sh                          # 默认启动局域网在线池（默认自动接受邀请）
#   bash start-agent.sh --name mac-01            # 指定节点名
#   bash start-agent.sh --name mac-01 --auto-accept
#   bash start-agent.sh --master 192.168.1.10:17801 --code 123456
#   bash start-agent.sh --relay 'astroman://relay?...'
#   bash start-agent.sh --budget-mode manual --budget-max 8000
#   bash start-agent.sh --keep-data              # 退出后保留配置与数据
#   bash start-agent.sh --exit                   # 停止运行中的节点并清理本机目录/数据
#
# ===== 每次发版只需修改下面两个地址 =====
# 把 YOUR_SERVER_IP 换成你的服务器地址；使用固定最新别名（astroman-agent-<平台>.tar.gz）时通常无需修改；
# 如果改用带版本号的文件名，改这里即可。
MACOS_PACKAGE_URL="http://YOUR_SERVER_IP:18765/api/version/download/astroman-agent-macos-universal.tar.gz"
LINUX_PACKAGE_URL="http://YOUR_SERVER_IP:18765/api/version/download/astroman-agent-linux-x86_64.tar.gz"

set -euo pipefail

usage() {
  cat <<'USAGE'
AstroMan 通用压测包一键下载并启动（macOS / Linux）

用法：
  bash start-agent.sh [选项] [节点参数...]
  bash start-agent.sh --exit | --clean
  bash start-agent.sh --help

选项：
  --keep-data        退出后保留节点目录中的 agent.json / data/ / agent.token
  --exit, --clean    停止当前运行中的节点，并清理本机节点目录与数据
  -h, --help         显示本帮助

节点参数（直接透传给包内 start.sh）：
  --name NAME            节点展示名
  --labels a,b           节点标签
  --auto-accept          自动接受主控邀请（默认已开启）
  --max-concurrency N    节点并发硬上限（0 = 本机预算）
  --budget-mode auto|manual
                         本机并发预算模式（默认 auto）
  --budget-max N         手动预算并发（1..100000；不写 --budget-mode 时隐含 manual）
  --master HOST:PORT --code CODE
  --relay 'astroman://relay?...'
  --task CODE --relay-url HOST:PORT

环境变量：
  ASTROMAN_AGENT_DIR             自定义安装目录（默认 ~/astroman-agent）
  ASTROMAN_AGENT_PACKAGE_URL     临时覆盖下载地址（测试或镜像）
  ASTROMAN_AGENT_KEEP_DATA=1     退出后保留数据（等同 --keep-data）
  ASTROMAN_AGENT_MANUAL_ACCEPT=1 关闭默认自动接受邀请，改为人工确认
  ASTROMAN_STRESS_BUDGET_MODE    本机并发预算模式（auto / manual）
  ASTROMAN_STRESS_MAX_CONCURRENT 手动预算并发（1..100000）

说明：
  节点在前台运行；按 Ctrl+C、关闭终端窗口或节点退出后默认自动清理节点目录与下载数据。
  仅当进程被强制杀死（如 kill -9）或使用 --keep-data 后，才需要执行 bash start-agent.sh --exit 清理残留。
USAGE
}

KEEP_DATA="${ASTROMAN_AGENT_KEEP_DATA:-0}"
[[ "${KEEP_DATA}" == "1" ]] || KEEP_DATA=0
EXIT_MODE=0
ARGS=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --exit|--clean)
      EXIT_MODE=1
      shift
      ;;
    --keep-data)
      KEEP_DATA=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      ARGS+=("$1")
      shift
      ;;
  esac
done

# 默认自动接受主节点邀请；可通过 ASTROMAN_AGENT_MANUAL_ACCEPT=1 或 --no-auto-accept 改回人工确认
HAS_AUTO_ACCEPT=0
HAS_MANUAL_ACCEPT=0
if (( ${#ARGS[@]} > 0 )); then
  for arg in "${ARGS[@]}"; do
    case "${arg}" in
      --auto-accept) HAS_AUTO_ACCEPT=1 ;;
      --no-auto-accept|--manual-accept) HAS_MANUAL_ACCEPT=1 ;;
    esac
  done
fi
if [[ "${ASTROMAN_AGENT_MANUAL_ACCEPT:-0}" != "1" && "${HAS_AUTO_ACCEPT}" == "0" && "${HAS_MANUAL_ACCEPT}" == "0" ]]; then
  ARGS+=(--auto-accept)
fi

DEFAULT_DIR="${HOME}/astroman-agent"
AGENT_DIR="${ASTROMAN_AGENT_DIR:-${DEFAULT_DIR}}"
PID_FILE="${AGENT_DIR}/.agent.pid"
TMP_FILE="${AGENT_DIR}/.agent-download.tar.gz"
CHILD_PID=""
RUN_STARTED=0
DIR_PREEXISTED=0
[[ -d "${AGENT_DIR}" ]] && DIR_PREEXISTED=1

stop_running_agent() {
  local pids=""
  if [[ -f "${PID_FILE}" ]]; then
    local pid=""
    pid="$(cat "${PID_FILE}" 2>/dev/null || true)"
    if [[ -n "${pid}" ]] && kill -0 "${pid}" 2>/dev/null; then
      pids="${pid}"
    fi
  fi
  if command -v pgrep >/dev/null 2>&1; then
    local found=""
    found="$(pgrep -f "${AGENT_DIR}/astroman-agent up" 2>/dev/null || true)"
    pids="${pids} ${found}"
  fi
  if [[ -z "${pids// /}" ]]; then
    return 0
  fi
  echo "==> 正在停止运行中的节点进程..."
  local target=""
  for target in ${pids}; do
    kill -TERM "${target}" 2>/dev/null || true
  done
  local waited=0
  while [[ "${waited}" -lt 10 ]]; do
    local alive=0
    for target in ${pids}; do
      if kill -0 "${target}" 2>/dev/null; then
        alive=1
        break
      fi
    done
    [[ "${alive}" -eq 0 ]] && break
    sleep 0.5
    waited=$((waited + 1))
  done
  for target in ${pids}; do
    if kill -0 "${target}" 2>/dev/null; then
      kill -KILL "${target}" 2>/dev/null || true
    fi
  done
  echo "✓ 节点进程已停止"
}

cleanup_agent_dir() {
  if [[ ! -d "${AGENT_DIR}" ]]; then
    return 0
  fi
  if [[ "${AGENT_DIR}" == "${DEFAULT_DIR}" ]]; then
    # 默认目录完全由本脚本管理，直接整体清理
    rm -rf -- "${AGENT_DIR}"
  else
    # 自定义目录只删除本脚本管理的文件，避免误删目录内其他内容
    rm -rf -- "${AGENT_DIR}/data" \
      "${AGENT_DIR}/agent.json" \
      "${AGENT_DIR}/agent.token" \
      "${AGENT_DIR}/astroman-agent" \
      "${AGENT_DIR}/start.sh" \
      "${AGENT_DIR}/README.txt" \
      "${AGENT_DIR}/.agent.pid" \
      "${AGENT_DIR}/.agent-download.tar.gz"
    rmdir "${AGENT_DIR}" 2>/dev/null || true
  fi
}

on_signal() {
  echo ""
  echo "==> 收到退出信号，正在安全停止节点并清理..."
  if [[ -n "${CHILD_PID}" ]] && kill -0 "${CHILD_PID}" 2>/dev/null; then
    kill -TERM "${CHILD_PID}" 2>/dev/null || true
    local waited=0
    while [[ "${waited}" -lt 10 ]]; do
      kill -0 "${CHILD_PID}" 2>/dev/null || break
      sleep 0.5
      waited=$((waited + 1))
    done
    if kill -0 "${CHILD_PID}" 2>/dev/null; then
      kill -KILL "${CHILD_PID}" 2>/dev/null || true
    fi
    wait "${CHILD_PID}" 2>/dev/null || true
  fi
  exit 130
}

cleanup_on_exit() {
  local rc=$?
  rm -f "${TMP_FILE}" 2>/dev/null || true
  if [[ "${RUN_STARTED}" == "1" ]]; then
    rm -f "${PID_FILE}" 2>/dev/null || true
    if [[ "${KEEP_DATA}" == "1" ]]; then
      echo ""
      echo "==> 节点已退出（退出码 ${rc}），已保留配置与数据: ${AGENT_DIR}"
      echo "    下次运行将复用已有配置；如需彻底清理请执行: bash start-agent.sh --exit"
    else
      echo ""
      echo "==> 节点已退出（退出码 ${rc}），正在清理本机节点目录与数据..."
      cleanup_agent_dir
      echo "✓ 已清理本机节点目录与数据: ${AGENT_DIR}"
    fi
  else
    # 尚未真正启动节点：清理临时文件；原本不存在的目录直接删除，避免残留半成品
    if [[ "${DIR_PREEXISTED}" == "1" ]]; then
      rmdir "${AGENT_DIR}" 2>/dev/null || true
    else
      cleanup_agent_dir
    fi
  fi
}

if [[ "${EXIT_MODE}" == "1" ]]; then
  echo "==> 停止节点并清理本机目录/数据..."
  stop_running_agent
  if [[ -d "${AGENT_DIR}" ]]; then
    echo "==> 清理节点目录与数据: ${AGENT_DIR}"
    cleanup_agent_dir
    echo "✓ 已清理本机节点目录与数据"
  else
    echo "✓ 未发现节点目录，无需清理: ${AGENT_DIR}"
  fi
  exit 0
fi

if [[ -n "${ASTROMAN_AGENT_PACKAGE_URL:-}" ]]; then
  PACKAGE_URL="${ASTROMAN_AGENT_PACKAGE_URL}"
else
  case "$(uname -s)" in
    Darwin)
      PACKAGE_URL="${MACOS_PACKAGE_URL}"
      ;;
    Linux)
      case "$(uname -m)" in
        x86_64|amd64)
          PACKAGE_URL="${LINUX_PACKAGE_URL}"
          ;;
        *)
          echo "错误：当前仅提供 Linux x86_64 通用包，检测到架构 $(uname -m)" >&2
          exit 1
          ;;
      esac
      ;;
    *)
      echo "错误：仅支持 macOS / Linux；Windows 请使用 start-agent.bat" >&2
      exit 1
      ;;
  esac
fi

if [[ "${PACKAGE_URL}" == *"YOUR_SERVER_IP"* ]]; then
  echo "错误：下载地址仍是示例占位符 YOUR_SERVER_IP。" >&2
  echo "请修改本脚本顶部的 MACOS_PACKAGE_URL / LINUX_PACKAGE_URL，或通过 ASTROMAN_AGENT_PACKAGE_URL 指定真实地址。" >&2
  exit 1
fi
if ! command -v tar >/dev/null 2>&1; then
  echo "错误：未找到 tar，无法解压压测包" >&2
  exit 1
fi
if ! command -v curl >/dev/null 2>&1 && ! command -v wget >/dev/null 2>&1; then
  echo "错误：需要 curl 或 wget 才能下载压测包" >&2
  exit 1
fi

echo "=============================================="
echo " AstroMan 通用压测节点"
echo " 系统: $(uname -s) $(uname -m)"
echo " 下载地址: ${PACKAGE_URL}"
echo " 节点目录: ${AGENT_DIR}"
echo " 提示: 节点启动后请保持本终端运行"
echo "       按 Ctrl+C 退出；退出后默认清理节点目录与数据"
if [[ "${KEEP_DATA}" == "1" ]]; then
  echo "       已启用保留数据：退出后保留 agent.json / data / agent.token"
else
  echo "       如需退出后保留配置与数据，请使用 --keep-data 启动"
fi
echo "       若进程被强制结束，可执行: bash start-agent.sh --exit 清理残留"
echo "=============================================="

if ! mkdir -p "${AGENT_DIR}"; then
  echo "错误：无法创建节点目录，请检查目录权限: ${AGENT_DIR}" >&2
  exit 1
fi
trap cleanup_on_exit EXIT
trap on_signal INT TERM HUP QUIT

echo "==> [1/4] 下载压测包..."
if command -v curl >/dev/null 2>&1; then
  if ! curl -fL --retry 3 --retry-delay 2 --connect-timeout 20 --max-time 600 -o "${TMP_FILE}" "${PACKAGE_URL}"; then
    echo "错误：下载失败，请检查服务器地址、端口 18765 与安全组放行情况" >&2
    exit 1
  fi
else
  if ! wget --timeout=20 --tries=3 -O "${TMP_FILE}" "${PACKAGE_URL}"; then
    echo "错误：下载失败，请检查服务器地址、端口 18765 与安全组放行情况" >&2
    exit 1
  fi
fi

echo "==> [2/4] 解压到: ${AGENT_DIR}"
if ! tar -xzf "${TMP_FILE}" -C "${AGENT_DIR}"; then
  echo "错误：解压失败，请确认下载地址对应的是当前平台通用包" >&2
  exit 1
fi
chmod +x "${AGENT_DIR}/start.sh" "${AGENT_DIR}/astroman-agent" 2>/dev/null || true
if [[ ! -x "${AGENT_DIR}/start.sh" || ! -f "${AGENT_DIR}/astroman-agent" ]]; then
  echo "错误：压缩包内容不完整，缺少 start.sh 或 astroman-agent，请检查下载地址是否为对应平台包" >&2
  exit 1
fi
rm -f "${TMP_FILE}"

echo "==> [3/4] 校验通过，启动节点..."
if (( ${#ARGS[@]} )); then
  echo "    附加参数: ${ARGS[*]}"
else
  echo "    附加参数: （无）"
fi
RUN_STARTED=1
# 把保留策略传给包内 start.sh，避免包内清理逻辑与 --keep-data 冲突
export ASTROMAN_AGENT_KEEP_DATA="${KEEP_DATA}"
# 显式保留标准输入：后台子进程默认会被重定向到 /dev/null，
# 而节点在局域网模式需要从终端读取 accept / reject / status / quit 等交互命令。
if (( ${#ARGS[@]} )); then
  "${AGENT_DIR}/start.sh" "${ARGS[@]}" <&0 &
else
  "${AGENT_DIR}/start.sh" <&0 &
fi
CHILD_PID=$!
echo "${CHILD_PID}" > "${PID_FILE}"

set +e
wait "${CHILD_PID}"
STATUS=$?
set -e
CHILD_PID=""
trap - INT TERM HUP QUIT

echo "==> [4/4] 节点进程已结束（退出码 ${STATUS}）"
exit "${STATUS}"
