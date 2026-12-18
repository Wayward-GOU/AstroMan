#!/usr/bin/env bash
# AstroMan relay 全新服务器引导安装脚本
#
# 作用：下载仓库指定分支/标签，找到 deploy/install-relay.sh 并执行。
# 适合"服务器上还没有代码"的场景；已有仓库请直接用 deploy/install-relay.sh。
#
# 用法：
#   curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh \
#     | sudo bash -s -- --domain relay.example.com --ref develop-master-v2.0.3
#
# 参数：
#   --repo OWNER/NAME   仓库（默认 Wayward-GOU/AstroMan）
#   --ref REF           分支或标签（默认 main；当前 relay 在 develop-master-v2.0.3）
#   --archive URL       直接指定 tar.gz 地址，跳过 GitHub 下载
#   --sha256 HEX        校验下载包 SHA-256（推荐生产使用）
#   其余参数原样传给 deploy/install-relay.sh：
#     --domain、--dir、--data-dir、--control-port、--tunnel-port、--admin-port、
#     --open-firewall、--no-open-firewall、
#     --panel-public、--no-join、--force、--no-start
#
# 零参数即可：未给 --domain 时自动探测本机公网 IP 作为证书 SAN，
# 并在结束时打印完整交付块（面板地址、令牌、组织密钥、指纹与加入串）。
# 默认安装到 /app/astroman（数据在 /app/astroman/data），不新建系统用户，
# 服务以执行 sudo 的登录用户运行。
# 安全默认：不自动修改主机防火墙；需要放行时显式传 --open-firewall。
set -euo pipefail

REPO="Wayward-GOU/AstroMan"
REF="main"
ARCHIVE=""
SHA256=""
PASSTHROUGH=()

usage() {
  cat <<'EOF'
AstroMan relay 全新服务器引导安装

用法：
  curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh | sudo bash

可选参数（写在 `bash -s --` 之后）：
  --domain DOMAIN     证书域名或 IP（默认自动探测公网 IP）
  --ref REF           分支或标签（默认 main）
  --repo OWNER/NAME   仓库（默认 Wayward-GOU/AstroMan）
  --archive URL       直接指定 tar.gz 地址，跳过 GitHub 下载
  --sha256 HEX        校验下载包 SHA-256（生产推荐）
  --panel-public      面板监听 0.0.0.0:9443（HTTPS，自签证书）
  --open-firewall     显式放行 443/8443（默认不修改主机防火墙）
  --no-open-firewall  兼容旧参数：不放行防火墙（默认行为）
  --no-join           安装结束不自动签发加入串
  --no-start          只安装不启动（排障用）

示例：
  # 最简：零参数（自动探测公网 IP、打印完整交付块，不改主机防火墙）
  curl -fsSL .../deploy/bootstrap-relay.sh | sudo bash

  # 带域名并显式放行防火墙
  curl -fsSL .../deploy/bootstrap-relay.sh | sudo bash -s -- --domain relay.example.com --open-firewall

  # 固定版本并校验安装包
  curl -fsSL .../deploy/bootstrap-relay.sh | sudo bash -s -- --ref v2.0.3 --sha256 <HEX>
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --repo)
      REPO="${2:?--repo 需要参数}"
      shift 2
      ;;
    --ref)
      REF="${2:?--ref 需要参数}"
      shift 2
      ;;
    --archive)
      ARCHIVE="${2:?--archive 需要参数}"
      shift 2
      ;;
    --sha256)
      SHA256="${2:?--sha256 需要参数}"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      PASSTHROUGH+=("$1")
      shift
      ;;
  esac
done

if [[ "${EUID}" -ne 0 ]]; then
  echo "请使用 sudo 运行本脚本" >&2
  exit 2
fi
PYTHON_BIN="${PYTHON_BIN:-python3}"
for command in tar "${PYTHON_BIN}" openssl; do
  if ! command -v "${command}" >/dev/null 2>&1; then
    echo "缺少 ${command}，请先安装后重试（可用 PYTHON_BIN 指定 3.9+ 解释器）" >&2
    exit 2
  fi
done

DOWNLOADER=""
if command -v curl >/dev/null 2>&1; then
  DOWNLOADER="curl"
elif command -v wget >/dev/null 2>&1; then
  DOWNLOADER="wget"
else
  echo "缺少 curl 或 wget，无法下载安装包" >&2
  exit 2
fi

# 零参数时自动探测公网 IP 作为证书 SAN，避免默认 relay.local 导致客户端连不上
DOMAIN_GIVEN=""
for argument in "${PASSTHROUGH[@]:-}"; do
  if [[ "${argument}" == "--domain" ]]; then
    DOMAIN_GIVEN="1"
  fi
done
if [[ -z "${DOMAIN_GIVEN}" ]]; then
  PUBLIC_IP=""
  if [[ "${DOWNLOADER}" == "curl" ]]; then
    PUBLIC_IP="$(curl -4fsS --max-time 6 https://api.ipify.org 2>/dev/null || true)"
    if [[ -z "${PUBLIC_IP}" ]]; then
      PUBLIC_IP="$(curl -4fsS --max-time 6 https://ifconfig.me/ip 2>/dev/null || true)"
    fi
  else
    PUBLIC_IP="$(wget -qO- -T 6 https://api.ipify.org 2>/dev/null || true)"
  fi
  if [[ "${PUBLIC_IP}" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}$ ]]; then
    PASSTHROUGH+=(--domain "${PUBLIC_IP}")
    echo "==> 未指定 --domain，自动使用本机公网 IP：${PUBLIC_IP}"
  else
    echo "==> 未能探测公网 IP，证书将使用默认域名 relay.local（可显式传 --domain）"
  fi
fi

URL="${ARCHIVE:-https://codeload.github.com/${REPO}/tar.gz/${REF}}"
TEMPORARY="$(mktemp -d)"
trap 'rm -rf "${TEMPORARY}"' EXIT
ARCHIVE_PATH="${TEMPORARY}/source.tar.gz"

echo "==> 准备安装包 ${URL}"
if [[ "${URL}" == file://* ]]; then
  cp "${URL#file://}" "${ARCHIVE_PATH}"
elif [[ -f "${URL}" ]]; then
  echo "==> 使用本地安装包"
  cp "${URL}" "${ARCHIVE_PATH}"
elif [[ "${DOWNLOADER}" == "curl" ]]; then
  curl -fL --retry 3 --connect-timeout 15 -o "${ARCHIVE_PATH}" "${URL}"
else
  wget -T 15 -O "${ARCHIVE_PATH}" "${URL}"
fi

if [[ -n "${SHA256}" ]]; then
  if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL="$(sha256sum "${ARCHIVE_PATH}" | awk '{print $1}')"
  else
    ACTUAL="$(shasum -a 256 "${ARCHIVE_PATH}" | awk '{print $1}')"
  fi
  if [[ "${ACTUAL,,}" != "${SHA256,,}" ]]; then
    echo "校验失败：期望 ${SHA256}，实际 ${ACTUAL}" >&2
    exit 2
  fi
  echo "==> SHA-256 校验通过"
fi

echo "==> 解压安装包"
tar -xzf "${ARCHIVE_PATH}" -C "${TEMPORARY}"
ROOT_DIR="$(find "${TEMPORARY}" -mindepth 1 -maxdepth 1 -type d -print -quit)"
if [[ -z "${ROOT_DIR}" ]]; then
  ROOT_DIR="${TEMPORARY}"
fi
if [[ ! -d "${ROOT_DIR}/relay" ]]; then
  # 兼容平铺包（relay/ 与 deploy/ 直接位于包根）或多层目录的离线包
  CANDIDATE="$(find "${TEMPORARY}" -maxdepth 3 -type d -name relay -print -quit)"
  if [[ -n "${CANDIDATE}" ]]; then
    ROOT_DIR="$(dirname "${CANDIDATE}")"
  fi
fi
if [[ -z "${ROOT_DIR}" || ! -d "${ROOT_DIR}/relay" ]]; then
  echo "当前 ref（${REF}）不包含 relay/ 目录，请用 --ref 指定包含 relay 的分支或标签" >&2
  exit 2
fi
if [[ ! -f "${ROOT_DIR}/deploy/install-relay.sh" ]]; then
  echo "安装包缺少 deploy/install-relay.sh" >&2
  exit 2
fi

echo "==> 执行安装"
if [[ ${#PASSTHROUGH[@]} -gt 0 ]]; then
  bash "${ROOT_DIR}/deploy/install-relay.sh" "${PASSTHROUGH[@]}"
else
  bash "${ROOT_DIR}/deploy/install-relay.sh"
fi
