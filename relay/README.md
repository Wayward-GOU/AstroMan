# AstroMan relay

公网会合服务（rendezvous relay），Python 3.9+ 标准库实现，零第三方依赖。

- 控制面：TLS + NDJSON（默认 443）
- 隧道面：TLS 原始字节拼接（默认 8443）
- 运维面板：只读 + 熔断（默认 127.0.0.1:9443）
- 数据：SQLite（组织、设备、票据、任务、邀请、审计），不保存采样与报告

完整设计见 [企业级方案](../docs/design/distributed-relay-enterprise-plan.md)，协议见 [relay-protocol.md](../docs/deployment/relay-protocol.md)，部署运维见 [relay-deployment.md](../docs/deployment/relay-deployment.md)。

## 快速启动

### 服务器一键安装（推荐）

全新服务器可以直接下载并安装：

```bash
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh \
  | sudo bash -s -- --domain relay.example.com --ref develop-master-v2.0.0
```

代码已经在服务器上时：

```bash
sudo bash deploy/install-relay.sh --domain relay.example.com
```

### 只生成配置与证书

```bash
python3 -m relay --init --dir . --data-dir ./data --domain relay.local
python3 -m relay --config relay.json
```

回环联调时可以临时把 `tls.enabled` 设为 `false`（仅允许 `127.0.0.1`），生产必须开启 TLS。

## 测试

```bash
python3 -m compileall -q relay tools
python3 -m unittest discover -s relay/tests -v
```

## 协议烟测

```bash
# 组织注册 → 生成票据 → agent 登记 → 心跳 → 主控查看设备池
python3 tools/relay_probe.py org-register --url 127.0.0.1:18443 --insecure --org-key <HEX>
python3 tools/relay_probe.py ticket-create --url 127.0.0.1:18443 --insecure --org-key <HEX> --count 1
python3 tools/relay_probe.py agent-enroll --url 127.0.0.1:18443 --insecure --org-id <ORG> --ticket <TICKET>
python3 tools/relay_probe.py agent-heartbeat --url 127.0.0.1:18443 --insecure --token <DEVICE_TOKEN> --device-id dev-01
python3 tools/relay_probe.py agents-list --url 127.0.0.1:18443 --insecure --token <MASTER_TOKEN> --json
```

## 目录

```text
relay/
  __main__.py      进程入口（--config / --check / --print-fingerprint）
  config.py        JSON 配置与 TLS
  protocol.py      NDJSON、错误码、限速、reqId 缓存
  auth.py          组织派生、PBKDF2、token、ticket
  store.py         SQLite 存储与审计
  registry.py      在线设备、邀请状态机、任务管理
  server.py        控制面 + 隧道面编排
  tunnel.py        隧道票据与字节拼接
  admin.py         只读运维面板
  metrics.py       计数器
  audit.py         审计包装与哈希链
  tests/           unittest
relay/CONTRACT.md  并行开发接口契约
```

## 安全提示

- 组织密钥只在主控侧保存，agent 使用一次性登记票据。
- 隧道使用一次性 `tunnel_ticket`，长期 token 不直接用于隧道握手。
- 面板默认只监听回环；对外访问请走 SSH 隧道或 IP 白名单。
- 自签证书不豁免域名备案；大陆云主机需先确认合规要求。
