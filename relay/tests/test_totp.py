"""TOTP（RFC 6238）单元测试：标准向量、窗口容差、防重放与密钥校验。"""

from __future__ import annotations

import time
import unittest

from relay import totp

# RFC 6238 测试密钥 "12345678901234567890" 的 base32 编码
RFC_SECRET = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"


class TotpCodeTest(unittest.TestCase):
    def test_rfc6238_vectors_use_last_six_digits(self):
        """RFC 向量是 8 位码；6 位实现取同一动态截断值的后 6 位。"""
        vectors = [
            (59, "94287082"),
            (1111111109, "07081804"),
            (1111111111, "14050471"),
            (1234567890, "89005924"),
            (2000000000, "69279037"),
        ]
        for at, expected in vectors:
            self.assertEqual(totp.code_now(RFC_SECRET, at=at), expected[-6:], at)

    def test_verify_accepts_window_and_rejects_far_code(self):
        now = 1234567890
        current = totp.code_now(RFC_SECRET, at=now)
        self.assertEqual(totp.verify_code(RFC_SECRET, current, at=now), now // 30)
        # 前一个时间窗允许（客户端时钟略慢）
        previous = totp.code_now(RFC_SECRET, at=now - 30)
        self.assertIsNotNone(totp.verify_code(RFC_SECRET, previous, at=now))
        # 四个时间窗前的码超出容差
        stale = totp.code_now(RFC_SECRET, at=now - 120)
        self.assertIsNone(totp.verify_code(RFC_SECRET, stale, at=now))
        # 非数字 / 长度不对直接失败
        self.assertIsNone(totp.verify_code(RFC_SECRET, "abcdef", at=now))
        self.assertIsNone(totp.verify_code(RFC_SECRET, "12345", at=now))


class TotpSecretTest(unittest.TestCase):
    def test_normalize_accepts_spaces_hyphens_and_padding(self):
        spaced = "gezd gnbv-gy3t qojq gezd gnbv gy3t qojq===="
        self.assertEqual(totp.normalize_secret(spaced), RFC_SECRET)

    def test_short_or_invalid_secret_rejected(self):
        with self.assertRaises(ValueError):
            totp.normalize_secret("abcd")
        with self.assertRaises(ValueError):
            totp.normalize_secret("!!!not-base32!!!")

    def test_generated_secret_is_usable(self):
        secret = totp.generate_secret()
        self.assertEqual(len(secret), 32)
        code = totp.code_now(secret)
        self.assertEqual(len(code), 6)
        self.assertTrue(code.isdigit())

    def test_provisioning_uri_contains_secret_and_issuer(self):
        uri = totp.provisioning_uri(RFC_SECRET, "relay-01")
        self.assertTrue(uri.startswith("otpauth://totp/"))
        self.assertIn("secret=" + RFC_SECRET, uri)
        self.assertIn("issuer=AstroMan%20Relay", uri)
        self.assertIn("period=30", uri)


class TotpReplayTest(unittest.TestCase):
    def test_same_step_is_accepted_once(self):
        verifier = totp.TotpVerifier(RFC_SECRET)
        now = time.time()
        code = totp.code_now(RFC_SECRET, at=now)
        self.assertTrue(verifier.verify(code, at=now))
        self.assertFalse(verifier.verify(code, at=now))

    def test_older_step_code_is_rejected_after_newer(self):
        verifier = totp.TotpVerifier(RFC_SECRET)
        now = time.time()
        newer = totp.code_now(RFC_SECRET, at=now)
        older = totp.code_now(RFC_SECRET, at=now - 30)
        self.assertTrue(verifier.verify(newer, at=now))
        self.assertFalse(verifier.verify(older, at=now))


if __name__ == "__main__":
    unittest.main()
