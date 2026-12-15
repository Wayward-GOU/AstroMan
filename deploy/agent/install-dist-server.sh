#!/usr/bin/env bash
# AstroMan 通用压测包下载服务一键安装（只用 Python 标准库，无需 nginx）
#
# 作用：把 dist-server.py 装到分发目录，注册 systemd 服务 astroman-dist，
#       从 /app/astroman 提供 /api/version/download/<文件名> 下载。
#
# 用法：
#   sudo bash install-dist-server.sh [--dir /app/astroman] [--port 18765] [--host 0.0.0.0]
#   sudo bash install-dist-server.sh --uninstall [--purge] [--dir /app/astroman]
#
# 环境变量：
#   ASTROMAN_DIST_USER   运行服务的系统用户（默认执行 sudo 的登录用户）
#   ASTROMAN_DIST_DIR    分发目录（可被 --dir 覆盖，默认 /app/astroman）
#   ASTROMAN_DIST_PORT   监听端口（可被 --port 覆盖，默认 18765）
set -euo pipefail

INSTALL_DIR="${ASTROMAN_DIST_DIR:-/app/astroman}"
# 默认使用 18765（不常用端口，避免与 8000/8080/8081 等常用端口冲突）
PORT="${ASTROMAN_DIST_PORT:-18765}"
HOST="0.0.0.0"
SERVICE_NAME="astroman-dist"
UNINSTALL=0
PURGE=0

usage() {
  cat <<'USAGE'
AstroMan 通用压测包下载服务安装脚本（无需 nginx）

用法：
  sudo bash install-dist-server.sh [选项]
  sudo bash install-dist-server.sh --uninstall [--purge] [--dir DIR]

选项：
  --dir DIR      分发文件目录（默认 /app/astroman）
  --port PORT    HTTP 监听端口（默认 18765）
  --host HOST    监听地址（默认 0.0.0.0）
  --uninstall    卸载 systemd 服务（默认不删除分发目录中的文件）
  --purge        配合 --uninstall：额外删除本脚本复制的分发文件（不动 relay/data）
  -h, --help     显示本帮助

安装完成后：
  http://<服务器IP>:<端口>/api/version/download/<文件名>
  http://<服务器IP>:<端口>/api/version/download/start-agent.sh
  健康检查：http://127.0.0.1:<端口>/healthz

日常运维：
  systemctl status astroman-dist --no-pager
  journalctl -u astroman-dist -f
  systemctl restart astroman-dist
USAGE
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dir)
      [[ $# -ge 2 ]] || { echo "错误：--dir 缺少参数" >&2; exit 1; }
      INSTALL_DIR="$2"
      shift 2
      ;;
    --port)
      [[ $# -ge 2 ]] || { echo "错误：--port 缺少参数" >&2; exit 1; }
      PORT="$2"
      shift 2
      ;;
    --host)
      [[ $# -ge 2 ]] || { echo "错误：--host 缺少参数" >&2; exit 1; }
      HOST="$2"
      shift 2
      ;;
    --uninstall)
      UNINSTALL=1
      shift
      ;;
    --purge)
      PURGE=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "错误：未知参数 $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [[ "${EUID:-$(id -u)}" -ne 0 ]]; then
  echo "错误：请使用 root 运行（sudo bash $0）" >&2
  exit 1
fi

if [[ "${PURGE}" == "1" && "${UNINSTALL}" != "1" ]]; then
  echo "错误：--purge 需要与 --uninstall 一起使用" >&2
  exit 1
fi

SERVICE_FILE="/etc/systemd/system/${SERVICE_NAME}.service"

has_systemd() {
  command -v systemctl >/dev/null 2>&1 && [[ -d /run/systemd/system ]]
}

if [[ "${UNINSTALL}" == "1" ]]; then
  echo "==> 卸载下载服务 ${SERVICE_NAME}..."
  if has_systemd; then
    systemctl disable --now "${SERVICE_NAME}" >/dev/null 2>&1 || true
    rm -f "${SERVICE_FILE}"
    systemctl daemon-reload
  else
    rm -f "${SERVICE_FILE}"
  fi
  echo "✓ 已停止并移除服务 ${SERVICE_NAME}"
  if [[ "${PURGE}" == "1" ]]; then
    echo "==> 清理本脚本安装的分发文件（保留 relay/data）..."
    for name in dist-server.py install-dist-server.sh start-agent.sh start-agent.bat \
                install.sh install-mac.sh install.ps1 manifest.json; do
      if [[ -f "${INSTALL_DIR}/${name}" ]]; then
        rm -f "${INSTALL_DIR}/${name}"
      fi
    done
    if [[ -d "${INSTALL_DIR}" ]]; then
      for file in "${INSTALL_DIR}"/astroman-agent-*; do
        [[ -e "${file}" ]] || continue
        rm -f "${file}"
      done
    fi
    echo "✓ 已清理本脚本安装的分发文件"
    echo "  以下文件/目录未删除：relay/、data/、relay.json、relay.key、relay.crt 等"
  else
    echo "  分发目录与文件未删除: ${INSTALL_DIR}"
    echo "  如需连同本脚本安装的文件一起清理，请执行：sudo bash $0 --uninstall --purge"
  fi
  echo "  如需重新安装：sudo bash $0 --dir ${INSTALL_DIR} --port ${PORT}"
  exit 0
fi

if [[ ! "${PORT}" =~ ^[0-9]+$ ]] || (( PORT < 1 || PORT > 65535 )); then
  echo "错误：端口不合法：${PORT}（应为 1-65535 的数字）" >&2
  exit 1
fi
if [[ -z "${HOST}" ]]; then
  echo "错误：--host 不能为空" >&2
  exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
  echo "错误：未找到 python3，请先安装 python3（3.6+）" >&2
  exit 1
fi
PYTHON_BIN="$(command -v python3)"
if ! "${PYTHON_BIN}" -c 'import sys; raise SystemExit(0 if sys.version_info >= (3, 6) else 1)' >/dev/null 2>&1; then
  echo "错误：Python 版本过低，需要 Python 3.6+（当前 $("${PYTHON_BIN}" -V 2>&1)）" >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC_SERVER="${SCRIPT_DIR}/dist-server.py"
if [[ ! -f "${SRC_SERVER}" ]]; then
  echo "错误：未找到 ${SRC_SERVER}" >&2
  echo "请把 install-dist-server.sh 与 dist-server.py 放在同一目录后再执行" >&2
  exit 1
fi

echo "==> [1/5] 准备分发目录并复制文件..."
mkdir -p "${INSTALL_DIR}"
INSTALL_DIR="$(cd "${INSTALL_DIR}" && pwd)"
DEST_SERVER="${INSTALL_DIR}/dist-server.py"
if [[ "${SRC_SERVER}" != "${DEST_SERVER}" ]]; then
  install -m 0755 "${SRC_SERVER}" "${DEST_SERVER}"
else
  chmod 0755 "${DEST_SERVER}"
fi

# 如果同目录或 oneclick 子目录带了一键启动脚本，也同步到分发目录根下
for name in start-agent.sh start-agent.bat; do
  for candidate in "${SCRIPT_DIR}/${name}" "${SCRIPT_DIR}/oneclick/${name}"; do
    if [[ -f "${candidate}" && "${candidate}" != "${INSTALL_DIR}/${name}" ]]; then
      install -m 0755 "${candidate}" "${INSTALL_DIR}/${name}"
      break
    fi
  done
done
echo "    已安装: ${DEST_SERVER}"

for file in start-agent.sh start-agent.bat; do
  if [[ -f "${INSTALL_DIR}/${file}" ]] && grep -q "YOUR_SERVER_IP" "${INSTALL_DIR}/${file}"; then
    echo "提示：${INSTALL_DIR}/${file} 中仍是示例占位符 YOUR_SERVER_IP，请记得替换为实际服务器地址"
  fi
done

if ! has_systemd; then
  echo "未检测到 systemd；可手工前台运行："
  echo "  ${PYTHON_BIN} ${DEST_SERVER} --dir ${INSTALL_DIR} --host ${HOST} --port ${PORT}"
  exit 0
fi

SERVICE_USER="${ASTROMAN_DIST_USER:-${SUDO_USER:-$(id -un)}}"
if ! id "${SERVICE_USER}" >/dev/null 2>&1; then
  SERVICE_USER="root"
fi
if [[ "${SERVICE_USER}" != "root" ]] && command -v su >/dev/null 2>&1; then
  if ! su -s /bin/sh "${SERVICE_USER}" -c "test -r '${DEST_SERVER}' && test -x '${INSTALL_DIR}'" >/dev/null 2>&1; then
    echo "提示：运行用户 ${SERVICE_USER} 无法读取 ${INSTALL_DIR}，将改用 root 运行下载服务"
    SERVICE_USER="root"
  fi
fi
SERVICE_GROUP="$(id -gn "${SERVICE_USER}" 2>/dev/null || echo root)"

echo "==> [2/5] 检查端口 ${HOST}:${PORT}..."
if systemctl is-active --quiet "${SERVICE_NAME}" 2>/dev/null; then
  echo "    检测到已有 ${SERVICE_NAME} 正在运行，先停止以便更新..."
  systemctl stop "${SERVICE_NAME}"
fi
if ! "${PYTHON_BIN}" - "${HOST}" "${PORT}" <<'PYBIND'
import socket
import sys

host, port = sys.argv[1], int(sys.argv[2])
family = socket.AF_INET6 if ":" in host else socket.AF_INET
sock = socket.socket(family, socket.SOCK_STREAM)
sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
try:
    sock.bind((host, port))
except OSError as exc:
    print(f"错误：{host}:{port} 已被占用或无法绑定（{exc}）", file=sys.stderr)
    raise SystemExit(1)
finally:
    sock.close()
PYBIND
then
  echo "请先停止占用该端口的进程，或用 --port 指定其他端口" >&2
  exit 1
fi

echo "==> [3/5] 写入 systemd 服务 ${SERVICE_NAME}..."
cat > "${SERVICE_FILE}" <<UNIT
[Unit]
Description=AstroMan Agent Dist Download Server (stdlib, no nginx)
Documentation=https://github.com/Wayward-GOU/AstroMan
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=${SERVICE_USER}
Group=${SERVICE_GROUP}
WorkingDirectory=${INSTALL_DIR}
Environment=PYTHONDONTWRITEBYTECODE=1
Environment=PYTHONUNBUFFERED=1
ExecStart=${PYTHON_BIN} "${DEST_SERVER}" --dir "${INSTALL_DIR}" --host "${HOST}" --port ${PORT}
Restart=always
RestartSec=3

NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=read-only
PrivateTmp=true
PrivateDevices=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictSUIDSGID=true
ReadOnlyPaths=${INSTALL_DIR}

StandardOutput=journal
StandardError=journal
SyslogIdentifier=astroman-dist

[Install]
WantedBy=multi-user.target
UNIT

echo "==> [4/5] 启动服务并等待就绪..."
systemctl daemon-reload
systemctl enable "${SERVICE_NAME}" >/dev/null 2>&1 || true
if ! systemctl restart "${SERVICE_NAME}"; then
  echo "错误：systemd 启动 ${SERVICE_NAME} 失败，最近日志：" >&2
  journalctl -u "${SERVICE_NAME}" -n 40 --no-pager >&2 || true
  exit 1
fi

CHECK_HOST="${HOST}"
if [[ "${CHECK_HOST}" == "0.0.0.0" || "${CHECK_HOST}" == "::" ]]; then
  CHECK_HOST="127.0.0.1"
fi
if ! "${PYTHON_BIN}" - "${CHECK_HOST}" "${PORT}" <<'PYCHECK'
import sys
import time
import urllib.request

host, port = sys.argv[1], sys.argv[2]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
url = f"http://{host}:{port}/healthz"
last_error = None
deadline = time.time() + 10
while time.time() < deadline:
    try:
        with opener.open(url, timeout=2) as response:
            if response.read().strip() == b"ok":
                raise SystemExit(0)
    except Exception as exc:
        last_error = exc
    time.sleep(0.5)
print(f"错误：健康检查失败（{url}）：{last_error}", file=sys.stderr)
raise SystemExit(1)
PYCHECK
then
  echo "最近日志：" >&2
  journalctl -u "${SERVICE_NAME}" -n 40 --no-pager >&2 || true
  exit 1
fi

echo "==> [5/5] 检查防火墙并输出访问地址..."
FIREWALL_OPENED=0
if command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -q "Status: active"; then
  if ufw allow "${PORT}/tcp" >/dev/null 2>&1; then
    FIREWALL_OPENED=1
    echo "✓ 已放行本机 ufw TCP ${PORT}"
  fi
elif command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  if firewall-cmd --permanent --add-port="${PORT}/tcp" >/dev/null 2>&1 \
    && firewall-cmd --reload >/dev/null 2>&1; then
    FIREWALL_OPENED=1
    echo "✓ 已放行本机 firewalld TCP ${PORT}"
  fi
fi

echo "✓ 下载服务已启动：${SERVICE_NAME}（用户 ${SERVICE_USER}，端口 ${PORT}）"
echo "  分发目录：${INSTALL_DIR}"
echo "  一键脚本：http://<服务器IP>:${PORT}/api/version/download/start-agent.sh"
echo "  Windows ：http://<服务器IP>:${PORT}/api/version/download/start-agent.bat"
echo "  健康检查：http://127.0.0.1:${PORT}/healthz"
echo "  服务状态：systemctl status ${SERVICE_NAME} --no-pager"
echo "  查看日志：journalctl -u ${SERVICE_NAME} -f"
echo "  卸载服务：sudo bash $0 --uninstall          # 仅移除 systemd 服务"
echo "  彻底清理：sudo bash $0 --uninstall --purge  # 额外删除脚本/分发包（不动 relay/data）"
echo
if [[ "${FIREWALL_OPENED}" -eq 0 ]]; then
  echo "本机防火墙未自动放行，请按实际情况执行："
  echo "  ufw:       sudo ufw allow ${PORT}/tcp"
  echo "  firewalld: sudo firewall-cmd --permanent --add-port=${PORT}/tcp && sudo firewall-cmd --reload"
fi
echo "云服务器请在控制台安全组放行 TCP ${PORT}（入站）。"
