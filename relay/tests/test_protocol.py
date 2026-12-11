"""protocol 模块单测：NDJSON 编解码、上限、限速与幂等缓存。"""

import asyncio
import json
import unittest

from relay import protocol


class FakeWriter:
    """最小 StreamWriter 替身。"""

    def __init__(self):
        self.chunks = []
        self.drain_count = 0

    def write(self, data):
        self.chunks.append(data)

    async def drain(self):
        self.drain_count += 1

    @property
    def data(self):
        return b"".join(self.chunks)


def make_reader(data=b"", limit=65536):
    reader = asyncio.StreamReader(limit=limit)
    if data:
        reader.feed_data(data)
    reader.feed_eof()
    return reader


class HelpersTest(unittest.TestCase):
    def test_now_ms(self):
        value = protocol.now_ms()
        self.assertIsInstance(value, int)
        self.assertGreater(value, 1_600_000_000_000)

    def test_new_id_unique_and_prefixed(self):
        self.assertTrue(protocol.new_id("job").startswith("job-"))
        self.assertEqual(len({protocol.new_id("x") for _ in range(100)}), 100)

    def test_error_and_ok(self):
        err = protocol.error("r-1", "E_LIMIT", "超限", retryable=True)
        self.assertEqual(err["type"], "error")
        self.assertEqual(err["reqId"], "r-1")
        self.assertTrue(err["retryable"])
        self.assertNotIn("reqId", protocol.error(None, "E_AUTH", "x"))

        message = protocol.ok("r-2", "pong", {"ts": 1})
        self.assertEqual(message["type"], "pong")
        self.assertEqual(message["reqId"], "r-2")
        self.assertEqual(message["ts"], 1)

    def test_encode_message_is_single_line(self):
        data = protocol.encode_message({"type": "ping", "text": "多行\n文本"})
        self.assertTrue(data.endswith(b"\n"))
        self.assertEqual(data.count(b"\n"), 1)
        self.assertIn("多行", data.decode("utf-8"))


class ReadWriteTest(unittest.IsolatedAsyncioTestCase):
    async def test_roundtrip(self):
        writer = FakeWriter()
        await protocol.write_message(writer, {"type": "ping", "reqId": "r-1", "n": 1})
        self.assertEqual(writer.drain_count, 1)
        message = await protocol.read_message(make_reader(writer.data))
        self.assertEqual(message, {"type": "ping", "reqId": "r-1", "n": 1})

    async def test_eof_returns_none(self):
        self.assertIsNone(await protocol.read_message(make_reader(b"")))

    async def test_skip_blank_lines(self):
        reader = make_reader(b"\n\n" + json.dumps({"type": "ping"}).encode() + b"\n")
        message = await protocol.read_message(reader)
        self.assertEqual(message, {"type": "ping"})

    async def test_invalid_json(self):
        with self.assertRaises(protocol.ProtocolError) as ctx:
            await protocol.read_message(make_reader(b"{not-json}\n"))
        self.assertEqual(ctx.exception.code, protocol.CODE_PROTOCOL)

    async def test_non_object(self):
        with self.assertRaises(protocol.ProtocolError):
            await protocol.read_message(make_reader(b"[1,2,3]\n"))

    async def test_invalid_utf8(self):
        with self.assertRaises(protocol.ProtocolError):
            await protocol.read_message(make_reader(b"\xff\xfe\n"))

    async def test_line_over_max_bytes(self):
        payload = json.dumps({"type": "ping", "pad": "x" * 100}).encode() + b"\n"
        with self.assertRaises(protocol.ProtocolError) as ctx:
            await protocol.read_message(make_reader(payload), max_bytes=16)
        self.assertEqual(ctx.exception.code, protocol.CODE_PROTOCOL)

    async def test_line_over_reader_limit(self):
        # 读缓冲上限比实际行还小：readuntil 抛 LimitOverrunError
        payload = b"x" * 128
        with self.assertRaises(protocol.ProtocolError):
            await protocol.read_message(make_reader(payload, limit=16))

    async def test_write_message_rejects_non_object(self):
        with self.assertRaises(protocol.ProtocolError):
            await protocol.write_message(FakeWriter(), ["not", "a", "dict"])  # type: ignore[arg-type]


class RateLimiterTest(unittest.TestCase):
    def test_bucket_allows_burst_then_blocks(self):
        limiter = protocol.RateLimiter(5)
        allowed = [limiter.allow(now=100.0) for _ in range(5)]
        self.assertEqual(allowed, [True] * 5)
        self.assertFalse(limiter.allow(now=100.0))
        # 200ms 后补充 1 个令牌
        self.assertTrue(limiter.allow(now=100.2))
        self.assertFalse(limiter.allow(now=100.2))


class RequestCacheTest(unittest.TestCase):
    def test_put_get(self):
        cache = protocol.RequestCache()
        cache.put("r-1", {"type": "pong"})
        self.assertEqual(cache.get("r-1"), {"type": "pong"})
        self.assertIsNone(cache.get("r-2"))
        self.assertIsNone(cache.get(""))

    def test_ttl_expiry(self):
        cache = protocol.RequestCache(ttl_sec=0.0)
        cache.put("r-1", {"type": "pong"})
        self.assertIsNone(cache.get("r-1"))

    def test_eviction(self):
        cache = protocol.RequestCache(max_entries=4)
        for index in range(8):
            cache.put("r-%d" % index, {"type": "pong", "i": index})
        self.assertLessEqual(len(cache), 4)


if __name__ == "__main__":
    unittest.main()
