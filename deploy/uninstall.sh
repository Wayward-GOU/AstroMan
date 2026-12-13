#!/usr/bin/env bash
# AstroMan relay 一键卸载：停服务、删 systemd 单元，并删除 /app/astroman
# （代码、relay.json、证书、org.key、data/、backup/ 都在这个目录下）。
#
#   sudo bash deploy/uninstall.sh --yes            # 连数据一起删
#   sudo bash deploy/uninstall.sh --yes --keep-data # 只删服务与代码，保留数据目录
#   sudo bash deploy/uninstall.sh --yes --dir /srv/astroman
#
# 卸载后再删掉解压出来的临时目录即可，例如：rm -rf /tmp/astroman-src
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ "${EUID}" -ne 0 ]]; then
  if command -v sudo >/dev/null 2>&1; then
    exec sudo -E bash "$0" "$@"
  fi
  echo "请使用 root 或 sudo 运行：sudo bash deploy/uninstall.sh --yes" >&2
  exit 2
fi

ASSUME_YES=""
KEEP_DATA=""
DIR="${ASTROMAN_RELAY_DIR:-/app/astroman}"
DATA_DIR="${ASTROMAN_RELAY_DATA:-}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --yes | -y) ASSUME_YES="1"; shift ;;
    --keep-data) KEEP_DATA="1"; shift ;;
    --dir) DIR="${2:?--dir 需要参数}"; shift 2 ;;
    --data-dir) DATA_DIR="${2:?--data-dir 需要参数}"; shift 2 ;;
    -h | --help) sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "未知参数：$1" >&2; exit 2 ;;
  esac
done

if [[ -z "${ASSUME_YES}" ]]; then
  echo "卸载会停止并删除 astroman-relay 服务，并删除安装目录 ${DIR}（含数据与备份）。"
  echo "确认后执行：sudo bash deploy/uninstall.sh --yes"
  echo "只想保留数据：sudo bash deploy/uninstall.sh --yes --keep-data"
  exit 2
fi

# 优先用安装目录里的 relay-ctl（安装时已复制过去），离线包里的作为兜底；
# 临时源码目录被删掉也能卸载。
CTL="${DIR}/relay-ctl.sh"
[[ -f "${CTL}" ]] || CTL="${SCRIPT_DIR}/relay-ctl.sh"
if [[ ! -f "${CTL}" ]]; then
  echo "E_UNINSTALL: 找不到 relay-ctl.sh（既不在 ${DIR}，也不在 ${SCRIPT_DIR}）" >&2
  exit 2
fi

export ASTROMAN_RELAY_DIR="${DIR}"
if [[ -n "${DATA_DIR}" ]]; then
  export ASTROMAN_RELAY_DATA="${DATA_DIR}"
fi

if [[ -n "${KEEP_DATA}" ]]; then
  bash "${CTL}" uninstall --yes
else
  bash "${CTL}" uninstall --purge --yes
fi
