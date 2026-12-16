#!/usr/bin/env bash
# AstroMan 通用压测包 astroman-agent 安装脚本（macOS / launchd）
#
# 用法：
#   sudo bash install-mac.sh --lan --auto-accept --name mac-server
#   bash install-mac.sh --user --lan --auto-accept          # 个人 Mac（LaunchAgent，登录启动）
#   sudo bash install-mac.sh --relay 'astroman://relay?...'
#   sudo bash install-mac.sh --offline ./astroman-agent-2.0.1-macos-universal.tar.gz --lan
#   bash install-mac.sh --lan --budget-mode manual --budget-max 8000
#   （--budget-mode / --budget-max 会写入 launchd 服务环境）
#   sudo bash install-mac.sh --uninstall [--purge]
set -euo pipefail

MODE=""
RELAY_STRING=""
AUTO_ACCEPT=""
NAME=""
LABELS=""
MAX_CONCURRENCY=""
BUDGET_MODE=""
BUDGET_MAX=""
TRUST=""
VERSION=""
MIRROR="${ASTROMAN_AGENT_MIRROR:-}"
OFFLINE=""
NO_START=""
USER_MODE=""
UNINSTALL=""
PURGE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --lan) MODE="lan" ;;
    --relay|--join-string) RELAY_STRING="${2:?--relay 需要参数}"; MODE="relay"; shift ;;
    --auto-accept) AUTO_ACCEPT="1" ;;
    --name) NAME="${2:?--name 需要参数}"; shift ;;
    --labels) LABELS="${2:?--labels 需要参数}"; shift ;;
    --max-concurrency) MAX_CONCURRENCY="${2:?--max-concurrency 需要参数}"; shift ;;
    --budget-mode) BUDGET_MODE="${2:?--budget-mode 需要参数}"; shift ;;
    --budget-max) BUDGET_MAX="${2:?--budget-max 需要参数}"; shift ;;
    --trust) TRUST="${2:?--trust 需要参数}"; shift ;;
    --version) VERSION="${2:?--version 需要参数}"; shift ;;
    --mirror) MIRROR="${2:?--mirror 需要参数}"; shift ;;
    --offline) OFFLINE="${2:?--offline 需要参数}"; shift ;;
    --user) USER_MODE="1" ;;
    --no-start) NO_START="1" ;;
    --uninstall) UNINSTALL="1" ;;
    --purge) PURGE="1" ;;
    -h|--help) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "未知参数：$1" >&2; exit 2 ;;
  esac
  shift
done

if [[ -n "${BUDGET_MODE}" ]]; then
  BUDGET_MODE="$(printf '%s' "${BUDGET_MODE}" | tr '[:upper:]' '[:lower:]')"
  if [[ "${BUDGET_MODE}" != "auto" && "${BUDGET_MODE}" != "manual" ]]; then
    echo "--budget-mode 只能是 auto 或 manual" >&2
    exit 2
  fi
fi
if [[ -n "${BUDGET_MAX}" ]]; then
  if ! [[ "${BUDGET_MAX}" =~ ^[0-9]+$ ]] || (( 10#${BUDGET_MAX} < 1 || 10#${BUDGET_MAX} > 100000 )); then
    echo "--budget-max 需为 1..100000 的整数：${BUDGET_MAX}" >&2
    exit 2
  fi
  if [[ -z "${BUDGET_MODE}" ]]; then
    BUDGET_MODE="manual"
  fi
fi
if [[ "${BUDGET_MODE}" == "auto" && -n "${BUDGET_MAX}" ]]; then
  echo "--budget-max 不能与 --budget-mode auto 同时使用" >&2
  exit 2
fi
if [[ -n "${BUDGET_MODE}" ]]; then
  export ASTROMAN_STRESS_BUDGET_MODE="${BUDGET_MODE}"
fi
if [[ -n "${BUDGET_MAX}" ]]; then
  export ASTROMAN_STRESS_MAX_CONCURRENT="${BUDGET_MAX}"
fi

if [[ -n "${UNINSTALL}" ]]; then
  DOMAIN="system"
  PLIST="/Library/LaunchDaemons/com.astroman.agent.plist"
  BINARY="/usr/local/bin/astroman-agent"
  CONFIG_DIR="/Library/Application Support/AstroManAgent"
  if [[ -n "${USER_MODE}" || "${EUID}" -ne 0 ]]; then
    DOMAIN="gui/$(id -u)"
    PLIST="${HOME}/Library/LaunchAgents/com.astroman.agent.plist"
    BINARY="${HOME}/.local/bin/astroman-agent"
    CONFIG_DIR="${HOME}/Library/Application Support/AstroManAgent"
  fi
  launchctl bootout "${DOMAIN}/com.astroman.agent" >/dev/null 2>&1 || true
  rm -f "${PLIST}" "${BINARY}"
  if [[ -n "${PURGE}" ]]; then
    rm -rf "${CONFIG_DIR}"
    rm -rf "${HOME}/Library/Logs/AstroManAgent" "/Library/Logs/AstroManAgent"
    echo "已卸载并清理配置、令牌与数据"
  else
    echo "已卸载服务与二进制（保留配置与数据：${CONFIG_DIR}）"
  fi
  exit 0
fi

if [[ -n "${USER_MODE}" || "${EUID}" -ne 0 ]]; then
  DOMAIN="gui/$(id -u)"
  PLIST="${HOME}/Library/LaunchAgents/com.astroman.agent.plist"
  BINARY="${HOME}/.local/bin/astroman-agent"
  CONFIG_DIR="${HOME}/Library/Application Support/AstroManAgent"
  CONFIG="${CONFIG_DIR}/agent.json"
  DATA_DIR="${CONFIG_DIR}/data"
  LOG_DIR="${HOME}/Library/Logs/AstroManAgent"
  RUN_USER="$(id -un)"
else
  DOMAIN="system"
  PLIST="/Library/LaunchDaemons/com.astroman.agent.plist"
  BINARY="/usr/local/bin/astroman-agent"
  CONFIG_DIR="/Library/Application Support/AstroManAgent"
  CONFIG="${CONFIG_DIR}/agent.json"
  DATA_DIR="${CONFIG_DIR}/data"
  LOG_DIR="/Library/Logs/AstroManAgent"
  RUN_USER="${SUDO_USER:-root}"
fi

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "本脚本仅用于 macOS" >&2
  exit 2
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT
PACKAGE=""
SHA_EXPECTED=""

if [[ -n "${OFFLINE}" ]]; then
  [[ -f "${OFFLINE}" ]] || { echo "离线包不存在：${OFFLINE}" >&2; exit 2; }
  PACKAGE="${OFFLINE}"
  [[ -f "${OFFLINE}.sha256" ]] && SHA_EXPECTED="$(awk '{print $1}' "${OFFLINE}.sha256" | head -n1)"
else
  [[ -n "${MIRROR}" ]] || { echo "需要 --mirror <URL> 或 --offline <tar.gz>" >&2; exit 2; }
  MIRROR="${MIRROR%/}"
  MANIFEST="${TMP_DIR}/manifest.json"
  curl -fsSL "${MIRROR}/manifest.json" -o "${MANIFEST}"
  RESOLVED_VERSION="${VERSION:-$(sed -n 's/.*"latest"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "${MANIFEST}" | head -n1)}"
  [[ -n "${RESOLVED_VERSION}" ]] || { echo "无法解析 latest 版本，请用 --version 指定" >&2; exit 2; }
  FILE="astroman-agent-${RESOLVED_VERSION}-macos-universal.tar.gz"
  PACKAGE="${TMP_DIR}/${FILE}"
  curl -fsSL "${MIRROR}/${FILE}" -o "${PACKAGE}"
  curl -fsSL "${MIRROR}/${FILE}.sha256" -o "${TMP_DIR}/${FILE}.sha256"
  SHA_EXPECTED="$(awk '{print $1}' "${TMP_DIR}/${FILE}.sha256" | head -n1)"
fi

if [[ -n "${SHA_EXPECTED}" ]]; then
  ACTUAL="$(shasum -a 256 "${PACKAGE}" | awk '{print $1}')"
  if [[ "${ACTUAL,,}" != "${SHA_EXPECTED,,}" ]]; then
    echo "安装包校验失败：期望 ${SHA_EXPECTED}，实际 ${ACTUAL}" >&2
    exit 2
  fi
  echo "==> 安装包 sha256 校验通过"
fi

mkdir -p "${TMP_DIR}/extract"
tar -xzf "${PACKAGE}" -C "${TMP_DIR}/extract"
BIN_SRC="$(find "${TMP_DIR}/extract" -type f -name 'astroman-agent' -perm -u+x -print -quit || true)"
[[ -n "${BIN_SRC}" ]] || { echo "安装包中未找到 astroman-agent" >&2; exit 2; }
if command -v codesign >/dev/null 2>&1; then
  if ! codesign --verify --deep --strict --verbose=2 "${BIN_SRC}" 2>/dev/null; then
    echo "警告：astroman-agent 未签名或签名校验失败；生产环境请使用已签名/公证的发布包" >&2
  fi
fi
mkdir -p "$(dirname "${BINARY}")"
install -m 0755 "${BIN_SRC}" "${BINARY}"
echo "==> 已安装 $("${BINARY}" --version) 到 ${BINARY}"

mkdir -p "${CONFIG_DIR}" "${DATA_DIR}" "${LOG_DIR}"
if [[ "${DOMAIN}" == "system" ]]; then chown -R "${RUN_USER}" "${CONFIG_DIR}" "${LOG_DIR}" 2>/dev/null || true; fi

if [[ "${MODE}" == "relay" ]]; then
  ENROLL_ARGS=(enroll --relay "${RELAY_STRING}" --config "${CONFIG}" --data-dir "${DATA_DIR}")
  [[ -n "${NAME}" ]] && ENROLL_ARGS+=(--name "${NAME}")
  [[ -n "${LABELS}" ]] && ENROLL_ARGS+=(--labels "${LABELS}")
  [[ -n "${MAX_CONCURRENCY}" ]] && ENROLL_ARGS+=(--max-concurrency "${MAX_CONCURRENCY}")
  [[ -n "${TRUST}" ]] && ENROLL_ARGS+=(--trust "${TRUST}")
  [[ -n "${AUTO_ACCEPT}" ]] && ENROLL_ARGS+=(--auto-accept)
  "${BINARY}" "${ENROLL_ARGS[@]}"
else
  INIT_ARGS=(init-config --lan --config "${CONFIG}" --data-dir "${DATA_DIR}")
  [[ -n "${NAME}" ]] && INIT_ARGS+=(--name "${NAME}")
  [[ -n "${LABELS}" ]] && INIT_ARGS+=(--labels "${LABELS}")
  [[ -n "${MAX_CONCURRENCY}" ]] && INIT_ARGS+=(--max-concurrency "${MAX_CONCURRENCY}")
  [[ -n "${TRUST}" ]] && INIT_ARGS+=(--trust "${TRUST}")
  [[ -n "${AUTO_ACCEPT}" ]] && INIT_ARGS+=(--auto-accept)
  "${BINARY}" "${INIT_ARGS[@]}"
fi

USER_BLOCK=""
if [[ "${DOMAIN}" == "system" ]]; then
  USER_BLOCK="  <key>UserName</key><string>${RUN_USER}</string>"
fi
ENV_BLOCK=""
if [[ -n "${BUDGET_MODE}" || -n "${BUDGET_MAX}" ]]; then
  ENV_BLOCK="  <key>EnvironmentVariables</key>
  <dict>"
  if [[ -n "${BUDGET_MODE}" ]]; then
    ENV_BLOCK+="
    <key>ASTROMAN_STRESS_BUDGET_MODE</key><string>${BUDGET_MODE}</string>"
  fi
  if [[ -n "${BUDGET_MAX}" ]]; then
    ENV_BLOCK+="
    <key>ASTROMAN_STRESS_MAX_CONCURRENT</key><string>${BUDGET_MAX}</string>"
  fi
  ENV_BLOCK+="
  </dict>"
fi
mkdir -p "$(dirname "${PLIST}")"
cat > "${PLIST}" <<PLIST_EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.astroman.agent</string>
  <key>ProgramArguments</key>
  <array>
    <string>${BINARY}</string>
    <string>run</string>
    <string>--config</string>
    <string>${CONFIG}</string>
  </array>
  ${USER_BLOCK}
  ${ENV_BLOCK}
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key>
  <dict><key>SuccessfulExit</key><false/></dict>
  <key>ThrottleInterval</key><integer>5</integer>
  <key>ExitTimeOut</key><integer>15</integer>
  <key>ProcessType</key><string>Background</string>
  <key>SoftResourceLimits</key>
  <dict><key>NumberOfFiles</key><integer>100000</integer></dict>
  <key>HardResourceLimits</key>
  <dict><key>NumberOfFiles</key><integer>100000</integer></dict>
  <key>StandardOutPath</key><string>${LOG_DIR}/agent.out.log</string>
  <key>StandardErrorPath</key><string>${LOG_DIR}/agent.err.log</string>
</dict>
</plist>
PLIST_EOF
chmod 0644 "${PLIST}"
if [[ "${DOMAIN}" == "system" ]]; then
  chown -R "${RUN_USER}" "${CONFIG_DIR}" "${LOG_DIR}" 2>/dev/null || true
fi
chmod 0600 "${CONFIG}"

if [[ -z "${NO_START}" ]]; then
  launchctl bootout "${DOMAIN}/com.astroman.agent" >/dev/null 2>&1 || true
  launchctl bootstrap "${DOMAIN}" "${PLIST}"
  launchctl kickstart -k "${DOMAIN}/com.astroman.agent" >/dev/null 2>&1 || true
  sleep 1
fi

echo ""
echo "AstroMan 施压节点已安装"
echo "  节点名  ：${NAME:-$(hostname -s)}"
echo "  配置    ：${CONFIG}"
echo "  数据目录：${DATA_DIR}"
echo "  启动项  ：${PLIST}（${DOMAIN}）"
echo "  常用命令：astroman-agent start | stop | restart | status | logs | uninstall"
