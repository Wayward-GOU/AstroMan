"""relay 一键初始化：生成配置、自签证书，并打印指纹与下一步操作。

用法：
  python3 -m relay --init --dir /app/astroman \
      --data-dir /app/astroman/data --domain relay.example.com

只依赖 Python 标准库与系统 `openssl`（用于生成自签证书）。
"""

import ipaddress
import json
import os
import re
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
from typing import Any

from .config import Config, Limits, parse_addr


def _listen_port(addr: Any, default: int) -> int:
    """从 ``host:port`` 取端口；解析失败时用默认值，仅供初始化提示使用。"""
    try:
        return parse_addr(str(addr))[1]
    except (TypeError, ValueError):
        return default


def _default_relay_id() -> str:
    """用主机名生成一个可读的 relayId；非法字符替换为 -。"""
    host = (socket.gethostname() or "relay").split(".")[0]
    safe = "".join(ch if ch.isalnum() or ch in "-_" else "-" for ch in host)
    return "relay-" + (safe[:32] or secrets.token_hex(4))


def _subject_alt_name(domain: str) -> str:
    """证书 SAN：IP 用 IP:，域名用 DNS:。"""
    try:
        ipaddress.ip_address(domain)
        return "IP:" + domain
    except ValueError:
        return "DNS:" + domain


def _generate_certificate(cert_path: str, key_path: str, domain: str, days: int = 365) -> None:
    """调用系统 openssl 生成自签证书；私钥 0600，证书 0644。

    有效期默认 365 天：自签证书同时作为客户端信任锚，长期证书会放大私钥泄露影响；
    到期前按部署文档轮换证书并重新分发指纹。

    用临时配置文件写扩展项，而不是 ``-addext``：CentOS 7 自带的 OpenSSL 1.0.2
    不支持 ``-addext``，但支持 ``-config`` + ``-extensions``。
    """
    openssl = shutil.which("openssl")
    if not openssl:
        raise RuntimeError("未找到 openssl，请先安装（Debian/Ubuntu: apt install openssl；CentOS: yum install openssl）")
    if not re.match(r"^[A-Za-z0-9._:-]+$", domain):
        raise RuntimeError("证书域名/IP 含非法字符：%s" % domain)
    os.makedirs(os.path.dirname(cert_path) or ".", exist_ok=True)
    os.makedirs(os.path.dirname(key_path) or ".", exist_ok=True)
    san = _subject_alt_name(domain)
    if san.startswith("IP:"):
        alt_names = "IP.1 = %s" % domain
    else:
        alt_names = "DNS.1 = %s" % domain
    config_text = (
        "[req]\n"
        "prompt = no\n"
        "distinguished_name = dn\n"
        "x509_extensions = v3_req\n"
        "\n"
        "[dn]\n"
        "CN = %s\n"
        "\n"
        "[v3_req]\n"
        "subjectAltName = @alt_names\n"
        "keyUsage = critical,digitalSignature,keyEncipherment\n"
        "extendedKeyUsage = serverAuth\n"
        "basicConstraints = critical,CA:TRUE\n"
        "\n"
        "[alt_names]\n"
        "%s\n" % (domain, alt_names)
    )
    config_path = None
    try:
        with tempfile.NamedTemporaryFile(
            "w", encoding="utf-8", prefix="astroman-openssl-", suffix=".cnf", delete=False
        ) as handle:
            handle.write(config_text)
            config_path = handle.name
        command = [
            openssl,
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            str(days),
            "-keyout",
            key_path,
            "-out",
            cert_path,
            "-subj",
            "/CN=" + domain,
            "-config",
            config_path,
            "-extensions",
            "v3_req",
        ]
        result = subprocess.run(command, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    finally:
        if config_path:
            try:
                os.unlink(config_path)
            except OSError:
                pass
    if result.returncode != 0:
        message = result.stderr.decode("utf-8", "replace").strip()
        raise RuntimeError("生成自签证书失败：%s" % message)
    os.chmod(key_path, 0o600)
    os.chmod(cert_path, 0o644)


def _write_json(path: str, payload: dict) -> None:
    """原子写入 JSON，权限 0600（配置里有 adminToken）。"""
    temporary = path + ".tmp"
    with open(temporary, "w", encoding="utf-8") as handle:
        json.dump(payload, handle, ensure_ascii=False, indent=2)
        handle.write("\n")
    os.chmod(temporary, 0o600)
    os.replace(temporary, path)


def run(args: Any) -> int:
    """执行初始化；返回进程退出码。"""
    install_dir = os.path.abspath(args.dir)
    data_dir = os.path.abspath(args.data_dir or os.path.join(install_dir, "data"))
    config_path = os.path.join(install_dir, "relay.json")
    cert_path = os.path.join(install_dir, "relay.crt")
    key_path = os.path.join(install_dir, "relay.key")
    domain = (args.domain or "relay.local").strip() or "relay.local"
    control_port = _listen_port(getattr(args, "listen_control", ""), 443)
    tunnel_port = _listen_port(getattr(args, "listen_tunnel", ""), 8443)
    admin_port = _listen_port(getattr(args, "listen_admin", ""), 9443)

    os.makedirs(install_dir, exist_ok=True)
    os.makedirs(data_dir, exist_ok=True)

    if os.path.exists(config_path) and not args.force:
        print("配置已存在，跳过生成：%s（如需覆盖加 --force）" % config_path)
        # 配置在但证书被删时，仍补生成默认证书，避免后续 fingerprint 失败
        current = Config.load(config_path)
        cert_target = current.tls.cert or cert_path
        key_target = current.tls.key or key_path
        if not (os.path.exists(cert_target) and os.path.exists(key_target)):
            _generate_certificate(cert_target, key_target, domain)
            print("已补生成自签证书：%s" % cert_target)
    else:
        if args.force or not (os.path.exists(cert_path) and os.path.exists(key_path)):
            _generate_certificate(cert_path, key_path, domain)
        payload = {
            "relayId": _default_relay_id(),
            "listen": {
                "control": args.listen_control,
                "tunnel": args.listen_tunnel,
                "admin": args.listen_admin,
            },
            "tls": {
                "enabled": True,
                "cert": cert_path,
                "key": key_path,
                "minVersion": "tls1.2",
            },
            "adminToken": secrets.token_urlsafe(32),
            "dataDir": data_dir,
            # 对外地址跟随控制面端口生成，自定义端口时加入串不会仍指向 443
            "publicUrl": "%s:%d" % (domain, control_port),
            "limits": Limits().to_dict(),
        }
        _write_json(config_path, payload)
        print("已生成配置：%s" % config_path)
        print("已生成自签证书：%s" % cert_path)

    config = Config.load(config_path)
    fingerprint = config.certificate_fingerprint()
    # 组织密钥随首次安装一起生成：主控与施压机开箱即可用，无需手工再生成
    try:
        from .ops import ensure_org_key, org_key_path as resolve_org_key_path

        key_path = resolve_org_key_path(install_dir)
        ensure_org_key(install_dir)
        org_key_note = key_path
    except Exception as exc:  # noqa: BLE001 - 组织密钥失败不阻塞安装，但必须提示
        print("警告：组织密钥生成失败：%s" % exc, file=sys.stderr)
        org_key_note = "（未生成）"
    print("")
    print("relay 初始化完成")
    print("  relayId：%s" % config.relay_id)
    print("  配置：%s" % config_path)
    print("  数据：%s" % data_dir)
    print("  证书：%s" % cert_path)
    print("  指纹：%s" % fingerprint)
    print("  组织密钥：%s" % org_key_note)
    print("")
    print("下一步：")
    print("  1. 开放 %d/tcp、%d/tcp；%d 只从管理网访问" % (control_port, tunnel_port, admin_port))
    print("  2. 启动：systemctl enable --now astroman-relay")
    print("  3. 执行 `relay-ctl info` 查看面板地址、令牌与加入串")
    return 0


def cli_main(args: Any) -> int:
    """CLI 入口：捕获异常并返回退出码。"""
    try:
        return run(args)
    except Exception as exc:  # noqa: BLE001 - CLI 需要把原因交给用户
        print("初始化失败: %s" % exc, file=sys.stderr)
        return 2
