"""共享协议向量：保证 Python relay 与 Rust 客户端对字段名 / 错误码的理解一致。

向量文件在仓库根目录 `protocol/vectors/control.json`，两侧测试都读取同一份，
任何一侧改了字段名或错误码而没同步，CI 会直接失败（对应设计文档 §11.4）。
"""

import json
import unittest
from pathlib import Path

from relay import protocol

VECTOR_PATH = Path(__file__).resolve().parents[2] / "protocol" / "vectors" / "control.json"


class ProtocolVectorTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.vectors = json.loads(VECTOR_PATH.read_text(encoding="utf-8"))

    def test_every_message_has_required_fields(self):
        self.assertTrue(self.vectors["control"], "向量文件不能为空")
        for item in self.vectors["control"]:
            with self.subTest(name=item["name"]):
                message = item["message"]
                self.assertIn("type", message, f"{item['name']} 缺少 type")
                for key in item["required"]:
                    self.assertIn(key, message, f"{item['name']} 缺少字段 {key}")
                # 控制面固定一行一条 JSON，必须能序列化回去
                self.assertIsInstance(json.dumps(message, ensure_ascii=False), str)

    def test_error_codes_match_protocol_module(self):
        declared = {
            value
            for name, value in vars(protocol).items()
            if name.startswith("CODE_") and isinstance(value, str)
        }
        vector_codes = {item["code"] for item in self.vectors["errors"]}
        self.assertEqual(declared, vector_codes, "错误码与 relay/protocol.py 不一致")
        for item in self.vectors["errors"]:
            with self.subTest(code=item["code"]):
                self.assertIsInstance(item["retryable"], bool)

    def test_tunnel_handshake_lines(self):
        handshake = self.vectors["tunnelHandshake"]
        self.assertEqual(handshake["protocol"], "ASTROMAN-RELAY/1")
        for sample in handshake["samples"]:
            lines = [
                handshake["protocol"],
                f"role: {sample['role']}",
                f"tunnel: {sample['tunnelId']}",
                f"ticket: {sample['ticket']}",
            ]
            raw = "\r\n".join(lines) + "\r\n"
            parsed = {}
            for line in raw.split("\r\n"):
                if ":" in line:
                    key, value = line.split(":", 1)
                    parsed[key.strip()] = value.strip()
            with self.subTest(role=sample["role"]):
                self.assertEqual(parsed.get("role"), sample["role"])
                self.assertEqual(parsed.get("tunnel"), sample["tunnelId"])
                self.assertEqual(parsed.get("ticket"), sample["ticket"])


if __name__ == "__main__":
    unittest.main()
