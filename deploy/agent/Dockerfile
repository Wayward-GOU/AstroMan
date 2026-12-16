# AstroMan 通用压测包（astroman-agent）容器镜像
#
# 构建（把对应平台的 astroman-agent 二进制放到构建上下文）：
#   docker build -f deploy/agent/Dockerfile -t astroman-agent:latest .
#
# 运行（局域网在线池，需要 host 网络才能广播发现）：
#   docker run -d --name astroman-agent --restart unless-stopped --network host \
#     --stop-timeout 15 --ulimit nofile=100000:100000 \
#     -e ASTROMAN_LAN=1 -e ASTROMAN_AUTO_ACCEPT=1 -e ASTROMAN_NAME=web-01 \
#     -v astroman-agent-data:/var/lib/astroman-agent \
#     astroman-agent:latest
#
# 运行（relay 模式，不要求 host 网络）：
#   docker run -d --name astroman-agent --restart unless-stopped --stop-timeout 15 \
#     --ulimit nofile=100000:100000 \
#     -e ASTROMAN_RELAY_STRING='astroman://relay?...' \
#     -v astroman-agent-data:/var/lib/astroman-agent \
#     astroman-agent:latest
#
# 一次性任务码：
#   docker run --rm --stop-timeout 15 \
#     -e ASTROMAN_TASK_CODE=ABCD2345 -e ASTROMAN_RELAY_URL=relay.example.com:18443 \
#     astroman-agent:latest join

FROM debian:bookworm-slim

ENV PYTHONUNBUFFERED=1 \
    ASTROMAN_CONFIG=/etc/astroman-agent/agent.json \
    ASTROMAN_DATA_DIR=/var/lib/astroman-agent

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
       libssl3 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 astroman \
    && useradd --system --uid 10001 --gid astroman --home-dir /var/lib/astroman-agent --shell /usr/sbin/nologin astroman \
    && mkdir -p /opt/astroman-agent /etc/astroman-agent /var/lib/astroman-agent \
    && chown -R astroman:astroman /var/lib/astroman-agent /etc/astroman-agent

COPY astroman-agent /opt/astroman-agent/astroman-agent
RUN chmod 0755 /opt/astroman-agent/astroman-agent

USER astroman
VOLUME ["/var/lib/astroman-agent"]

HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
  CMD ["/opt/astroman-agent/astroman-agent", "status", "--quiet", "--config", "/etc/astroman-agent/agent.json"]

ENTRYPOINT ["/opt/astroman-agent/astroman-agent"]
CMD ["run", "--config", "/etc/astroman-agent/agent.json"]
