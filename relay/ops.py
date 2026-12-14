"""运维辅助：生成组织密钥、打印上手信息、签发加入串。

供 `python3 -m relay --info` / `--issue-join` 与 `deploy/relay-ctl.sh info|join` 使用，
只依赖标准库，不启动监听端口。

组织密钥只存在于 `org.key`（0600），不入库也不写日志；relay 本身不保存明文，
org_id 由组织密钥通过 HMAC 派生，因此可以在主控尚未注册时预置组织并签发登记票据。
"""

import json
import os
import secrets
import sys
import time
from typing import Any, Dict, List, Optional
from urllib.parse import quote

from . import auth
from .config import Config
from .store import Store

ORG_KEY_FILE = "org.key"
DEFAULT_TUNNEL_PORT = 8443


def org_key_path(install_dir: str) -> str:
    """组织密钥文件路径：与 relay.json 同目录。"""
    return os.path.join(os.path.abspath(install_dir), ORG_KEY_FILE)


def read_org_key(install_dir: str) -> Optional[str]:
    """读取组织密钥；不存在或为空时返回 None。"""
    path = org_key_path(install_dir)
    if not os.path.isfile(path):
        return None
    try:
        with open(path, encoding="utf-8") as handle:
            text = handle.read().strip()
    except OSError:
        return None
    return text or None


def ensure_org_key(install_dir: str, force: bool = False) -> str:
    """读取组织密钥；缺失时生成 32 字节随机值（十六进制 64 位）并以 0600 落盘。"""
    existing = read_org_key(install_dir)
    if existing and not force:
        return existing
    key = secrets.token_hex(32)
    path = org_key_path(install_dir)
    os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    temporary = path + ".tmp"
    with open(temporary, "w", encoding="utf-8") as handle:
        handle.write(key + "\n")
    os.chmod(temporary, 0o600)
    os.replace(temporary, path)
    return key


def public_url(config_path: str) -> str:
    """配置里记录的对外地址（host:port）；旧配置没有该字段时返回空串。"""
    try:
        with open(config_path, encoding="utf-8") as handle:
            raw = json.load(handle)
    except (OSError, ValueError):
        return ""
    return str(raw.get("publicUrl") or "").strip()


def _admin_display(config: Config, public_addr: str = "") -> Dict[str, Any]:
    """面板访问方式：回环走 SSH 隧道 + HTTP，非回环强制 HTTPS。"""
    host, port = _split_addr(config.admin_addr)
    loopback = host in ("127.0.0.1", "localhost", "::1", "")
    # 监听 0.0.0.0 时给用户一个可点击的地址：优先用对外地址里的主机名
    display_host = host
    if host in ("0.0.0.0", "::", ""):
        public_host = public_addr.rsplit(":", 1)[0] if public_addr else ""
        display_host = public_host or "127.0.0.1"
    scheme = "http" if loopback or not config.tls.enabled else "https"
    if loopback:
        url = "%s://127.0.0.1:%d/" % (scheme, port)
        hint = "ssh -N -L %d:127.0.0.1:%d <user>@<relay-host> 然后在浏览器打开 %s" % (
            port,
            port,
            url,
        )
    else:
        url = "%s://%s:%d/" % (scheme, display_host, port)
        hint = "直接在浏览器打开 %s（自签证书需手动信任）" % url
    return {"listen": config.admin_addr, "scheme": scheme, "url": url, "hint": hint}


def _split_addr(addr: str, fallback: int = 9443) -> Any:
    text = (addr or "").strip()
    if text.startswith("["):
        end = text.find("]")
        if end > 0:
            return text[1:end], int(text[end + 1 :].lstrip(":") or fallback)
    if ":" in text:
        host, _, port = text.rpartition(":")
        try:
            return host, int(port)
        except ValueError:
            return text, fallback
    return text, fallback


def default_tunnel_port(config_path: str) -> int:
    """配置里的隧道端口；配置缺失时退回 8443。

    ``handoff`` / ``join`` 不显式传 ``--tunnel-port`` 时用它，避免自定义端口后
    加入串仍写死 8443。
    """
    try:
        return _split_addr(Config.load(config_path).tunnel_addr, DEFAULT_TUNNEL_PORT)[1]
    except Exception:  # noqa: BLE001 - 配置损坏时交给上层报错，这里只提供默认值
        return DEFAULT_TUNNEL_PORT



def collect_info(config_path: str, show_token: bool = False) -> Dict[str, Any]:
    """汇总上手所需信息；show_token=False 时只返回令牌掩码。"""
    config = Config.load(config_path)
    install_dir = os.path.dirname(os.path.abspath(config_path))
    public = public_url(config_path)
    org_key = read_org_key(install_dir)
    org_id = auth.org_id_from_key(org_key) if org_key else None
    if org_key and not show_token:
        org_key_display = org_key[:4] + "…" + org_key[-4:] if len(org_key) > 8 else "…"
    else:
        org_key_display = org_key
    try:
        fingerprint = config.certificate_fingerprint() if config.tls.enabled else ""
    except Exception:  # noqa: BLE001 - 证书损坏时仍要给出其它信息
        fingerprint = ""
    token = ""
    try:
        with open(config_path, encoding="utf-8") as handle:
            token = str(json.load(handle).get("adminToken") or "")
    except (OSError, ValueError):
        token = ""
    if token and not show_token:
        masked = token[:4] + "…" + token[-4:] if len(token) > 8 else "…"
    else:
        masked = token
    token_expires_at = config.admin_token_expires_at
    token_expired = bool(token_expires_at) and int(token_expires_at) <= int(time.time() * 1000)
    return {
        "relayId": config.relay_id,
        "configPath": os.path.abspath(config_path),
        "dataDir": config.data_dir,
        "publicUrl": public,
        "control": config.control_addr,
        "tunnel": config.tunnel_addr,
        "admin": _admin_display(config, public),
        "adminToken": masked,
        "adminTokenSet": bool(token),
        "adminTokenShown": bool(show_token),
        "adminTokenExpiresAt": token_expires_at,
        "adminTokenExpired": token_expired,
        "adminTotpEnabled": bool(config.admin_totp_secret),
        "adminSessionTtlHours": config.admin_session_ttl_sec // 3600,
        "fingerprint": fingerprint,
        "orgId": org_id,
        "orgKey": org_key_display,
        "orgKeySet": bool(org_key),
        "orgKeyShown": bool(org_key) and bool(show_token),
        "orgKeyPath": org_key_path(install_dir),
    }


def print_info(info: Dict[str, Any]) -> None:
    print("")
    print("== AstroMan relay 上手信息 ==")
    print("  relayId    ：%s" % info["relayId"])
    print("  配置       ：%s" % info["configPath"])
    print("  数据目录   ：%s" % info["dataDir"])
    if info.get("publicUrl"):
        print("  对外地址   ：%s" % info["publicUrl"])
    print("  监听       ：控制 %s / 隧道 %s" % (info["control"], info["tunnel"]))
    print("  运维面板   ：%s" % info["admin"]["listen"])
    print("  面板访问   ：%s" % info["admin"]["hint"])
    if info["adminTokenSet"]:
        suffix = "" if info.get("adminTokenShown") else "（--show-token 显示明文）"
        print("  面板令牌   ：%s%s" % (info["adminToken"], suffix))
    else:
        print("  面板令牌   ：未配置，请检查 relay.json")
    if info.get("adminTokenExpiresAt"):
        expired = "（已过期，请更新 adminToken）" if info.get("adminTokenExpired") else ""
        print(
            "  令牌有效期 ：%s%s"
            % (time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(int(info["adminTokenExpiresAt"]) / 1000)), expired)
        )
    else:
        print("  令牌有效期 ：长期有效（可配置 adminTokenExpiresAt 限制）")
    if info.get("adminTotpEnabled"):
        print("  二次因子   ：已启用（登录需认证器 App 的 6 位动态码）")
    else:
        print("  二次因子   ：未启用（sudo bash deploy/relay-ctl.sh 2fa 生成密钥）")
    print("  会话有效期 ：%d 小时" % int(info.get("adminSessionTtlHours") or 12))
    print("  证书指纹   ：%s" % (info["fingerprint"] or "（TLS 未启用）"))
    if info.get("orgKeySet"):
        print("  组织密钥   ：%s" % info["orgKey"])
        print("  组织 ID    ：%s" % info["orgId"])
        if not info.get("orgKeyShown"):
            print("  完整交付   ：sudo bash deploy/relay-ctl.sh handoff（含明文密钥与加入串）")
    else:
        print("  组织密钥   ：未生成，执行 `relay-ctl org-key` 生成")
    print("")


def issue_join(
    config_path: str,
    count: int = 1,
    ttl_hours: float = 24,
    max_uses: int = 1,
    url: Optional[str] = None,
    tunnel_port: Optional[int] = None,
    fingerprint: Optional[str] = None,
    org_key: Optional[str] = None,
) -> List[Dict[str, Any]]:
    """预置组织并签发登记票据，返回含加入串的列表（票据明文只出现这一次）。"""
    config = Config.load(config_path)
    if tunnel_port is None:
        # 未显式指定时跟随配置，避免自定义端口后加入串仍指向 8443
        tunnel_port = _split_addr(config.tunnel_addr, DEFAULT_TUNNEL_PORT)[1]
    install_dir = os.path.dirname(os.path.abspath(config_path))
    key_text = (org_key or read_org_key(install_dir) or "").strip()
    if not key_text:
        raise ValueError("未找到组织密钥：先执行 `relay-ctl org-key` 生成")
    key = auth.org_key_from_text(key_text)
    org_id, org_auth = auth.derive_org(key)
    # 预置组织：主控首次注册时会用同一 org_id 覆盖 salt/hash，不影响后续登录
    digest, salt = auth.hash_secret(org_auth)
    store = Store(config.data_dir)
    try:
        store.upsert_org(org_id, digest, salt, "provisioned")
        tickets = store.create_tickets(
            org_id=org_id,
            count=max(1, int(count)),
            ttl_sec=int(max(0.1, float(ttl_hours)) * 3600),
            max_uses=max(1, int(max_uses)),
        )
    finally:
        store.close()
    base = (url or public_url(config_path) or "").strip()
    if not base:
        raise ValueError("未配置对外地址：加 --url <host:port> 或在 relay.json 写 publicUrl")
    fp = (fingerprint if fingerprint is not None else (
        config.certificate_fingerprint() if config.tls.enabled else ""
    )) or ""
    results = []
    for ticket in tickets:
        parts = [
            "url=" + quote(base, safe=""),
            "org=" + quote(org_id, safe=""),
            "ticket=" + quote(ticket["ticket"], safe=""),
            "tunnel=%d" % int(tunnel_port),
        ]
        if fp:
            parts.append("fp=" + quote(fp, safe=""))
        results.append(
            {
                "ticketId": ticket["ticketId"],
                "ticket": ticket["ticket"],
                "expiresAt": ticket["expiresAt"],
                "join": "astroman://relay?" + "&".join(parts),
            }
        )
    return results


def run_info(args: Any) -> int:
    try:
        info = collect_info(args.config, show_token=bool(getattr(args, "show_token", False)))
    except Exception as exc:  # noqa: BLE001 - CLI 需要把原因交给用户
        print("读取上手信息失败: %s" % exc, file=sys.stderr)
        return 2
    if getattr(args, "json", False):
        print(json.dumps(info, ensure_ascii=False, indent=2))
    else:
        print_info(info)
    return 0


def run_issue_join(args: Any) -> int:
    key_text = getattr(args, "org_key", None)
    key_file = getattr(args, "org_key_file", None)
    if key_file:
        try:
            with open(key_file, encoding="utf-8") as handle:
                key_text = handle.read().strip()
        except OSError as exc:
            print("读取组织密钥文件失败: %s" % exc, file=sys.stderr)
            return 2
    try:
        tickets = issue_join(
            args.config,
            count=args.count,
            ttl_hours=args.ttl_hours,
            max_uses=args.max_uses,
            url=args.url,
            tunnel_port=args.tunnel_port,
            org_key=key_text,
        )
    except Exception as exc:  # noqa: BLE001
        print("签发加入串失败: %s" % exc, file=sys.stderr)
        return 2
    if getattr(args, "json", False):
        print(json.dumps({"tickets": tickets}, ensure_ascii=False, indent=2))
        return 0
    print("")
    print("加入串（复制整行，粘贴到施压机「分布式压测 → 公网接入 → 加入串」）：")
    print("")
    for index, item in enumerate(tickets, 1):
        if len(tickets) > 1:
            print("加入串 #%d：" % index)
        print("  " + item["join"])
        print("")
    print("提示：加入串含票据明文，只展示这一次；泄露后请在面板撤销对应票据。")
    return 0


def run_handoff(args: Any) -> int:
    """一次性输出主控 / 施压机 / 运维所需的全部参数，方便整段复制转发。"""
    tunnel_port = getattr(args, "tunnel_port", None)
    if tunnel_port is None:
        tunnel_port = default_tunnel_port(args.config)
    try:
        info = collect_info(args.config, show_token=True)
        url = args.url or info.get("publicUrl") or None
        tickets = issue_join(
            args.config,
            count=max(1, int(args.count)),
            ttl_hours=float(args.ttl_hours),
            max_uses=int(args.max_uses),
            url=url,
            tunnel_port=int(tunnel_port),
        )
    except Exception as exc:  # noqa: BLE001
        print("生成交付信息失败: %s" % exc, file=sys.stderr)
        return 2
    if getattr(args, "json", False):
        print(
            json.dumps(
                {"info": info, "tickets": tickets},
                ensure_ascii=False,
                indent=2,
            )
        )
        return 0
    line = "=" * 62
    print("")
    print(line)
    print(" AstroMan relay 交付信息（整段复制给主控 / 施压机）")
    print(line)
    print("中转地址   : %s" % (info.get("publicUrl") or url or "（未配置）"))
    print("组织密钥   : %s" % (info.get("orgKey") or "（未生成）"))
    print("组织 ID    : %s" % (info.get("orgId") or "—"))
    print("证书指纹   : %s" % (info.get("fingerprint") or "（TLS 未启用）"))
    print("隧道端口   : %d" % int(tunnel_port))
    print("面板地址   : %s" % info["admin"]["url"])
    print("面板令牌   : %s" % info["adminToken"])
    print("面板二次因子: %s" % ("已启用（登录另需 6 位动态码）" if info.get("adminTotpEnabled") else "未启用"))
    print("面板访问   : %s" % info["admin"]["hint"])
    print("")
    for index, item in enumerate(tickets, 1):
        label = "施压机加入串" if len(tickets) == 1 else "施压机加入串 #%d" % index
        print("%s:" % label)
        print("  %s" % item["join"])
    print(line)
    print("以上包含组织密钥、面板令牌与一次性票据，请只通过可信渠道转发。")
    print(line)
    return 0
