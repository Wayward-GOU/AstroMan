#!/usr/bin/env bash
# AstroMan relay 本地模拟部署（OrbStack / Docker + systemd 容器）
#
# 用途：在 macOS 上用 OrbStack 起一个带 systemd 的 Debian 容器，把仓库里的
# relay 代码按真实服务器的方式安装一遍，并把 443/8443/9443 发布到 127.0.0.1，
# 装完即可用桌面端 AstroMan 直接连接，同时打印面板地址、令牌与加入串。
#
# 用法：
#   bash deploy/local-sim.sh            # 创建容器并安装（默认动作 up）
#   bash deploy/local-sim.sh status     # 查看服务、端口、健康检查与指纹
#   bash deploy/local-sim.sh info       # 面板地址、令牌、组织密钥
#   bash deploy/local-sim.sh join       # 再签发一条施压机加入串
#   bash deploy/local-sim.sh handoff    # 输出完整交付信息（整段复制）
#   bash deploy/local-sim.sh shell      # 进入容器
#   bash deploy/local-sim.sh clean      # 删除容器（保留镜像）
#   bash deploy/local-sim.sh clean --image   # 同时删除准备好的镜像
#
# 环境变量：
#   ASTROMAN_SIM_IMAGE   镜像名（默认 astroman-relay-sim:systemd）
#   ASTROMAN_SIM_NAME    容器名（默认 astro-relay-sim）
#   ASTROMAN_SIM_DOMAIN  证书域名（默认 127.0.0.1，含 IP SAN）
set -euo pipefail

IMAGE="${ASTROMAN_SIM_IMAGE:-astroman-relay-sim:systemd}"
CONTAINER="${ASTROMAN_SIM_NAME:-astro-relay-sim}"
DOMAIN="${ASTROMAN_SIM_DOMAIN:-127.0.0.1}"
REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ACTION="${1:-up}"

die() {
  echo "错误：$*" >&2
  exit 2
}

need_docker() {
  command -v docker >/dev/null 2>&1 || die "未找到 docker；请先启动 OrbStack"
  docker info >/dev/null 2>&1 || die "Docker 未就绪；请先启动 OrbStack"
}

container_exists() {
  docker ps -a --format '{{.Names}}' | grep -qx "${CONTAINER}"
}

ensure_image() {
  if docker image inspect "${IMAGE}" >/dev/null 2>&1; then
    return 0
  fi
  echo "==> 首次准备镜像 ${IMAGE}（拉取 debian:12 并安装 systemd/python3，约几分钟）"
  docker pull debian:12
  local prep="astroman-relay-prep-$$"
  docker rm -f "${prep}" >/dev/null 2>&1 || true
  docker run -d --name "${prep}" --privileged --cgroupns=host \
    -v /sys/fs/cgroup:/sys/fs/cgroup:rw debian:12 sleep infinity >/dev/null
  if ! docker exec "${prep}" bash -c 'export DEBIAN_FRONTEND=noninteractive
      apt-get update -qq && apt-get install -y -qq \
        systemd systemd-sysv python3 openssl sqlite3 curl iproute2 ca-certificates procps'; then
    docker rm -f "${prep}" >/dev/null 2>&1 || true
    die "镜像准备失败（检查网络或 Debian 软件源）"
  fi
  docker commit "${prep}" "${IMAGE}" >/dev/null
  docker rm -f "${prep}" >/dev/null 2>&1 || true
  echo "==> 镜像就绪：${IMAGE}"
}

start_container() {
  echo "==> 启动模拟服务器容器 ${CONTAINER}"
  if container_exists; then
    docker rm -f "${CONTAINER}" >/dev/null
  fi
  docker run -d --name "${CONTAINER}" --hostname relay-sim --privileged \
    --cgroupns=host -v /sys/fs/cgroup:/sys/fs/cgroup:rw \
    -p 127.0.0.1:443:443 -p 127.0.0.1:8443:8443 -p 127.0.0.1:9443:9443 \
    "${IMAGE}" /sbin/init >/dev/null

  local state=""
  local i
  for i in $(seq 1 30); do
    state="$(docker exec "${CONTAINER}" systemctl is-system-running 2>/dev/null || true)"
    case "${state}" in
      running|degraded) break ;;
    esac
    sleep 1
  done
  if [[ "${state}" != "running" && "${state}" != "degraded" ]]; then
    die "systemd 未就绪（当前状态：${state:-unknown}），可执行 docker logs ${CONTAINER} 排查"
  fi
}

copy_code() {
  echo "==> 复制 relay 代码到容器"
  docker exec "${CONTAINER}" mkdir -p /root/AstroMan
  # 目标已存在时 docker cp 会嵌套成 deploy/deploy，先清空
  docker exec "${CONTAINER}" rm -rf /root/AstroMan/relay /root/AstroMan/deploy
  docker cp "${REPO_DIR}/relay" "${CONTAINER}:/root/AstroMan/relay"
  docker cp "${REPO_DIR}/deploy" "${CONTAINER}:/root/AstroMan/deploy"
}

install_relay() {
  echo "==> 执行安装（domain=${DOMAIN}，面板公网监听）"
  # 面板必须监听 0.0.0.0 才能被端口映射访问；本机仅发布到 127.0.0.1，不对外暴露
  # 加入串由本脚本在最后统一签发，安装阶段用 --no-join 避免重复
  docker exec "${CONTAINER}" bash -c "cd /root/AstroMan && bash deploy/install-relay.sh --domain ${DOMAIN} --panel-public --no-join"
}

show_info() {
  docker exec "${CONTAINER}" bash -c "cd /root/AstroMan && bash deploy/relay-ctl.sh info"
}

show_handoff() {
  docker exec "${CONTAINER}" bash -c "cd /root/AstroMan && bash deploy/relay-ctl.sh handoff --count 1 --ttl-hours 24"
}

show_join() {
  echo
  echo "==> 施压机加入串（本地与公网部署都是这一串）"
  docker exec "${CONTAINER}" bash -c "cd /root/AstroMan && bash deploy/relay-ctl.sh join --count 1 --ttl-hours 24"
}

show_status() {
  docker exec "${CONTAINER}" bash -c 'cd /root/AstroMan && bash deploy/relay-ctl.sh status'
}

show_summary() {
  cat <<EOF

==> 模拟部署完成

安全提示：容器以 privileged + systemd 运行且挂载 cgroup，仅用于本机模拟与演练，
不要在承载生产服务的宿主机上运行；443/8443/9443 只发布到 127.0.0.1，不对公网暴露。

容器：${CONTAINER}（hostname relay-sim）
端口：127.0.0.1:443（控制面）、127.0.0.1:8443（隧道）、127.0.0.1:9443（面板）
面板：https://127.0.0.1:9443/  （自签证书，浏览器提示不受信任时选择继续访问）
中转地址、组织密钥、证书指纹、面板令牌与施压机加入串见上方「交付信息」。

桌面端连接：
  主控：分布式压测 → 公网设备池 → 中转地址填 127.0.0.1:443
  施压机：分布式压测 → 公网接入 → 粘贴上面的 astroman:// 加入串

常用操作：
  bash deploy/local-sim.sh handoff         # 重新输出完整交付信息（含新加入串）
  bash deploy/local-sim.sh info            # 面板令牌 / 组织密钥（掩码）
  bash deploy/local-sim.sh join            # 再签发一条加入串
  bash deploy/local-sim.sh status          # 状态 + 端口 + healthz + 指纹
  bash deploy/local-sim.sh shell           # 进入容器（可跑 relay-ctl 备份/恢复）
  bash deploy/local-sim.sh clean           # 删除容器
  bash deploy/local-sim.sh clean --image   # 连同镜像一起删除

容器内示例：
  cd /root/AstroMan && bash deploy/relay-ctl.sh join --count 2
  cd /root/AstroMan && bash deploy/relay-ctl.sh backup
EOF
}

case "${ACTION}" in
  up)
    need_docker
    ensure_image
    start_container
    copy_code
    install_relay
    echo
    show_status
    show_handoff
    show_summary
    ;;
  status)
    need_docker
    container_exists || die "容器 ${CONTAINER} 不存在，先执行 bash deploy/local-sim.sh"
    show_status
    ;;
  handoff)
    need_docker
    container_exists || die "容器 ${CONTAINER} 不存在，先执行 bash deploy/local-sim.sh"
    show_handoff
    ;;
  info)
    need_docker
    container_exists || die "容器 ${CONTAINER} 不存在，先执行 bash deploy/local-sim.sh"
    show_info
    ;;
  join)
    need_docker
    container_exists || die "容器 ${CONTAINER} 不存在，先执行 bash deploy/local-sim.sh"
    show_join
    ;;
  shell)
    need_docker
    container_exists || die "容器 ${CONTAINER} 不存在，先执行 bash deploy/local-sim.sh"
    exec docker exec -it "${CONTAINER}" bash
    ;;
  clean)
    need_docker
    docker rm -f "${CONTAINER}" >/dev/null 2>&1 || true
    echo "已删除容器 ${CONTAINER}"
    if [[ "${2:-}" == "--image" ]]; then
      docker rmi "${IMAGE}" >/dev/null 2>&1 || true
      echo "已删除镜像 ${IMAGE}"
    fi
    ;;
  help|-h|--help)
    sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'
    ;;
  *)
    die "未知动作：${ACTION}（可用 up/status/info/join/handoff/shell/clean）"
    ;;
esac
