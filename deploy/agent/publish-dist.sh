#!/usr/bin/env bash
# AstroMan 通用压测包分发脚本（公网 / 内网静态目录）
#
# 用于内网或手工发布：把 CI 产出的分发目录同步到静态服务器目录。
# 分发目录（agent-dist）包含：manifest.json、各平台包、固定名最新包与 .sha256。
#
# 用法：
#   bash deploy/agent/publish-dist.sh <dist-dir> [target]
#   默认 target 为本机统一分发目录 /app/astroman：
#   bash deploy/agent/publish-dist.sh dist-agent
#   bash deploy/agent/publish-dist.sh dist-agent root@<服务器>:/app/astroman
#   ASTROMAN_DIST_PORT=2222 bash deploy/agent/publish-dist.sh dist-agent root@10.0.0.8:/app/astroman
#
# 说明：
#   - 目标含冒号时走 SSH + tar 管道（远端需有 ssh / tar / mkdir）；
#     SSH 密钥请提前配置 ssh-agent 或 ~/.ssh/config。
#   - 目标为本地路径时直接复制。
#   - 发布前会按 *.sha256 校验压缩包完整性。
set -euo pipefail

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" || $# -lt 1 ]]; then
  sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
  exit 0
fi

SRC="${1%/}"
# 统一分发目录：服务器 /app/astroman
TARGET="${2:-/app/astroman}"
[[ -d "${SRC}" ]] || { echo "分发目录不存在：${SRC}" >&2; exit 2; }
[[ -f "${SRC}/manifest.json" ]] || { echo "缺少 ${SRC}/manifest.json，请先完成打包" >&2; exit 2; }

verify_file() {
  local sha_file="$1"
  local file="${sha_file%.sha256}"
  local expected actual
  expected="$(awk '{print $1}' "${sha_file}" | head -n1)"
  [[ -n "${expected}" ]] || { echo "sha256 文件为空：${sha_file}" >&2; exit 2; }
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "${file}" | awk '{print $1}')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "${file}" | awk '{print $1}')"
  else
    echo "缺少 sha256sum / shasum，无法校验" >&2
    exit 2
  fi
  if [[ "${actual,,}" != "${expected,,}" ]]; then
    echo "校验失败：$(basename "${file}") 期望 ${expected} 实际 ${actual}" >&2
    exit 1
  fi
}

checked=0
for sha_file in "${SRC}"/astroman-agent-*.sha256; do
  [[ -e "${sha_file}" ]] || continue
  verify_file "${sha_file}"
  checked=$((checked + 1))
done
echo "==> 已校验 ${checked} 个安装包 sha256 与 manifest.json"

if [[ "${TARGET}" == *:* ]]; then
  HOST="${TARGET%%:*}"
  REMOTE_PATH="${TARGET#*:}"
  PORT="${ASTROMAN_DIST_PORT:-22}"
  SSH_OPTS=(-p "${PORT}" -o StrictHostKeyChecking=accept-new)
  echo "==> 通过 SSH 发布到 ${TARGET}"
  ssh "${SSH_OPTS[@]}" "${HOST}" "mkdir -p '${REMOTE_PATH}'"
  tar -czf - -C "${SRC}" . | ssh "${SSH_OPTS[@]}" "${HOST}" "tar -xzf - -C '${REMOTE_PATH}'"
  echo "已发布到 ${TARGET}"
else
  echo "==> 复制到本机目录 ${TARGET}"
  mkdir -p "${TARGET}"
  cp -a "${SRC}/." "${TARGET}/"
  echo "已发布到 ${TARGET}"
fi

echo ""
echo "分发目录已就绪："
echo "  manifest.json"
echo "  astroman-agent-linux-x86_64.tar.gz"
echo "  astroman-agent-macos-universal.tar.gz"
echo "  astroman-agent-windows-x86_64.zip"
echo "  <version> 版本化包与对应 .sha256"
