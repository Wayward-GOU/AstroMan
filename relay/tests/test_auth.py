"""auth 模块单测：派生、口令哈希、token 与常量时间比较。"""

import unittest

from relay import auth


class DeriveOrgTest(unittest.TestCase):
    def setUp(self):
        self.org_key = bytes(range(32))

    def test_derive_is_deterministic(self):
        first = auth.derive_org(self.org_key)
        second = auth.derive_org(self.org_key)
        self.assertEqual(first, second)

    def test_org_id_shape(self):
        org_id, org_auth = auth.derive_org(self.org_key)
        self.assertEqual(len(org_id), 32)
        int(org_id, 16)  # 必须是合法十六进制
        self.assertEqual(len(org_auth), 32)
        # 域分隔：org_id 不应是 org_auth 的简单前缀
        self.assertNotEqual(org_id, org_auth[:16].hex())

    def test_different_keys_differ(self):
        other = bytes(range(1, 33))
        self.assertNotEqual(auth.derive_org(self.org_key)[0], auth.derive_org(other)[0])

    def test_empty_key_rejected(self):
        with self.assertRaises(ValueError):
            auth.derive_org(b"")

    def test_org_id_from_hex_text(self):
        expected = auth.derive_org(self.org_key)[0]
        self.assertEqual(auth.org_id_from_key(self.org_key.hex()), expected)

    def test_org_id_from_base32_text(self):
        import base64

        expected = auth.derive_org(self.org_key)[0]
        text = base64.b32encode(self.org_key).decode("ascii")
        self.assertEqual(auth.org_id_from_key(text), expected)

    def test_org_id_from_empty_text_rejected(self):
        with self.assertRaises(ValueError):
            auth.org_id_from_key("   ")


class HashSecretTest(unittest.TestCase):
    def test_verify_ok(self):
        secret = b"org-auth-value"
        digest, salt = auth.hash_secret(secret)
        self.assertEqual(len(salt), auth.SALT_BYTES)
        self.assertTrue(auth.verify_secret(secret, digest, salt))

    def test_verify_wrong_secret(self):
        digest, salt = auth.hash_secret(b"right")
        self.assertFalse(auth.verify_secret(b"wrong", digest, salt))

    def test_salt_is_random(self):
        first = auth.hash_secret(b"same")[1]
        second = auth.hash_secret(b"same")[1]
        self.assertNotEqual(first, second)

    def test_hash_secret_requires_bytes(self):
        with self.assertRaises(ValueError):
            auth.hash_secret("not-bytes")  # type: ignore[arg-type]


class TokenTest(unittest.TestCase):
    def test_new_token_is_urlsafe_and_unique(self):
        tokens = {auth.new_token(32) for _ in range(32)}
        self.assertEqual(len(tokens), 32)
        for token in tokens:
            self.assertNotIn("+", token)
            self.assertNotIn("/", token)
            self.assertNotIn("=", token)
            self.assertGreaterEqual(len(token), 40)

    def test_token_hash_is_sha256(self):
        token = "abc"
        self.assertEqual(auth.token_hash(token), auth.token_hash("abc"))
        self.assertEqual(len(auth.token_hash(token)), 32)
        self.assertNotEqual(auth.token_hash(token), auth.token_hash("abc "))

    def test_sha256_hex(self):
        self.assertEqual(len(auth.sha256_hex(b"x")), 64)
        self.assertEqual(auth.sha256_hex(b""), auth.sha256_hex(b""))

    def test_constant_time_eq(self):
        self.assertTrue(auth.constant_time_eq(b"same", b"same"))
        self.assertFalse(auth.constant_time_eq(b"same", b"diff"))
        self.assertTrue(auth.constant_time_eq("str", "str"))


class ParseSecretTextTest(unittest.TestCase):
    def test_hex(self):
        self.assertEqual(auth.parse_secret_text("0a0b0c"), b"\x0a\x0b\x0c")

    def test_base64(self):
        import base64

        raw = bytes([0xFB, 0xEF, 0xFF, 0x10])
        text = base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")
        self.assertEqual(auth.parse_secret_text(text), raw)

    def test_invalid(self):
        with self.assertRaises(ValueError):
            auth.parse_secret_text("")
        with self.assertRaises(ValueError):
            auth.parse_secret_text("!!!")


if __name__ == "__main__":
    unittest.main()
