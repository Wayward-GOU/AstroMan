#!/usr/bin/env bash
# AstroMan relay 一键安装脚本（Ubuntu / CentOS 等 systemd 系统）
#
# 用法：
#   sudo bash deploy/install-relay.sh --domain relay.example.com
#
# 可选：
#   --dir DIR           安装目录（默认 /app/astroman）
#   --data-dir DIR      数据目录（默认 <安装目录>/data）
#   --domain DOMAIN     证书域名或 IP（默认 relay.local）
#   --control-port PORT 控制面端口（默认 443）
#   --tunnel-port PORT  隧道面端口（默认 8443）
#   --admin-port PORT   运维面板端口（默认 9443，仅回环）
#   --force             覆盖已有 relay.json 与证书
#   --open-firewall     显式放行控制面与隧道面端口（默认不修改主机防火墙）
#   --panel-public      面板监听 0.0.0.0:<admin-port>（HTTPS + 自签证书），默认仅回环
#   --no-join           安装结束不自动签发加入串
#   --no-start          只安装不启动（排障用）
#
# 脚本做四件事：准备目录、复制代码、生成配置与自签证书、安装并启动 systemd。
# 不新建系统用户：服务以执行 sudo 的登录用户运行（直接 root 登录则用 root），
# 低于 1024 的端口由 systemd 授予 CAP_NET_BIND_SERVICE，进程本身不提升为 root。
# 需要换运行用户时：sudo env ASTROMAN_RELAY_USER=<已有用户> bash deploy/install-relay.sh
set -euo pipefail

DOMAIN="relay.local"
DOMAIN_GIVEN=""
INSTALL_DIR="/app/astroman"
DATA_DIR=""
CONTROL_PORT="443"
TUNNEL_PORT="8443"
ADMIN_PORT="9443"
FORCE=""
# 安全默认：不自动改主机防火墙；需要放行时显式传 --open-firewall
OPEN_FIREWALL=""
NO_START=""
PANEL_PUBLIC=""
NO_JOIN=""
SERVICE_NAME="astroman-relay"
SERVICE_FILE="/etc/systemd/system/${SERVICE_NAME}.service"

usage() {
  sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --domain)
      DOMAIN="${2:?--domain 需要参数}"
      DOMAIN_GIVEN="1"
      shift 2
      ;;
    --control-port)
      CONTROL_PORT="${2:?--control-port 需要参数}"
      shift 2
      ;;
    --tunnel-port)
      TUNNEL_PORT="${2:?--tunnel-port 需要参数}"
      shift 2
      ;;
    --admin-port)
      ADMIN_PORT="${2:?--admin-port 需要参数}"
      shift 2
      ;;
    --dir)
      INSTALL_DIR="${2:?--dir 需要参数}"
      shift 2
      ;;
    --data-dir)
      DATA_DIR="${2:?--data-dir 需要参数}"
      shift 2
      ;;
    --force)
      FORCE="--force"
      shift
      ;;
    --open-firewall)
      OPEN_FIREWALL="1"
      shift
      ;;
    --no-open-firewall)
      # 兼容旧参数：默认已经不放行防火墙
      OPEN_FIREWALL=""
      shift
      ;;
    --panel-public)
      PANEL_PUBLIC="1"
      shift
      ;;
    --no-join)
      NO_JOIN="1"
      shift
      ;;
    --no-start)
      NO_START="1"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "未知参数：$1" >&2
      usage
      exit 2
      ;;
  esac
done

if [[ "${EUID}" -ne 0 ]]; then
  echo "请使用 sudo 运行：sudo bash deploy/install-relay.sh --domain $DOMAIN" >&2
  exit 2
fi

# 端口必须是 1..65535 的整数；控制面/隧道面会写进加入串，面板只监听回环
for item in "控制面:${CONTROL_PORT}" "隧道面:${TUNNEL_PORT}" "面板:${ADMIN_PORT}"; do
  label="${item%%:*}"
  port="${item##*:}"
  if ! [[ "${port}" =~ ^[0-9]+$ ]] || (( 10#${port} < 1 || 10#${port} > 65535 )); then
    echo "${label}端口非法：${port}（需要 1..65535 的整数）" >&2
    exit 2
  fi
done
if (( 10#${CONTROL_PORT} == 10#${TUNNEL_PORT} || 10#${CONTROL_PORT} == 10#${ADMIN_PORT} || 10#${TUNNEL_PORT} == 10#${ADMIN_PORT} )); then
  echo "三个端口不能重复：控制面 ${CONTROL_PORT}、隧道面 ${TUNNEL_PORT}、面板 ${ADMIN_PORT}" >&2
  exit 2
fi

# 服务运行用户：默认 sudo 发起者；直接 root 登录时就是 root。
# 需要指定别的已有用户时：sudo ASTROMAN_RELAY_USER=deploy bash deploy/install-relay.sh ...
SERVICE_USER="${ASTROMAN_RELAY_USER:-${SUDO_USER:-$(id -un)}}"
if ! id -u "${SERVICE_USER}" >/dev/null 2>&1; then
  echo "找不到用户 ${SERVICE_USER}，请用存在的系统用户执行 sudo" >&2
  exit 2
fi
SERVICE_GROUP="$(id -gn "${SERVICE_USER}")"
# 未显式指定数据目录时，数据默认放在安装目录下，便于整体迁移与备份
if [[ -z "${DATA_DIR}" ]]; then
  DATA_DIR="${INSTALL_DIR}/data"
fi

# 解释器允许用 PYTHON_BIN 指定（CentOS / conda / pyenv 等系统 python3 不是 3.9+ 时）
PYTHON_BIN="${PYTHON_BIN:-$(command -v python3 2>/dev/null || true)}"
if [[ -z "${PYTHON_BIN}" ]]; then
  echo "缺少 python3，请先安装：apt install -y python3" >&2
  exit 2
fi
PYTHON_BIN="$(command -v "${PYTHON_BIN}" 2>/dev/null || echo "${PYTHON_BIN}")"
if ! "${PYTHON_BIN}" -c 'import sys; raise SystemExit(0 if sys.version_info >= (3, 9) else 1)'; then
  echo "当前解释器：$("${PYTHON_BIN}" -V 2>&1)（${PYTHON_BIN}）" >&2
  echo "需要 Python 3.9 及以上版本；可用 PYTHON_BIN=/usr/local/bin/python3 指定其它解释器后重试" >&2
  exit 2
fi
if ! command -v openssl >/dev/null 2>&1; then
  echo "缺少 openssl，请先安装：apt install -y openssl" >&2
  exit 2
fi

# 未指定 --domain 时自动探测公网 IP 作为证书 SAN：本地/公网都能直接生成可用加入串
if [[ -z "${DOMAIN_GIVEN}" ]]; then
  DETECTED_IP="$("${PYTHON_BIN}" - <<'PY' 2>/dev/null || true
import urllib.request
for url in ("https://api.ipify.org", "https://ifconfig.me/ip"):
    try:
        value = urllib.request.urlopen(url, timeout=5).read().decode("utf-8", "replace").strip()
        if value and all(part.isdigit() and 0 <= int(part) <= 255 for part in value.split(".")):
            print(value)
            break
    except Exception:
        continue
PY
)"
  if [[ "${DETECTED_IP}" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}$ ]]; then
    DOMAIN="${DETECTED_IP}"
    echo "==> 未指定 --domain，自动使用本机公网 IP：${DOMAIN}"
  else
    echo "==> 未能探测公网 IP，证书使用默认域名 relay.local（可显式传 --domain）"
  fi
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
if [[ ! -d "${ROOT_DIR}/relay" ]]; then
  echo "找不到 ${ROOT_DIR}/relay，请在仓库目录内运行本脚本" >&2
  exit 2
fi

echo "==> 准备目录（运行用户：${SERVICE_USER}:${SERVICE_GROUP}）"
# 先由 root 建目录并归属到运行用户；/app 本身保持 root 所有
install -d -m 0755 "${INSTALL_DIR}"
chown "${SERVICE_USER}:${SERVICE_GROUP}" "${INSTALL_DIR}"
install -d -o "${SERVICE_USER}" -g "${SERVICE_GROUP}" -m 0700 "${DATA_DIR}"

echo "==> 安装 relay 代码到 ${INSTALL_DIR}"
if [[ "$(cd "${ROOT_DIR}" && pwd -P)" == "$(cd "${INSTALL_DIR}" && pwd -P)" ]]; then
  # 离线包直接解压在安装目录：代码已在位，不再复制一份
  echo "    源码就在安装目录，跳过复制"
else
  mkdir -p "${INSTALL_DIR}/relay" "${INSTALL_DIR}/deploy"
  cp -a "${ROOT_DIR}/relay/." "${INSTALL_DIR}/relay/"
  # 安装/卸载/运维脚本一并落到安装目录，bootstrap 安装后 relay-ctl upgrade 仍可用
  cp -a "${ROOT_DIR}/deploy/." "${INSTALL_DIR}/deploy/"
fi
# 不要把本地测试缓存带进安装目录
rm -rf "${INSTALL_DIR}/relay/__pycache__" "${INSTALL_DIR}/relay/tests/__pycache__"

echo "==> 生成配置与自签证书（控制面 ${CONTROL_PORT} / 隧道面 ${TUNNEL_PORT} / 面板 ${ADMIN_PORT}）"
ADMIN_LISTEN="127.0.0.1:${ADMIN_PORT}"
if [[ -n "${PANEL_PUBLIC}" ]]; then
  ADMIN_LISTEN="0.0.0.0:${ADMIN_PORT}"
fi
(
  cd "${INSTALL_DIR}"
  "${PYTHON_BIN}" -m relay --init \
    --dir "${INSTALL_DIR}" \
    --data-dir "${DATA_DIR}" \
    --domain "${DOMAIN}" \
    --listen-control "0.0.0.0:${CONTROL_PORT}" \
    --listen-tunnel "0.0.0.0:${TUNNEL_PORT}" \
    --listen-admin "${ADMIN_LISTEN}" \
    ${FORCE}
)
# 记录解释器，relay-ctl 与后续升级沿用同一个 Python，避免系统 python3 版本不够
printf '%s\n' "${PYTHON_BIN}" > "${INSTALL_DIR}/.python"
chmod 0644 "${INSTALL_DIR}/.python"

chown -R "${SERVICE_USER}:${SERVICE_GROUP}" "${INSTALL_DIR}" "${DATA_DIR}"
chmod 600 "${INSTALL_DIR}/relay.json" "${INSTALL_DIR}/relay.key" "${INSTALL_DIR}/org.key" 2>/dev/null || true
chmod 644 "${INSTALL_DIR}/relay.crt" 2>/dev/null || true

if command -v systemctl >/dev/null 2>&1; then
  if [[ -f "${ROOT_DIR}/deploy/astroman-relay.service" ]]; then
    echo "==> 安装 systemd 单元"
    # 按实际安装/数据目录与运行用户生成单元，避免自定义目录或用户失效
    sed -e "s#/app/astroman/data#${DATA_DIR}#g" \
        -e "s#/app/astroman#${INSTALL_DIR}#g" \
        -e "s#/usr/bin/python3#${PYTHON_BIN}#g" \
        -e "s#^User=astroman\$#User=${SERVICE_USER}#" \
        -e "s#^Group=astroman\$#Group=${SERVICE_GROUP}#" \
        "${ROOT_DIR}/deploy/astroman-relay.service" > "${SERVICE_FILE}"
    chmod 0644 "${SERVICE_FILE}"
    systemctl daemon-reload
  fi
  if [[ -z "${NO_START}" ]]; then
    echo "==> 启动 ${SERVICE_NAME}"
    systemctl enable "${SERVICE_NAME}" >/dev/null
    systemctl restart "${SERVICE_NAME}"
    sleep 1
    systemctl --no-pager --full status "${SERVICE_NAME}" | head -20 || true
  fi
else
  echo "==> 未检测到 systemd，跳过服务安装"
  echo "    手动启动：cd ${INSTALL_DIR} && ${PYTHON_BIN} -m relay --config relay.json"
fi

if [[ -n "${OPEN_FIREWALL}" ]]; then
  echo "==> 放行端口 ${CONTROL_PORT}/${TUNNEL_PORT}"
  if command -v ufw >/dev/null 2>&1; then
    ufw allow "${CONTROL_PORT}/tcp" >/dev/null || true
    ufw allow "${TUNNEL_PORT}/tcp" >/dev/null || true
  elif command -v firewall-cmd >/dev/null 2>&1; then
    firewall-cmd --permanent --add-port="${CONTROL_PORT}/tcp" >/dev/null || true
    firewall-cmd --permanent --add-port="${TUNNEL_PORT}/tcp" >/dev/null || true
    firewall-cmd --reload >/dev/null || true
  else
    echo "    未找到 ufw / firewalld，请手动放行 ${CONTROL_PORT}/tcp 与 ${TUNNEL_PORT}/tcp"
  fi
else
  echo "==> 未修改主机防火墙（安全默认）。放行 ${CONTROL_PORT}/${TUNNEL_PORT} 可手动执行："
  echo "    ufw: sudo ufw allow ${CONTROL_PORT}/tcp && sudo ufw allow ${TUNNEL_PORT}/tcp"
  echo "    firewalld: sudo firewall-cmd --permanent --add-port=${CONTROL_PORT}/tcp --add-port=${TUNNEL_PORT}/tcp && sudo firewall-cmd --reload"
  echo "    云主机还需在安全组放行 ${CONTROL_PORT}/${TUNNEL_PORT}；${ADMIN_PORT} 只给管理网，不要暴露公网"
fi

run_as_service_user() {
  if [[ "${SERVICE_USER}" == "$(id -un)" ]]; then
    "$@"
  elif command -v runuser >/dev/null 2>&1; then
    runuser -u "${SERVICE_USER}" -- "$@"
  elif command -v sudo >/dev/null 2>&1; then
    sudo -u "${SERVICE_USER}" -- "$@"
  else
    "$@"
  fi
}

echo
echo "==> 安装完成"
echo "    安装目录：${INSTALL_DIR}"
echo "    数据目录：${DATA_DIR}"
echo "    运行用户：${SERVICE_USER}"
if [[ -n "${NO_START}" || -n "${NO_JOIN}" ]]; then
  (
    cd "${INSTALL_DIR}"
    # 未生成加入串时只输出掩码信息；需要完整交付再执行 relay-ctl handoff
    run_as_service_user "${PYTHON_BIN}" -m relay --config relay.json --info || true
  )
else
  # 一次性输出主控 / 施压机 / 运维所需的全部参数，整段复制即可转发
  (
    cd "${INSTALL_DIR}"
    run_as_service_user "${PYTHON_BIN}" -m relay --config relay.json --handoff \
      --count 1 --ttl-hours 24 --url "${DOMAIN}:${CONTROL_PORT}" || true
  )
fi

if [[ -f "${ROOT_DIR}/deploy/relay-ctl.sh" ]]; then
  install -m 0755 "${ROOT_DIR}/deploy/relay-ctl.sh" "${INSTALL_DIR}/relay-ctl.sh"
fi
if [[ -f "${INSTALL_DIR}/relay-ctl.sh" && -d /usr/local/bin && ! -e /usr/local/bin/relay-ctl ]]; then
  ln -sf "${INSTALL_DIR}/relay-ctl.sh" /usr/local/bin/relay-ctl 2>/dev/null || true
fi

echo "后续运维："
echo "  relay-ctl handoff          # 重新输出完整交付信息（含新加入串）"
echo "  relay-ctl info             # 只查看面板地址/令牌/组织密钥"
echo "  relay-ctl join --count 3   # 只补签发加入串"
echo "  systemctl status ${SERVICE_NAME}"
echo "  journalctl -u ${SERVICE_NAME} -f"
