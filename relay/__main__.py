"""relay 进程入口。

用法：
  python3 -m relay --config relay.json      # 启动（默认读当前目录 relay.json）
  python3 -m relay --check                  # 只校验配置、证书与数据目录，不监听
  python3 -m relay --print-fingerprint      # 打印证书指纹（口径：证书 DER 的 SHA-256）

tunnel / admin / metrics / audit 由其他模块实现，这里做延迟导入与接线；
缺少这些模块时 relay 仍可启动（对应功能降级）。
"""

import argparse
import asyncio
import logging
import signal
import sys

from .config import Config
from .registry import DeviceRegistry, InviteManager, JobManager
from .server import RelayServer
from .store import Store

DEFAULT_CONFIG_PATH = "relay.json"

logger = logging.getLogger("relay")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="python3 -m relay", description="AstroMan 分布式压测 relay（Python 标准库实现）"
    )
    parser.add_argument(
        "--config", default=DEFAULT_CONFIG_PATH, help="配置文件路径（默认 %s）" % DEFAULT_CONFIG_PATH
    )
    parser.add_argument("--check", action="store_true", help="只校验配置与证书，不监听端口")
    parser.add_argument(
        "--init",
        action="store_true",
        help="生成 relay.json 与自签证书后退出（一键初始化）",
    )
    parser.add_argument("--dir", default=".", help="--init 的安装目录（默认当前目录）")
    parser.add_argument(
        "--data-dir", default=None, help="--init 的数据目录（默认 <dir>/data）"
    )
    parser.add_argument(
        "--domain", default="relay.local", help="--init 的证书域名或 IP（SAN 自动识别）"
    )
    parser.add_argument(
        "--force", action="store_true", help="--init 覆盖已有配置与证书"
    )
    parser.add_argument(
        "--listen-control", default="0.0.0.0:443", help="--init 的控制面监听地址"
    )
    parser.add_argument(
        "--listen-tunnel", default="0.0.0.0:8443", help="--init 的隧道监听地址"
    )
    parser.add_argument(
        "--listen-admin", default="127.0.0.1:9443", help="--init 的运维面板监听地址"
    )
    parser.add_argument(
        "--print-fingerprint",
        action="store_true",
        dest="print_fingerprint",
        help="打印证书指纹（SHA-256(证书 DER)）",
    )
    parser.add_argument(
        "--info",
        action="store_true",
        help="打印上手信息：面板地址/令牌/指纹/组织密钥/组织 ID",
    )
    parser.add_argument(
        "--show-token",
        action="store_true",
        dest="show_token",
        help="与 --info 搭配，显示面板令牌明文",
    )
    parser.add_argument("--json", action="store_true", help="以 JSON 输出（配合 --info / --issue-join）")
    parser.add_argument(
        "--issue-join",
        action="store_true",
        dest="issue_join",
        help="预置组织并签发登记票据，打印 astroman:// 加入串",
    )
    parser.add_argument(
        "--handoff",
        action="store_true",
        help="一次性输出中转地址、组织密钥、指纹、面板令牌与加入串（整段可复制）",
    )
    parser.add_argument("--count", type=int, default=1, help="--issue-join 签发的票据数量")
    parser.add_argument(
        "--ttl-hours", type=float, default=24, dest="ttl_hours", help="--issue-join 票据有效期（小时）"
    )
    parser.add_argument(
        "--max-uses", type=int, default=1, dest="max_uses", help="--issue-join 每张票据可用次数"
    )
    parser.add_argument("--url", default=None, help="--issue-join 的对外地址（host:port）")
    parser.add_argument(
        "--tunnel-port",
        type=int,
        default=None,
        dest="tunnel_port",
        help="--issue-join 的隧道端口（默认读取 relay.json 的 listen.tunnel）",
    )
    parser.add_argument("--org-key", default=None, dest="org_key", help="--issue-join 使用的组织密钥文本")
    parser.add_argument(
        "--org-key-file", default=None, dest="org_key_file", help="--issue-join 从文件读取组织密钥"
    )
    parser.add_argument(
        "--gen-2fa",
        action="store_true",
        dest="gen_2fa",
        help="生成面板二次因子密钥并打印 otpauth:// 链接（写入 relay.json 的 adminTotpSecret）",
    )
    parser.add_argument(
        "--account",
        default="",
        help="--gen-2fa 的账号名（默认取 relayId）",
    )
    parser.add_argument("--log-level", default="INFO", help="日志级别（DEBUG/INFO/WARNING/ERROR）")
    return parser


def load_config(path: str) -> Config:
    """加载配置；失败时打印明确原因并以退出码 2 结束。"""
    try:
        return Config.load(path)
    except (FileNotFoundError, ValueError) as exc:
        print("错误: %s" % exc, file=sys.stderr)
        raise SystemExit(2)


def run_gen_2fa(args) -> int:
    """生成面板二次因子密钥，打印密钥与 otpauth 链接（不自动改配置）。"""
    from . import totp

    account = str(getattr(args, "account", "") or "").strip()
    if not account:
        try:
            account = Config.load(args.config).relay_id
        except Exception:  # noqa: BLE001 - 配置不存在时仍允许生成密钥
            account = "admin"
    secret = totp.generate_secret()
    print("")
    print("== 面板二次因子（TOTP）==")
    print("  密钥     ：%s" % secret)
    print("  otpauth  ：%s" % totp.provisioning_uri(secret, account))
    print("")
    print("下一步：")
    print("  1. 把密钥写入 %s 的 adminTotpSecret 字段；" % args.config)
    print("  2. 重启 relay（sudo bash deploy/relay-ctl.sh restart）；")
    print("  3. 面板登录时输入认证器 App 的 6 位动态码。")
    print("  提示：密钥等同第二把钥匙，请与 adminToken 分开保管；丢失时删除该字段并重启即可恢复单因子。")
    print("")
    return 0


def _optional_module(name: str):
    """延迟导入可选模块；缺失或导入失败时降级并告警。"""
    try:
        return __import__(name, fromlist=["*"])
    except Exception as exc:  # 模块尚未实现或有缺陷都不致命
        logger.warning("可选模块 %s 不可用，相关功能降级: %s", name, exc)
        return None


def _admin_tls(config: Config):
    """管理面板仅在非回环地址上强制 TLS；回环默认走 HTTP + SSH 隧道。"""
    if not config.tls.enabled:
        return None
    host = config.admin_addr.rsplit(":", 1)[0].strip().strip("[]")
    if host in ("127.0.0.1", "localhost", "::1"):
        return None
    try:
        return config.ssl_context()
    except Exception as exc:
        logger.warning("管理面板 TLS 初始化失败，回退 HTTP: %s", exc)
        return None


def build_components(config: Config):
    """组装 store / registry / invites / jobs / server 及可选组件。"""
    store = Store(config.data_dir)

    metrics = None
    metrics_mod = _optional_module("relay.metrics")
    if metrics_mod is not None and hasattr(metrics_mod, "Metrics"):
        metrics = metrics_mod.Metrics()

    audit = None
    audit_mod = _optional_module("relay.audit")
    if audit_mod is not None and hasattr(audit_mod, "AuditLog"):
        audit = audit_mod.AuditLog(store)

    tunnel = None
    tunnel_mod = _optional_module("relay.tunnel")
    if tunnel_mod is not None and hasattr(tunnel_mod, "TunnelManager"):
        tunnel = tunnel_mod.TunnelManager(
            pair_timeout_sec=config.limits.tunnel_pair_timeout_sec,
            idle_timeout_sec=config.limits.tunnel_idle_timeout_sec,
            buffer_bytes=config.limits.tunnel_buffer_bytes,
            metrics=metrics,
            audit=audit,
        )

    registry = DeviceRegistry()
    jobs = JobManager(store, config.limits)
    invites = InviteManager(store, registry, metrics=metrics, audit=audit, limits=config.limits)
    server = RelayServer(
        config,
        store,
        registry,
        invites,
        jobs,
        tunnel_manager=tunnel,
        metrics=metrics,
        audit=audit,
    )

    admin_mod = _optional_module("relay.admin")
    if admin_mod is not None and hasattr(admin_mod, "AdminServer"):
        # 面板 provider 就是 RelayServer（只读接口 + 熔断接口）
        server.admin_server = admin_mod.AdminServer(
            config.admin_addr,
            config.admin_token,
            server,
            _admin_tls(config),
            token_expires_at=config.admin_token_expires_at,
            totp_secret=config.admin_totp_secret,
            session_ttl_sec=config.admin_session_ttl_sec,
            session_idle_sec=config.admin_session_idle_sec,
        )
    return store, server


async def _run(config: Config, server: RelayServer) -> None:
    """启动服务并等待退出信号。"""
    await server.start()
    ports = server.bound_ports()
    logger.info(
        "relay 已启动 relayId=%s ports=%s tls=%s dataDir=%s",
        config.relay_id,
        ports,
        config.tls.enabled,
        config.data_dir,
    )
    stop_event = asyncio.Event()
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        try:
            loop.add_signal_handler(sig, stop_event.set)
        except (NotImplementedError, RuntimeError):
            pass
    try:
        await stop_event.wait()
    finally:
        logger.info("relay 正在优雅退出")
        await server.stop()


def main(argv=None) -> int:
    args = build_parser().parse_args(argv)
    logging.basicConfig(
        level=getattr(logging, str(args.log_level).upper(), logging.INFO),
        format="%(asctime)s %(levelname)s %(name)s %(message)s",
    )
    if args.init:
        from .init import cli_main

        return cli_main(args)

    if args.gen_2fa:
        return run_gen_2fa(args)

    if args.info or args.issue_join or args.handoff:
        from . import ops

        if args.handoff:
            return ops.run_handoff(args)
        return ops.run_info(args) if args.info else ops.run_issue_join(args)

    config = load_config(args.config)

    if args.print_fingerprint:
        if not config.tls.enabled:
            print("TLS 未启用（tls.enabled=false），没有证书指纹可打印", file=sys.stderr)
            return 1
        try:
            config.print_fingerprint()
        except Exception as exc:
            print("打印指纹失败: %s" % exc, file=sys.stderr)
            return 2
        return 0

    try:
        config.validate()
    except Exception as exc:
        print("配置校验失败: %s" % exc, file=sys.stderr)
        return 2

    if args.check:
        try:
            store = Store(config.data_dir)
            store.close()
        except Exception as exc:
            print("数据目录不可用: %s" % exc, file=sys.stderr)
            return 2
        print("配置校验通过: %s" % config.describe())
        if config.tls.enabled:
            try:
                config.print_fingerprint()
            except Exception as exc:
                print("读取证书指纹失败: %s" % exc, file=sys.stderr)
                return 2
        return 0

    if config.tls.enabled:
        try:
            config.print_fingerprint()
        except Exception as exc:
            print("读取证书指纹失败: %s" % exc, file=sys.stderr)
            return 2

    store, server = build_components(config)
    try:
        asyncio.run(_run(config, server))
    except KeyboardInterrupt:
        return 0
    finally:
        store.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
