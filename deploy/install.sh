#!/usr/bin/env bash
# AstroMan relay 离线包一键安装：解压后只跑这一条命令。
#
#   sudo bash deploy/install.sh
#
# 它会：探测本机公网 IP 作为证书 SAN → 把 relay 代码装到 /app/astroman
# → 生成配置与自签证书 → 安装并启动 systemd 单元 → 输出面板地址、令牌、
# 证书指纹、组织密钥和一条 `astroman://` 加入串（整段复制转发即可连接）。
#
# 需要改目录 / 域名 / 放行防火墙时，参数原样透传给 install-relay.sh：
#   sudo bash deploy/install.sh --dir /srv/astroman --domain relay.example.com --open-firewall
#
# 装完 `relay-ctl` 已放进 PATH：
#   relay-ctl handoff        # 重新输出完整交付信息（含新加入串）
#   relay-ctl info           # 面板地址 / 令牌 / 组织密钥
#   relay-ctl status         # 服务状态与端口
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ ! -d "${ROOT_DIR}/relay" || ! -f "${SCRIPT_DIR}/install-relay.sh" ]]; then
  echo "E_INSTALL: 当前目录不像 relay 离线包（缺 relay/ 或 deploy/install-relay.sh）" >&2
  echo "  请在解压后的目录里执行：sudo bash deploy/install.sh" >&2
  exit 2
fi

# 非 root 时自动提权，避免装到一半才因为权限失败
if [[ "${EUID}" -ne 0 ]]; then
  if command -v sudo >/dev/null 2>&1; then
    exec sudo -E bash "$0" "$@"
  fi
  echo "请使用 root 或 sudo 运行：sudo bash deploy/install.sh" >&2
  exit 2
fi

# 安装目录以 install-relay.sh 的口径为准（默认 /app/astroman，可用 --dir 覆盖）
INSTALL_DIR="/app/astroman"
args=("$@")
for ((i = 0; i < ${#args[@]}; i++)); do
  if [[ "${args[i]}" == "--dir" && $((i + 1)) -lt ${#args[@]} ]]; then
    INSTALL_DIR="${args[i + 1]}"
  fi
done

bash "${SCRIPT_DIR}/install-relay.sh" "$@"

# 把运维入口留在安装目录并放进 PATH，后续运维不用再找离线包
if [[ -f "${SCRIPT_DIR}/relay-ctl.sh" && -d "${INSTALL_DIR}" ]]; then
  install -m 0755 "${SCRIPT_DIR}/relay-ctl.sh" "${INSTALL_DIR}/relay-ctl.sh"
  if [[ -d /usr/local/bin && ! -e /usr/local/bin/relay-ctl ]]; then
    if ln -sf "${INSTALL_DIR}/relay-ctl.sh" /usr/local/bin/relay-ctl 2>/dev/null; then
      echo "==> 运维入口：relay-ctl info|handoff|join|status|backup"
    fi
  fi
fi

echo "==> 卸载：sudo ${INSTALL_DIR}/relay-ctl.sh uninstall --purge --yes（保留数据就去掉 --purge）"
