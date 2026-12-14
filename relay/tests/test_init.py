"""relay 一键初始化测试。"""

import argparse
import json
import os
import shutil
import tempfile
import unittest

from relay import init
from relay.config import Config


class InitTest(unittest.TestCase):
    def test_init_creates_config_and_cert(self):
        if not shutil.which("openssl"):
            self.skipTest("系统未安装 openssl")
        with tempfile.TemporaryDirectory() as temporary:
            args = argparse.Namespace(
                dir=temporary,
                data_dir=os.path.join(temporary, "data"),
                domain="relay.test",
                force=True,
                listen_control="127.0.0.1:0",
                listen_tunnel="127.0.0.1:0",
                listen_admin="127.0.0.1:0",
            )
            self.assertEqual(init.run(args), 0)
            config_path = os.path.join(temporary, "relay.json")
            cert_path = os.path.join(temporary, "relay.crt")
            key_path = os.path.join(temporary, "relay.key")
            self.assertTrue(os.path.isfile(config_path))
            self.assertTrue(os.path.isfile(cert_path))
            self.assertTrue(os.path.isfile(key_path))
            with open(config_path, encoding="utf-8") as handle:
                payload = json.load(handle)
            self.assertEqual(payload["tls"]["cert"], cert_path)
            self.assertTrue(payload["adminToken"])
            fingerprint = Config.load(config_path).certificate_fingerprint()
            self.assertEqual(fingerprint.count(":"), 31)

    def test_init_public_url_follows_control_port(self):
        if not shutil.which("openssl"):
            self.skipTest("系统未安装 openssl")
        with tempfile.TemporaryDirectory() as temporary:
            args = argparse.Namespace(
                dir=temporary,
                data_dir=os.path.join(temporary, "data"),
                domain="relay.test",
                force=True,
                listen_control="0.0.0.0:18443",
                listen_tunnel="0.0.0.0:18444",
                listen_admin="127.0.0.1:19443",
            )
            self.assertEqual(init.run(args), 0)
            with open(os.path.join(temporary, "relay.json"), encoding="utf-8") as handle:
                payload = json.load(handle)
            # 自定义控制面端口后，对外地址不能仍是 443
            self.assertEqual(payload["publicUrl"], "relay.test:18443")
            self.assertEqual(payload["listen"]["control"], "0.0.0.0:18443")
            self.assertEqual(payload["listen"]["tunnel"], "0.0.0.0:18444")
            self.assertEqual(payload["listen"]["admin"], "127.0.0.1:19443")

    def test_init_is_idempotent_without_force(self):
        if not shutil.which("openssl"):
            self.skipTest("系统未安装 openssl")
        with tempfile.TemporaryDirectory() as temporary:
            args = argparse.Namespace(
                dir=temporary,
                data_dir=os.path.join(temporary, "data"),
                domain="relay.test",
                force=True,
                listen_control="127.0.0.1:0",
                listen_tunnel="127.0.0.1:0",
                listen_admin="127.0.0.1:0",
            )
            self.assertEqual(init.run(args), 0)
            config_path = os.path.join(temporary, "relay.json")
            with open(config_path, encoding="utf-8") as handle:
                first = handle.read()
            args.force = False
            self.assertEqual(init.run(args), 0)
            with open(config_path, encoding="utf-8") as handle:
                second = handle.read()
            self.assertEqual(first, second)


if __name__ == "__main__":
    unittest.main()
