#!/usr/bin/env bash
# AstroMan 通用压测包一键启动脚本（Linux / macOS）
#
# 用法：
#   ./start.sh                                   # 默认局域网在线池常驻（默认自动接受邀请）
#   ./start.sh --name node-01 --auto-accept      # 指定节点名并自动接受邀请
#   ./start.sh --master 192.168.1.10:17801 --code 123456
#   ./start.sh --relay 'astroman://relay?...'
#   ASTROMAN_AGENT_KEEP_DATA=1 ./start.sh        # 退出后保留配置与数据
#   ASTROMAN_AGENT_MANUAL_ACCEPT=1 ./start.sh    # 关闭默认自动接受，改为人工确认
#   ./start.sh --help
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "${DIR}"

BIN="${DIR}/astroman-agent"
if [[ ! -f "${BIN}" ]]; then
  echo "未找到 ${BIN}，请完整解压通用包后重试" >&2
  exit 2
fi
if [[ ! -x "${BIN}" ]]; then
  chmod +x "${BIN}" 2>/dev/null || true
fi

# macOS 从浏览器下载可能带隔离属性；命令行下载一般没有，失败静默跳过
if [[ "$(uname -s)" == "Darwin" ]] && command -v xattr >/dev/null 2>&1; then
  xattr -dr com.quarantine "${DIR}" >/dev/null 2>&1 || true
fi

KEEP_DATA="${ASTROMAN_AGENT_KEEP_DATA:-0}"
[[ "${KEEP_DATA}" == "1" ]] || KEEP_DATA=0
ARGS=()
for arg in "$@"; do
  case "${arg}" in
    --keep-data)
      KEEP_DATA=1
      ;;
    -h|--help)
      exec "${BIN}" --help
      ;;
    *)
      ARGS+=("${arg}")
      ;;
  esac
done

# 默认自动接受主节点邀请；可通过 ASTROMAN_AGENT_MANUAL_ACCEPT=1 改回人工确认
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
if [[ "${HAS_AUTO_ACCEPT}" == "0" && "${HAS_MANUAL_ACCEPT}" == "0" ]]; then
  if [[ "${ASTROMAN_AGENT_MANUAL_ACCEPT:-0}" == "1" ]]; then
    ARGS+=(--no-auto-accept)
  else
    ARGS+=(--auto-accept)
  fi
fi

CONFIG="${ASTROMAN_AGENT_CONFIG:-${DIR}/agent.json}"
CHILD_PID=""

cleanup_on_exit() {
  local rc=$?
  trap - EXIT INT TERM HUP QUIT
  if [[ "${KEEP_DATA}" != "1" ]]; then
    cd "${HOME:-/}" 2>/dev/null || cd /
    # 只清理本包管理的文件；目录为空时一并删除，避免误删用户放在同目录的其他文件
    rm -rf -- \
      "${DIR}/data" \
      "${DIR}/agent.json" \
      "${DIR}/agent.token" \
      "${DIR}/astroman-agent" \
      "${DIR}/start.sh" \
      "${DIR}/start.bat" \
      "${DIR}/README.txt" \
      "${DIR}/.agent.pid" \
      "${DIR}/.agent-download.tar.gz" \
      "${DIR}/.agent-download.zip"
    rmdir "${DIR}" 2>/dev/null || true
  fi
  exit "${rc}"
}

on_signal() {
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

trap cleanup_on_exit EXIT
trap on_signal INT TERM HUP QUIT

# 保留标准输入：节点在局域网模式需要从终端读取 accept / reject / status / quit 等交互命令
if (( ${#ARGS[@]} > 0 )); then
  "${BIN}" up --config "${CONFIG}" "${ARGS[@]}" <&0 &
else
  "${BIN}" up --config "${CONFIG}" <&0 &
fi
CHILD_PID=$!

set +e
wait "${CHILD_PID}"
STATUS=$?
set -e
CHILD_PID=""
trap - INT TERM HUP QUIT
exit "${STATUS}"
