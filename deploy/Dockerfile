# AstroMan relay 容器镜像（仅标准库，无需编译）
#
# 构建（仓库根目录执行）：
#   docker build -f deploy/Dockerfile -t astroman-relay:1 .
#
# 运行：
#   docker run -d --name astroman-relay \
#     -p 443:443 -p 8443:8443 \
#     -v /app/astroman/relay.json:/etc/astroman-relay/relay.json:ro \
#     -v /app/astroman/tls:/etc/astroman-relay/tls:ro \
#     -v /app/astroman/data:/app/astroman/data \
#     astroman-relay:1
#
# 注意：relay.json 中的 tls.cert / tls.key 必须指向容器内路径
# （例如 /etc/astroman-relay/tls/relay.crt），dataDir 必须指向
# /app/astroman/data 这个挂载卷。

FROM python:3.12-slim

ENV PYTHONUNBUFFERED=1 \
    PYTHONDONTWRITEBYTECODE=1 \
    LANG=C.UTF-8

# 非 root 运行；固定 uid/gid 便于宿主机卷权限对齐
RUN groupadd --system --gid 10001 astroman \
    && useradd --system --uid 10001 --gid astroman \
       --home-dir /app/astroman --shell /usr/sbin/nologin astroman \
    && mkdir -p /app/astroman/data /etc/astroman-relay \
    && chown -R astroman:astroman /app/astroman \
    && chmod 0700 /app/astroman/data

WORKDIR /app/astroman

# relay 是纯 Python 包（relay/__main__.py 入口），无第三方依赖
COPY relay/ /app/astroman/relay/

USER astroman

# 443 控制面 / 8443 隧道 / 9443 运维面板（默认仅容器内回环）
EXPOSE 443 8443 9443

VOLUME ["/app/astroman/data"]

# Docker 默认 net.ipv4.ip_unprivileged_port_start=0，非 root 可绑定 443；
# 若宿主改过该 sysctl，需为容器追加 --cap-add=NET_BIND_SERVICE 或改高位端口。
CMD ["python3", "-m", "relay", "--config", "/etc/astroman-relay/relay.json"]
