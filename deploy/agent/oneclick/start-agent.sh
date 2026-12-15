#!/usr/bin/env bash
# AstroMan 通用压测包一键下载并启动（macOS / Linux）
#
# 用法：
#   bash start-agent.sh                          # 默认启动局域网在线池（人工确认邀请）
#   bash start-agent.sh --name mac-01            # 指定节点名
#   bash start-agent.sh --name mac-01 --auto-accept
#   bash start-agent.sh --master 192.168.1.10:17801 --code 123456
#   bash start-agent.sh --relay 'astroman://relay?...'
#
# 首次执行会下载并解压到 ~/astroman-agent；以后重复执行即自动升级，
# 已有的 agent.json、data/、agent.token 不会被覆盖。
#
# ===== 每次发版只需修改下面两个地址 =====
# 把 YOUR_SERVER_IP 换成你的服务器地址；使用固定最新别名（astroman-agent-<平台>.tar.gz）时通常无需修改；
# 如果改用带版本号的文件名，改这里即可。
MACOS_PACKAGE_URL="http://YOUR_SERVER_IP:18765/api/version/download/astroman-agent-macos-universal.tar.gz"
LINUX_PACKAGE_URL="http://YOUR_SERVER_IP:18765/api/version/download/astroman-agent-linux-x86_64.tar.gz"

set -euo pipefail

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

AGENT_DIR="${ASTROMAN_AGENT_DIR:-${HOME}/astroman-agent}"
mkdir -p "${AGENT_DIR}"
TMP_FILE="${AGENT_DIR}/.agent-download.tar.gz"
cleanup() { rm -f "${TMP_FILE}"; }
trap cleanup EXIT

echo "==> 下载压测包: ${PACKAGE_URL}"
if command -v curl >/dev/null 2>&1; then
  curl -fL --retry 3 --connect-timeout 20 -o "${TMP_FILE}" "${PACKAGE_URL}"
elif command -v wget >/dev/null 2>&1; then
  wget -O "${TMP_FILE}" "${PACKAGE_URL}"
else
  echo "错误：需要 curl 或 wget 才能下载压测包" >&2
  exit 1
fi

echo "==> 解压到: ${AGENT_DIR}"
tar -xzf "${TMP_FILE}" -C "${AGENT_DIR}"
chmod +x "${AGENT_DIR}/start.sh" "${AGENT_DIR}/astroman-agent" 2>/dev/null || true
if [[ ! -x "${AGENT_DIR}/start.sh" || ! -f "${AGENT_DIR}/astroman-agent" ]]; then
  echo "错误：压缩包内容不完整，缺少 start.sh 或 astroman-agent，请检查下载地址是否为对应平台包" >&2
  exit 1
fi

trap - EXIT
rm -f "${TMP_FILE}"
cd "${AGENT_DIR}"
echo "==> 启动节点（目录: ${AGENT_DIR}）"
exec ./start.sh "$@"
