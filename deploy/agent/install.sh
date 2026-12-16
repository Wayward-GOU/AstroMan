#!/usr/bin/env bash
# AstroMan 通用压测包 astroman-agent 安装脚本（Linux / systemd）
#
# 用法：
#   sudo bash install.sh --lan --auto-accept --name web-01
#   sudo bash install.sh --master 192.168.1.10:17801 --code 123456
#   sudo bash install.sh --relay 'astroman://relay?url=...&org=...&ticket=...&tunnel=8443&fp=...'
#   sudo bash install.sh --offline ./astroman-agent-2.0.1-linux-x86_64.tar.gz --lan
#
# 参数：
#   --lan                  局域网在线池常驻（默认，无需 relay）
#   --master HOST:PORT     局域网任务加入（配合 --code 或 --request）
#   --code CODE            6 位配对码（局域网）或省略时配合 --relay
#   --request              局域网审批模式加入
#   --relay JOIN_STRING    relay 加入串（astroman://relay?...）
#   --auto-accept          自动接受邀请（新版默认已开启，保留该参数用于兼容显式写法）
#   --name NAME            节点展示名（默认主机名）
#   --labels a,b           设备标签
#   --max-concurrency N    并发硬上限
#   --budget-mode auto|manual
#                          本机并发预算模式（默认 auto；systemd 服务同样生效）
#   --budget-max N         手动预算并发（1..100000；不写模式时隐含 manual）
#   --trust owned|borrowed 设备信任级别（默认 owned）
#   --config PATH          配置文件路径（默认 /etc/astroman-agent/agent.json）
#   --data-dir PATH        数据目录（默认 /var/lib/astroman-agent）
#   --dir PATH             安装目录（默认 /opt/astroman-agent）
#   --version V            固定版本（默认 manifest.latest）
#   --mirror URL           Agent 分发包目录（含 manifest.json 与包）；也可用 ASTROMAN_AGENT_MIRROR
#   --offline FILE         使用本地 tar.gz（需与 .sha256 同目录或内置校验）
#   --no-start             只安装不启动
#   --open-firewall        放行 UDP/TCP 17803（仅 LAN 在线池；默认不修改防火墙）
#   --uninstall [--purge]  停止并卸载（--purge 同时清理配置、令牌与数据）
#   -h, --help             显示帮助
#
# 说明：
#   - 本脚本只负责下载校验、安装二进制、写配置/登记、注册 systemd；
#   - 默认不修改主机防火墙，不自动审批邀请；
#   - 仅支持 Linux + systemd；Windows 用 deploy/agent/install.ps1，macOS 用 deploy/agent/install-mac.sh；
#   - 只需下载即启动（不装系统服务）时解压通用包后执行 ./start.sh 即可。

set -euo pipefail

MODE=""
MASTER=""
PAIR_CODE=""
REQUEST_MODE=""
RELAY_STRING=""
AUTO_ACCEPT=""
NAME=""
LABELS=""
MAX_CONCURRENCY=""
BUDGET_MODE=""
BUDGET_MAX=""
TRUST=""
CONFIG_PATH="/etc/astroman-agent/agent.json"
DATA_DIR="/var/lib/astroman-agent"
INSTALL_DIR="/opt/astroman-agent"
VERSION=""
MIRROR="${ASTROMAN_AGENT_MIRROR:-}"
OFFLINE=""
NO_START=""
OPEN_FIREWALL=""
UNINSTALL=""
PURGE=""

usage() {
  sed -n '2,39p' "$0" | sed 's/^# \{0,1\}//'
  exit "${1:-0}"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --lan) MODE="lan" ;;
    --master) MASTER="${2:?--master 需要参数}"; MODE="master"; shift ;;
    --code) PAIR_CODE="${2:?--code 需要参数}"; shift ;;
    --request) REQUEST_MODE="1" ;;
    --relay|--join-string) RELAY_STRING="${2:?--relay 需要参数}"; MODE="relay"; shift ;;
    --auto-accept) AUTO_ACCEPT="1" ;;
    --name) NAME="${2:?--name 需要参数}"; shift ;;
    --labels) LABELS="${2:?--labels 需要参数}"; shift ;;
    --max-concurrency) MAX_CONCURRENCY="${2:?--max-concurrency 需要参数}"; shift ;;
    --budget-mode) BUDGET_MODE="${2:?--budget-mode 需要参数}"; shift ;;
    --budget-max) BUDGET_MAX="${2:?--budget-max 需要参数}"; shift ;;
    --trust) TRUST="${2:?--trust 需要参数}"; shift ;;
    --config) CONFIG_PATH="${2:?--config 需要参数}"; shift ;;
    --data-dir) DATA_DIR="${2:?--data-dir 需要参数}"; shift ;;
    --dir) INSTALL_DIR="${2:?--dir 需要参数}"; shift ;;
    --version) VERSION="${2:?--version 需要参数}"; shift ;;
    --mirror) MIRROR="${2:?--mirror 需要参数}"; shift ;;
    --offline) OFFLINE="${2:?--offline 需要参数}"; shift ;;
    --no-start) NO_START="1" ;;
    --open-firewall) OPEN_FIREWALL="1" ;;
    --uninstall) UNINSTALL="1" ;;
    --purge) PURGE="1" ;;
    -h|--help) usage 0 ;;
    *) echo "未知参数：$1（使用 --help 查看说明）" >&2; usage 2 ;;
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

if [[ "${EUID}" -ne 0 ]]; then
  echo "请使用 sudo 运行：sudo bash $0 ..." >&2
  exit 2
fi

SERVICE_NAME="astroman-agent"
SERVICE_FILE="/etc/systemd/system/${SERVICE_NAME}.service"
RUN_USER="${SUDO_USER:-root}"
BINARY="/usr/local/bin/astroman-agent"

uninstall_agent() {
  systemctl disable --now "${SERVICE_NAME}" >/dev/null 2>&1 || true
  rm -f "${SERVICE_FILE}"
  systemctl daemon-reload >/dev/null 2>&1 || true
  rm -f "${BINARY}" "${INSTALL_DIR}/astroman-agent"
  if [[ -n "${PURGE}" ]]; then
    rm -rf "${DATA_DIR}" "$(dirname "${CONFIG_PATH}")"
    echo "已卸载并清理配置、令牌与数据"
  else
    echo "已卸载服务与二进制（保留配置与数据：${CONFIG_PATH}、${DATA_DIR}）"
  fi
  exit 0
}

if [[ -n "${UNINSTALL}" ]]; then
  uninstall_agent
fi

if ! command -v systemctl >/dev/null 2>&1; then
  echo "未检测到 systemd：本脚本仅支持 Linux + systemd；可手工解压通用包后执行 ./start.sh 前台运行，或安装 systemd 后使用" >&2
  exit 2
fi
ARCH="$(uname -m)"
case "${ARCH}" in
  x86_64|amd64) PLATFORM="linux-x86_64" ;;
  aarch64|arm64) PLATFORM="linux-aarch64" ;;
  *) echo "不支持的 CPU 架构：${ARCH}（当前仅支持 x86_64 / aarch64）" >&2; exit 2 ;;
esac

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT
PACKAGE=""
SHA_EXPECTED=""

if [[ -n "${OFFLINE}" ]]; then
  [[ -f "${OFFLINE}" ]] || { echo "离线包不存在：${OFFLINE}" >&2; exit 2; }
  PACKAGE="${OFFLINE}"
  if [[ -f "${OFFLINE}.sha256" ]]; then
    SHA_EXPECTED="$(awk '{print $1}' "${OFFLINE}.sha256" | head -n1)"
  fi
else
  [[ -n "${MIRROR}" ]] || {
    echo "需要 --mirror <URL> 或 --offline <tar.gz>；分发包目录需包含 manifest.json 与对应平台安装包" >&2
    exit 2
  }
  MIRROR="${MIRROR%/}"
  MANIFEST="${TMP_DIR}/manifest.json"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "${MIRROR}/manifest.json" -o "${MANIFEST}"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "${MANIFEST}" "${MIRROR}/manifest.json"
  else
    echo "缺少 curl 或 wget，无法下载分发包" >&2
    exit 2
  fi
  RESOLVED_VERSION="${VERSION}"
  if [[ -z "${RESOLVED_VERSION}" ]]; then
    RESOLVED_VERSION="$(sed -n 's/.*"latest"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "${MANIFEST}" | head -n1)"
  fi
  if [[ -z "${RESOLVED_VERSION}" ]]; then
    echo "无法从 manifest.json 解析 latest 版本，请用 --version 指定版本" >&2
    exit 2
  fi
  FILE="astroman-agent-${RESOLVED_VERSION}-${PLATFORM}.tar.gz"
  SHA_FILE="${TMP_DIR}/${FILE}.sha256"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "${MIRROR}/${FILE}.sha256" -o "${SHA_FILE}" 2>/dev/null || true
  else
    wget -qO "${SHA_FILE}" "${MIRROR}/${FILE}.sha256" 2>/dev/null || true
  fi
  if [[ -s "${SHA_FILE}" ]]; then
    SHA_EXPECTED="$(awk '{print $1}' "${SHA_FILE}" | head -n1)"
  else
    echo "manifest 目录缺少 ${FILE}.sha256，无法校验安装包完整性" >&2
    exit 2
  fi
  PACKAGE="${TMP_DIR}/${FILE}"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "${MIRROR}/${FILE}" -o "${PACKAGE}"
  else
    wget -qO "${PACKAGE}" "${MIRROR}/${FILE}"
  fi
fi

if [[ -n "${SHA_EXPECTED}" ]]; then
  if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL="$(sha256sum "${PACKAGE}" | awk '{print $1}')"
  else
    ACTUAL="$(shasum -a 256 "${PACKAGE}" | awk '{print $1}')"
  fi
  if [[ "${ACTUAL,,}" != "${SHA_EXPECTED,,}" ]]; then
    echo "安装包校验失败：期望 ${SHA_EXPECTED}，实际 ${ACTUAL}" >&2
    exit 2
  fi
  echo "==> 安装包 sha256 校验通过"
fi

mkdir -p "${INSTALL_DIR}"
tar -xzf "${PACKAGE}" -C "${TMP_DIR}"
BIN_SRC="$(find "${TMP_DIR}" -type f -name 'astroman-agent' -perm -u+x -print -quit || true)"
if [[ -z "${BIN_SRC}" ]]; then
  echo "安装包中未找到可执行文件 astroman-agent" >&2
  exit 2
fi
install -m 0755 "${BIN_SRC}" "${INSTALL_DIR}/astroman-agent"
ln -sf "${INSTALL_DIR}/astroman-agent" "${BINARY}"
BIN_VERSION="$("${INSTALL_DIR}/astroman-agent" --version 2>/dev/null || true)"
echo "==> 已安装 ${BIN_VERSION:-astroman-agent} 到 ${INSTALL_DIR}"

if [[ "${MODE}" == "relay" ]]; then
  [[ -n "${RELAY_STRING}" ]] || { echo "relay 模式需要 --relay '<astroman://relay?...>'" >&2; exit 2; }
  ENROLL_ARGS=(enroll --relay "${RELAY_STRING}" --config "${CONFIG_PATH}" --data-dir "${DATA_DIR}")
  [[ -n "${NAME}" ]] && ENROLL_ARGS+=(--name "${NAME}")
  [[ -n "${LABELS}" ]] && ENROLL_ARGS+=(--labels "${LABELS}")
  [[ -n "${MAX_CONCURRENCY}" ]] && ENROLL_ARGS+=(--max-concurrency "${MAX_CONCURRENCY}")
  [[ -n "${TRUST}" ]] && ENROLL_ARGS+=(--trust "${TRUST}")
  [[ -n "${AUTO_ACCEPT}" ]] && ENROLL_ARGS+=(--auto-accept)
  "${INSTALL_DIR}/astroman-agent" "${ENROLL_ARGS[@]}"
elif [[ "${MODE}" == "master" ]]; then
  [[ -n "${MASTER}" ]] || { echo "需要 --master <IP:端口>" >&2; exit 2; }
  JOIN_ARGS=(join --master "${MASTER}")
  if [[ -n "${REQUEST_MODE}" ]]; then
    JOIN_ARGS+=(--request)
  else
    [[ -n "${PAIR_CODE}" ]] || { echo "--master 需要 --code <6位配对码> 或 --request" >&2; exit 2; }
    JOIN_ARGS+=(--code "${PAIR_CODE}")
  fi
  [[ -n "${NAME}" ]] && JOIN_ARGS+=(--name "${NAME}")
  if [[ -n "${NO_START}" ]]; then
    echo "==> 已安装二进制（--no-start：未执行任务加入）"
    exit 0
  fi
  echo "==> 以一次性任务加入模式启动（Ctrl-C 结束）..."
  exec "${INSTALL_DIR}/astroman-agent" "${JOIN_ARGS[@]}"
else
  # 默认：局域网在线池常驻
  mkdir -p "$(dirname "${CONFIG_PATH}")"
  INIT_ARGS=(init-config --config "${CONFIG_PATH}" --data-dir "${DATA_DIR}")
  [[ -n "${NAME}" ]] && INIT_ARGS+=(--name "${NAME}")
  [[ -n "${LABELS}" ]] && INIT_ARGS+=(--labels "${LABELS}")
  [[ -n "${AUTO_ACCEPT}" ]] && INIT_ARGS+=(--auto-accept)
  [[ -n "${MAX_CONCURRENCY}" ]] && INIT_ARGS+=(--max-concurrency "${MAX_CONCURRENCY}")
  [[ -n "${TRUST}" ]] && INIT_ARGS+=(--trust "${TRUST}")
  "${INSTALL_DIR}/astroman-agent" "${INIT_ARGS[@]}"
  if [[ -n "${OPEN_FIREWALL}" ]]; then
    if command -v ufw >/dev/null 2>&1; then
      ufw allow 17803/tcp >/dev/null || true
      ufw allow 17803/udp >/dev/null || true
    elif command -v firewall-cmd >/dev/null 2>&1; then
      firewall-cmd --permanent --add-port=17803/tcp >/dev/null || true
      firewall-cmd --permanent --add-port=17803/udp >/dev/null || true
      firewall-cmd --reload >/dev/null || true
    fi
  fi
fi

# 注册 systemd（relay 模式写入 transport=relay；lan 模式写入 transport=lan）
mkdir -p "$(dirname "${CONFIG_PATH}")" "${DATA_DIR}"
chmod 0700 "$(dirname "${CONFIG_PATH}")" "${DATA_DIR}" 2>/dev/null || true
# 服务以执行 sudo 的登录用户运行：配置与数据目录归属需一致，避免 0600 配置不可读
chown -R "${RUN_USER}" "$(dirname "${CONFIG_PATH}")" "${DATA_DIR}" 2>/dev/null || true
SERVICE_ENV=""
if [[ -n "${BUDGET_MODE}" ]]; then
  SERVICE_ENV+="Environment=ASTROMAN_STRESS_BUDGET_MODE=${BUDGET_MODE}"$'\n'
fi
if [[ -n "${BUDGET_MAX}" ]]; then
  SERVICE_ENV+="Environment=ASTROMAN_STRESS_MAX_CONCURRENT=${BUDGET_MAX}"$'\n'
fi
cat > "${SERVICE_FILE}" <<UNIT
[Unit]
Description=AstroMan Load Agent
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=${RUN_USER}
ExecStart=${INSTALL_DIR}/astroman-agent run --config ${CONFIG_PATH}
${SERVICE_ENV}# 压测每个并发连接占一个 fd；systemd 默认软上限常见为 1024，会把自动并发预算压到 768
LimitNOFILE=100000
Restart=always
RestartSec=3
KillSignal=SIGTERM
TimeoutStopSec=15
NoNewPrivileges=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
UNIT

systemctl daemon-reload
if [[ -z "${NO_START}" ]]; then
  systemctl enable --now "${SERVICE_NAME}"
  sleep 1
  if systemctl is-active --quiet "${SERVICE_NAME}"; then
    echo "==> 服务已启动：systemctl status ${SERVICE_NAME}"
  else
    echo "服务未进入运行状态，请查看日志：journalctl -u ${SERVICE_NAME} -n 50" >&2
    exit 1
  fi
else
  systemctl enable "${SERVICE_NAME}"
  echo "==> 已注册服务（未启动）：systemctl start ${SERVICE_NAME}"
fi

echo ""
echo "AstroMan 施压节点已安装"
echo "  节点名  ：${NAME:-$(hostname)}"
echo "  配置    ：${CONFIG_PATH}"
echo "  数据目录：${DATA_DIR}"
echo "  服务    ：${SERVICE_NAME}（${NO_START:+已注册未启动}${NO_START:-运行中，开机自启}）"
echo "  常用命令：systemctl start|stop|restart|status ${SERVICE_NAME}"
echo "            astroman-agent status --config ${CONFIG_PATH}"
if [[ "${MODE}" == "master" ]]; then
  echo "  注：任务加入模式为一次性运行，已在上一步前台执行（--no-start 可用于仅写配置）"
fi
