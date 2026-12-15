#!/usr/bin/env bash
# AstroMan 通用压测包一键启动脚本（Linux / macOS）
#
# 用法：
#   ./start.sh                                   # 默认局域网在线池常驻
#   ./start.sh --name node-01 --auto-accept      # 指定节点名并自动接受邀请
#   ./start.sh --master 192.168.1.10:17801 --code 123456
#   ./start.sh --relay 'astroman://relay?...'
#   ./start.sh --task ABCD2345 --relay-url relay.example.com:18443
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
  xattr -dr com.apple.quarantine "${DIR}" >/dev/null 2>&1 || true
fi

CONFIG="${ASTROMAN_AGENT_CONFIG:-${DIR}/agent.json}"
# 参数放在后面，允许用户显式 --config / --data-dir 覆盖默认路径
exec "${BIN}" up --config "${CONFIG}" "$@"
