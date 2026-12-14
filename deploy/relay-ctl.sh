#!/usr/bin/env bash
# AstroMan relay 运维管理脚本（systemd 系统）
#
# 常用：
#   sudo bash deploy/relay-ctl.sh info
#   sudo bash deploy/relay-ctl.sh handoff
#   sudo bash deploy/relay-ctl.sh join --count 3
#   sudo bash deploy/relay-ctl.sh panel
#   sudo bash deploy/relay-ctl.sh 2fa
#   sudo bash deploy/relay-ctl.sh status
#   sudo bash deploy/relay-ctl.sh fingerprint
#   sudo bash deploy/relay-ctl.sh logs
#   sudo bash deploy/relay-ctl.sh backup
#   sudo bash deploy/relay-ctl.sh restore /app/astroman/backup/relay-XXXX.tar.gz --yes
#   sudo bash deploy/relay-ctl.sh uninstall [--purge] --yes
#
# 环境变量：
#   ASTROMAN_RELAY_DIR          安装目录（默认 /app/astroman）
#   ASTROMAN_RELAY_DATA         数据目录（默认 /app/astroman/data）
#   ASTROMAN_RELAY_SERVICE      systemd 服务名（默认 astroman-relay）
#   ASTROMAN_RELAY_USER         运行用户（默认取 systemd 单元 User，其次 sudo 发起者）
#   ASTROMAN_RELAY_BACKUP_DIR   备份目录（默认 /app/astroman/backup）
set -euo pipefail

SERVICE_NAME="${ASTROMAN_RELAY_SERVICE:-astroman-relay}"
resolve_script_dir() {
  local source="${BASH_SOURCE[0]}"
  local directory
  if [[ "${source}" != /* ]]; then
    source="$(command -v "${source}" 2>/dev/null || echo "${source}")"
  fi
  while [[ -L "${source}" ]]; do
    directory="$(cd -P "$(dirname "${source}")" && pwd)"
    source="$(readlink "${source}")"
    [[ "${source}" != /* ]] && source="${directory}/${source}"
  done
  cd -P "$(dirname "${source}")" && pwd
}
SCRIPT_DIR="$(resolve_script_dir)"
# 安装目录优先 ASTROMAN_RELAY_DIR；未显式指定时，脚本所在目录有 relay.json 就用它，
# 兼容 --dir /srv/astroman 这类自定义安装（/usr/local/bin/relay-ctl 是软链，需先解引用）。
if [[ -n "${ASTROMAN_RELAY_DIR:-}" ]]; then
  INSTALL_DIR="${ASTROMAN_RELAY_DIR}"
elif [[ -f "${SCRIPT_DIR}/relay.json" ]]; then
  INSTALL_DIR="${SCRIPT_DIR}"
else
  INSTALL_DIR="/app/astroman"
fi
DATA_DIR="${ASTROMAN_RELAY_DATA:-${INSTALL_DIR}/data}"
BACKUP_DIR="${ASTROMAN_RELAY_BACKUP_DIR:-${INSTALL_DIR}/backup}"
CONFIG_FILE="${INSTALL_DIR}/relay.json"
SERVICE_FILE="/etc/systemd/system/${SERVICE_NAME}.service"

# 解释器：优先 PYTHON_BIN，其次安装时记录的 .python，最后 PATH 中的 python3。
# CentOS / conda / pyenv 环境里系统 python3 可能低于 3.9，安装器会把实际解释器写入 .python。
if [[ -z "${PYTHON_BIN:-}" && -f "${INSTALL_DIR}/.python" ]]; then
  PYTHON_BIN="$(head -n 1 "${INSTALL_DIR}/.python" 2>/dev/null || true)"
fi
PYTHON_BIN="${PYTHON_BIN:-python3}"
BACKUP_TEMP=""
BACKUP_STOPPED=0
RESTORE_TEMP=""

# 运行用户：优先读 systemd 单元（安装时已按登录用户写入），再退回 sudo 发起者
SERVICE_USER="${ASTROMAN_RELAY_USER:-}"
if [[ -z "${SERVICE_USER}" && -f "${SERVICE_FILE}" ]]; then
  SERVICE_USER="$(sed -n 's/^User=//p' "${SERVICE_FILE}" | head -1)"
fi
SERVICE_USER="${SERVICE_USER:-${SUDO_USER:-$(id -un)}}"
SERVICE_GROUP="$(id -gn "${SERVICE_USER}" 2>/dev/null || echo "${SERVICE_USER}")"

cleanup_backup() {
  [[ -n "${BACKUP_TEMP}" ]] && rm -rf "${BACKUP_TEMP}"
  if [[ "${BACKUP_STOPPED}" -eq 1 ]] && command -v systemctl >/dev/null 2>&1; then
    systemctl start "${SERVICE_NAME}" >/dev/null 2>&1 || true
  fi
}

cleanup_restore() {
  [[ -n "${RESTORE_TEMP}" ]] && rm -rf "${RESTORE_TEMP}"
}

usage() {
  sed -n '2,22p' "$0" | sed 's/^# \{0,1\}//'
}

die() {
  echo "错误：$*" >&2
  exit 2
}

need_root() {
  if [[ "${EUID}" -ne 0 ]]; then
    die "该操作需要 root，请使用 sudo 运行"
  fi
}

need_systemd() {
  if ! command -v systemctl >/dev/null 2>&1; then
    die "未检测到 systemd；请手动运行：cd ${INSTALL_DIR} && ${PYTHON_BIN} -m relay --config relay.json"
  fi
}

run_relay() {
  # 统一在安装目录执行：模块导入依赖 cwd 找到 relay 包。
  # 以服务运行用户执行，保证生成/读取的密钥文件属主与systemd一致；
  # root 视同服务用户时直接执行，避免多余的 runuser。
  if [[ "${EUID}" -eq 0 && "${SERVICE_USER}" != "root" && "${SERVICE_USER}" != "$(id -un)" ]] \
    && id -u "${SERVICE_USER}" >/dev/null 2>&1; then
    if command -v runuser >/dev/null 2>&1; then
      ( cd "${INSTALL_DIR}" 2>/dev/null || cd /; runuser -u "${SERVICE_USER}" -- "$@" )
      return
    fi
    if command -v sudo >/dev/null 2>&1; then
      ( cd "${INSTALL_DIR}" 2>/dev/null || cd /; sudo -u "${SERVICE_USER}" -- "$@" )
      return
    fi
  fi
  ( cd "${INSTALL_DIR}" 2>/dev/null || cd /; "$@" )
}

require_install() {
  [[ -f "${CONFIG_FILE}" ]] || die "找不到配置 ${CONFIG_FILE}，请先执行 install"
  [[ -d "${INSTALL_DIR}/relay" ]] || die "找不到 ${INSTALL_DIR}/relay，请先执行 install"
}

# install-relay.sh 可能和本脚本同级（离线包 deploy/），也可能在安装目录的 deploy/ 下
resolve_installer() {
  local candidate
  for candidate in "${SCRIPT_DIR}/install-relay.sh" "${SCRIPT_DIR}/deploy/install-relay.sh" \
    "${INSTALL_DIR}/deploy/install-relay.sh"; do
    if [[ -f "${candidate}" ]]; then
      echo "${candidate}"
      return 0
    fi
  done
  return 1
}

cmd_install() {
  need_root
  local installer
  installer="$(resolve_installer)" || die "找不到 install-relay.sh（找过 ${SCRIPT_DIR} 与 ${INSTALL_DIR}/deploy）"
  if [[ $# -eq 0 ]]; then
    echo "提示：未指定 --domain，将使用 relay.local；生产建议 --domain relay.example.com"
  fi
  bash "${installer}" "$@"
}

cmd_upgrade() {
  need_root
  local installer
  installer="$(resolve_installer)" || die "找不到 install-relay.sh（找过 ${SCRIPT_DIR} 与 ${INSTALL_DIR}/deploy）"
  echo "==> 升级会保留现有 relay.json 与证书；如需覆盖请额外传 --force"
  bash "${installer}" "$@"
}

cmd_check() {
  require_install
  run_relay "${PYTHON_BIN}" -m relay --check --config "${CONFIG_FILE}"
}

cmd_fingerprint() {
  require_install
  run_relay "${PYTHON_BIN}" -m relay --config "${CONFIG_FILE}" --print-fingerprint
}

cmd_info() {
  need_root
  require_install
  # 默认掩码输出；需要明文用 info --show-token 或直接 handoff
  run_relay "${PYTHON_BIN}" -m relay --config "${CONFIG_FILE}" --info "$@"
}

cmd_join() {
  need_root
  require_install
  run_relay "${PYTHON_BIN}" -m relay --config "${CONFIG_FILE}" --issue-join "$@"
}

cmd_handoff() {
  need_root
  require_install
  run_relay "${PYTHON_BIN}" -m relay --config "${CONFIG_FILE}" --handoff "$@"
}

cmd_org_key() {
  need_root
  require_install
  local mode="show"
  if [[ "${1:-}" == "--rotate" ]]; then
    mode="rotate"
  fi
  run_relay "${PYTHON_BIN}" -c 'import sys
from relay import auth
from relay.ops import ensure_org_key, org_key_path
force = sys.argv[1] == "rotate"
key = ensure_org_key(sys.argv[2], force=force)
print("组织密钥：%s" % key)
print("组织 ID：%s" % auth.org_id_from_key(key))
print("已写入：%s（0600，请妥善保管）" % org_key_path(sys.argv[2]))' "${mode}" "${INSTALL_DIR}"
}

cmd_panel() {
  require_install
  run_relay "${PYTHON_BIN}" -c 'import sys
from relay.ops import collect_info
info = collect_info(sys.argv[1])
print("面板监听：%s" % info["admin"]["listen"])
print("访问方式：%s" % info["admin"]["hint"])
print("二次因子：%s" % ("已启用" if info.get("adminTotpEnabled") else "未启用"))
print("查看令牌：sudo bash deploy/relay-ctl.sh info")' "${CONFIG_FILE}"
}

cmd_2fa() {
  require_install
  run_relay "${PYTHON_BIN}" -m relay --config "${CONFIG_FILE}" --gen-2fa "$@"
}

load_listen_ports() {
  CONTROL_PORT=443
  TUNNEL_PORT=8443
  ADMIN_PORT=9443
  if [[ -f "${CONFIG_FILE}" ]]; then
    local parsed
    parsed="$("${PYTHON_BIN}" - "${CONFIG_FILE}" <<'PY' 2>/dev/null || true
import json
import sys

def port(value, default):
    text = str(value or "").strip()
    if text.startswith("[") and "]" in text:
        text = text.split("]", 1)[1].lstrip(":")
    elif ":" in text:
        text = text.rsplit(":", 1)[1]
    try:
        return int(text)
    except ValueError:
        return default

raw = json.load(open(sys.argv[1], encoding="utf-8"))
listen = raw.get("listen") or {}
print(
    port(listen.get("control"), 443),
    port(listen.get("tunnel"), 8443),
    port(listen.get("admin"), 9443),
)
PY
)"
    if [[ -n "${parsed}" ]]; then
      read -r CONTROL_PORT TUNNEL_PORT ADMIN_PORT <<< "${parsed}" || true
    fi
  fi
}

cmd_status() {
  load_listen_ports
  echo "==> 服务状态"
  if command -v systemctl >/dev/null 2>&1; then
    systemctl --no-pager --full status "${SERVICE_NAME}" || true
  else
    echo "未检测到 systemd"
  fi
  echo
  echo "==> 监听端口（取自 relay.json）"
  if command -v ss >/dev/null 2>&1; then
    ss -lntp | grep -E ":(${CONTROL_PORT}|${TUNNEL_PORT}|${ADMIN_PORT})\b" || true
  else
    echo "未检测到 ss；请在服务器上确认 ${CONTROL_PORT}/${TUNNEL_PORT}/${ADMIN_PORT}"
  fi
  echo
  echo "==> 健康检查"
  if command -v curl >/dev/null 2>&1; then
    curl -fsS --max-time 3 "http://127.0.0.1:${ADMIN_PORT}/healthz" 2>/dev/null \
      || curl -fsS -k --max-time 3 "https://127.0.0.1:${ADMIN_PORT}/healthz" 2>/dev/null \
      || echo "健康检查失败（面板可能未启用或不在 ${ADMIN_PORT}）"
  else
    ADMIN_PORT="${ADMIN_PORT}" "${PYTHON_BIN}" - <<'PY' || true
import os
import ssl
import urllib.request

port = os.environ.get("ADMIN_PORT", "9443")
last = None
for scheme in ("http", "https"):
    try:
        context = ssl._create_unverified_context() if scheme == "https" else None
        print(urllib.request.urlopen(
            f"{scheme}://127.0.0.1:{port}/healthz", timeout=3, context=context
        ).read().decode())
        break
    except Exception as exc:
        last = exc
else:
    print("健康检查失败:", last)
PY
  fi
  echo
  echo "==> 证书指纹"
  if [[ -f "${CONFIG_FILE}" ]]; then
    cmd_fingerprint || true
  else
    echo "未安装：找不到 ${CONFIG_FILE}"
  fi
  echo
  echo "提示：relay-ctl info 查看面板地址、令牌与组织密钥；relay-ctl join 签发加入串"
}

cmd_logs() {
  need_systemd
  journalctl -u "${SERVICE_NAME}" -f
}

cmd_start() {
  need_root
  need_systemd
  systemctl start "${SERVICE_NAME}"
  systemctl --no-pager --full status "${SERVICE_NAME}" | head -20 || true
  echo
  cmd_info || true
  echo "生成加入串：sudo bash deploy/relay-ctl.sh handoff"
}

cmd_stop() {
  need_root
  need_systemd
  systemctl stop "${SERVICE_NAME}"
}

cmd_restart() {
  need_root
  need_systemd
  systemctl restart "${SERVICE_NAME}"
  systemctl --no-pager --full status "${SERVICE_NAME}" | head -20 || true
  echo
  cmd_info || true
  echo "生成加入串：sudo bash deploy/relay-ctl.sh handoff"
}

cmd_backup() {
  need_root
  require_install
  install -d -m 0700 "${BACKUP_DIR}"
  local stamp target
  [[ -f "${DATA_DIR}/relay.db" ]] || die "找不到 ${DATA_DIR}/relay.db"
  stamp="$(date +%Y%m%d-%H%M%S)"
  target="${BACKUP_DIR}/relay-${stamp}.tar.gz"
  BACKUP_TEMP="$(mktemp -d)"
  BACKUP_STOPPED=0
  trap cleanup_backup EXIT
  # sqlite3 .backup 以运行用户身份写入，临时目录需可写
  if [[ "${SERVICE_USER}" != "root" ]] && id -u "${SERVICE_USER}" >/dev/null 2>&1; then
    chown "${SERVICE_USER}:${SERVICE_GROUP}" "${BACKUP_TEMP}"
  fi

  echo "==> 备份数据库"
  if command -v sqlite3 >/dev/null 2>&1; then
    run_relay sqlite3 "${DATA_DIR}/relay.db" ".backup '${BACKUP_TEMP}/relay.db'"
  else
    echo "    未找到 sqlite3，改为短暂停服后复制（会有秒级中断）"
    if command -v systemctl >/dev/null 2>&1; then
      systemctl stop "${SERVICE_NAME}"
      BACKUP_STOPPED=1
    fi
    cp -a "${DATA_DIR}/relay.db" "${BACKUP_TEMP}/relay.db"
    for sidecar in relay.db-wal relay.db-shm; do
      if [[ -f "${DATA_DIR}/${sidecar}" ]]; then
        cp -a "${DATA_DIR}/${sidecar}" "${BACKUP_TEMP}/${sidecar}"
      fi
    done
  fi

  echo "==> 备份配置与证书"
  cp -a "${CONFIG_FILE}" "${BACKUP_TEMP}/relay.json"
  [[ -f "${INSTALL_DIR}/relay.crt" ]] && cp -a "${INSTALL_DIR}/relay.crt" "${BACKUP_TEMP}/relay.crt"
  [[ -f "${INSTALL_DIR}/relay.key" ]] && cp -a "${INSTALL_DIR}/relay.key" "${BACKUP_TEMP}/relay.key"
  # 组织密钥不进数据库，必须随备份一起保存，否则恢复后主控无法用原密钥登录
  [[ -f "${INSTALL_DIR}/org.key" ]] && cp -a "${INSTALL_DIR}/org.key" "${BACKUP_TEMP}/org.key"

  tar -czf "${target}" -C "${BACKUP_TEMP}" .
  chmod 600 "${target}"
  echo "备份完成：${target}"
  echo "注意：备份包含 relay.key / org.key，请按密钥标准加密保管。"
}

cmd_restore() {
  need_root
  local archive="" assume_yes=0
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --yes|-y) assume_yes=1; shift ;;
      *) archive="$1"; shift ;;
    esac
  done
  [[ -n "${archive}" && -f "${archive}" ]] || die "用法：restore <backup.tar.gz> --yes"
  if [[ "${assume_yes}" -ne 1 ]]; then
    die "恢复会覆盖当前配置与数据库，请确认后追加 --yes"
  fi
  require_install
  need_systemd

  RESTORE_TEMP="$(mktemp -d)"
  trap cleanup_restore EXIT
  tar -xzf "${archive}" -C "${RESTORE_TEMP}"
  [[ -f "${RESTORE_TEMP}/relay.db" ]] || die "备份包缺少 relay.db"

  echo "==> 停止服务"
  systemctl stop "${SERVICE_NAME}" || true
  install -m 0600 -o "${SERVICE_USER}" -g "${SERVICE_GROUP}" "${RESTORE_TEMP}/relay.db" "${DATA_DIR}/relay.db"
  rm -f "${DATA_DIR}/relay.db-wal" "${DATA_DIR}/relay.db-shm"
  if [[ -f "${RESTORE_TEMP}/relay.json" ]]; then
    install -m 0600 -o "${SERVICE_USER}" -g "${SERVICE_GROUP}" "${RESTORE_TEMP}/relay.json" "${CONFIG_FILE}"
  fi
  if [[ -f "${RESTORE_TEMP}/relay.crt" ]]; then
    install -m 0644 -o "${SERVICE_USER}" -g "${SERVICE_GROUP}" "${RESTORE_TEMP}/relay.crt" "${INSTALL_DIR}/relay.crt"
  fi
  if [[ -f "${RESTORE_TEMP}/relay.key" ]]; then
    install -m 0600 -o "${SERVICE_USER}" -g "${SERVICE_GROUP}" "${RESTORE_TEMP}/relay.key" "${INSTALL_DIR}/relay.key"
  fi
  if [[ -f "${RESTORE_TEMP}/org.key" ]]; then
    install -m 0600 -o "${SERVICE_USER}" -g "${SERVICE_GROUP}" "${RESTORE_TEMP}/org.key" "${INSTALL_DIR}/org.key"
  fi

  echo "==> 自检并启动"
  run_relay "${PYTHON_BIN}" -m relay --check --config "${CONFIG_FILE}"
  systemctl start "${SERVICE_NAME}"
  echo "恢复完成：${archive}"
}

cmd_uninstall() {
  need_root
  local assume_yes=0 purge=0
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --yes|-y) assume_yes=1; shift ;;
      --purge) purge=1; shift ;;
      *) die "未知参数：$1" ;;
    esac
  done
  [[ "${assume_yes}" -eq 1 ]] || die "卸载会删除服务；确认后追加 --yes（保留数据再加 --purge 才会删目录）"
  if command -v systemctl >/dev/null 2>&1; then
    systemctl stop "${SERVICE_NAME}" >/dev/null 2>&1 || true
    systemctl disable "${SERVICE_NAME}" >/dev/null 2>&1 || true
  fi
  rm -f "${SERVICE_FILE}"
  if command -v systemctl >/dev/null 2>&1; then
    systemctl daemon-reload || true
  fi
  echo "服务已卸载"
  # 安装时把 relay-ctl 软链到 /usr/local/bin，卸载时只删指向本次安装的那条
  local link="/usr/local/bin/relay-ctl"
  if [[ -L "${link}" ]]; then
    case "$(readlink "${link}")" in
      "${INSTALL_DIR}"/* | "${SCRIPT_DIR}"/*) rm -f "${link}" ;;
    esac
  fi
  if [[ "${purge}" -eq 1 ]]; then
    rm -rf "${INSTALL_DIR}" "${DATA_DIR}"
    echo "已按 --purge 删除安装目录 ${INSTALL_DIR} 与数据目录 ${DATA_DIR}"
    if [[ -d "${BACKUP_DIR}" ]]; then
      echo "备份目录仍在（不属于安装目录）：${BACKUP_DIR}，如不再需要请手动删除"
    fi
  else
    echo "数据目录保留在 ${DATA_DIR}"
    echo "如需删除安装/数据目录：sudo bash deploy/relay-ctl.sh uninstall --purge --yes"
  fi
}

COMMAND="${1:-help}"
if [[ $# -gt 0 ]]; then
  shift
fi

case "${COMMAND}" in
  install) cmd_install "$@" ;;
  upgrade) cmd_upgrade "$@" ;;
  check) cmd_check "$@" ;;
  info) cmd_info "$@" ;;
  handoff) cmd_handoff "$@" ;;
  join) cmd_join "$@" ;;
  org-key) cmd_org_key "$@" ;;
  panel) cmd_panel "$@" ;;
  2fa) cmd_2fa "$@" ;;
  fingerprint) cmd_fingerprint "$@" ;;
  status) cmd_status "$@" ;;
  logs) cmd_logs "$@" ;;
  start) cmd_start "$@" ;;
  stop) cmd_stop "$@" ;;
  restart) cmd_restart "$@" ;;
  backup) cmd_backup "$@" ;;
  restore) cmd_restore "$@" ;;
  uninstall) cmd_uninstall "$@" ;;
  help|-h|--help) usage ;;
  *) usage; die "未知命令：${COMMAND}" ;;
esac
