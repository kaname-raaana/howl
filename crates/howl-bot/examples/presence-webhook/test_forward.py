# Runs forward.py on sample event lines against a webhook on 127.0.0.1 and
# checks what it POSTs. Run: python3 test_forward.py
import base64
import hashlib
import hmac
import http.server
import json
import os
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import urllib.parse

HERE = os.path.dirname(os.path.abspath(__file__))
ME = "9f" * 32
ANN, BOB, CAT, DAN, EVE = ("%02x" % n * 32 for n in range(1, 6))
NAMES = {ANN: "阿青", BOB: "小明", CAT: "老陈", DAN: "小林", EVE: "阿岚"}
HELLO = {
    "t": "hello",
    "api": 1,
    "me": {"id": ME, "name": "动态播报"},
    "scopes": ["presence.read"],
    "gates": [],
    "server": {"name": "开黑群", "channels": [{"id": 1, "name": "大厅"}, {"id": 2, "name": "游戏"}]},
    "users": [{"id": ANN, "name": "阿青", "channel": 1, "bot": False, "voice": False}],
}


def joined(id, channel=1, voice=False, at=1000):
    user = {"id": id, "name": NAMES[id], "channel": channel, "bot": False, "voice": voice}
    return {"t": "joined", "user": user, "at": at}


def left(id, channel=1, at=1000):
    return {"t": "left", "id": id, "channel": channel, "at": at}


def voice(id, on, channel=1, at=1000):
    return {"t": "voice", "id": id, "channel": channel, "on": on, "at": at}


def moved(id, channel, came_from, at=1000):
    return {"t": "moved", "id": id, "channel": channel, "from": came_from, "at": at}


class Webhook:
    """A webhook on 127.0.0.1 that keeps each body it gets. `answer` picks
    the reply to each request by its number, a status or a status and a
    body, and may wait first."""

    def __init__(self, answer=lambda n: 204):
        self.bodies = queue.Queue()
        # The path and headers of each request, in step with `bodies`.
        self.requests = queue.Queue()
        self.count = 0
        hook = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                size = int(self.headers["Content-Length"])
                body = json.loads(self.rfile.read(size).decode("utf-8"))
                hook.count += 1
                hook.requests.put((self.path, dict(self.headers)))
                hook.bodies.put(body)
                reply = answer(hook.count)
                status, data = reply if isinstance(reply, tuple) else (reply, b"")
                self.send_response(status)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def log_message(self, *args):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.url = "http://127.0.0.1:%d/hook" % self.server.server_address[1]

    def next(self, within=3):
        return self.bodies.get(timeout=within)

    def none(self, within):
        try:
            body = self.bodies.get(timeout=within)
        except queue.Empty:
            return
        raise AssertionError("an extra POST: %s" % body)

    def close(self):
        self.server.shutdown()
        self.server.server_close()


class Plugin:
    """forward.py in a folder of its own with `config`."""

    def __init__(self, config):
        self.dir = tempfile.mkdtemp()
        shutil.copy(os.path.join(HERE, "forward.py"), self.dir)
        with open(os.path.join(self.dir, "config.json"), "w", encoding="utf-8") as f:
            json.dump(config, f)
        self.process = subprocess.Popen(
            [sys.executable, "forward.py"],
            cwd=self.dir,
            stdin=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )

    def send(self, *events):
        for event in events:
            self.process.stdin.write(json.dumps(event, ensure_ascii=False).encode() + b"\n")
        self.process.stdin.flush()

    def end(self):
        """Closes stdin and returns the log."""
        self.process.stdin.close()
        log = self.process.stderr.read().decode()
        self.process.stderr.close()
        self.process.wait(timeout=10)
        shutil.rmtree(self.dir)
        return log


class Forward(unittest.TestCase):
    def setUp(self):
        self.hook = Webhook()

    def tearDown(self):
        self.hook.close()

    def start(self, **config):
        plugin = Plugin(dict({"url": self.hook.url}, **config))
        self.addCleanup(plugin.end)
        plugin.send(HELLO)
        return plugin

    def test_each_event_posts_alone_without_merging(self):
        plugin = self.start()
        plugin.send(voice(ANN, True, at=1500))
        self.assertEqual(
            self.hook.next(),
            {
                "server": "开黑群",
                "at": 1500,
                "text": "阿青 加入语音 · 大厅",
                "events": [
                    {
                        "channel": "大厅",
                        "event": "voice_on",
                        "user": {"id": ANN, "name": "阿青"},
                        "at": 1500,
                        "text": "阿青 加入语音 · 大厅",
                    }
                ],
            },
        )
        plugin.send(moved(ANN, 2, 1))
        body = self.hook.next()
        self.assertEqual(body["text"], "阿青 从 大厅 移至 游戏")
        self.assertEqual(body["events"][0]["event"], "moved")
        self.assertEqual(body["events"][0]["channel"], "游戏")
        self.assertEqual(body["events"][0]["from"], "大厅")
        plugin.send(voice(ANN, False, channel=2))
        self.assertEqual(self.hook.next()["text"], "阿青 离开语音 · 游戏")
        plugin.send(left(ANN, channel=2))
        self.assertEqual(self.hook.next()["text"], "阿青 下线 · 游戏")
        plugin.send(joined(BOB, voice=True))
        body = self.hook.next()
        self.assertEqual(body["text"], "小明 上线并加入语音 · 大厅")
        self.assertEqual(body["events"][0]["event"], "online")

    def test_names_and_channels_follow_the_server(self):
        plugin = self.start()
        plugin.send(
            {"t": "renamed", "id": ANN, "name": "青"},
            {"t": "server", "name": "新群", "channels": [{"id": 1, "name": "客厅"}]},
            voice(ANN, True),
        )
        body = self.hook.next()
        self.assertEqual(body["server"], "新群")
        self.assertEqual(body["text"], "青 加入语音 · 客厅")

    def test_a_window_posts_each_users_net_change_once(self):
        plugin = self.start(merge_seconds=1)
        plugin.send(
            joined(BOB, at=1),
            joined(CAT, at=2),
            joined(DAN, at=3),
            # Comes and goes: shown as both.
            joined(EVE, at=4),
            left(EVE, at=5),
            # Joins voice and leaves it: back where she began.
            voice(ANN, True, at=6),
            voice(ANN, False, at=7),
            # Moves on: the net change is the move.
            voice(BOB, True, at=8),
            moved(BOB, 2, 1, at=9),
        )
        body = self.hook.next(within=5)
        self.assertEqual(body["at"], 9)
        self.assertEqual(
            body["text"].split("\n"),
            [
                "小明 上线并加入语音 · 游戏",
                "老陈、小林 上线 · 大厅",
                "阿岚 上线后下线 · 大厅",
                "阿青 加入语音后离开语音 · 大厅",
            ],
        )
        self.assertEqual(
            [(e["user"]["name"], e["event"], e["at"]) for e in body["events"]],
            [
                ("小明", "online", 9),
                ("老陈", "online", 2),
                ("小林", "online", 3),
                ("阿岚", "offline", 5),
                ("阿青", "voice_off", 7),
            ],
        )
        self.hook.none(within=1.5)

    def test_more_than_three_people_are_counted(self):
        plugin = self.start(merge_seconds=0.5)
        plugin.send(*(joined(id) for id in (BOB, CAT, DAN, EVE)), left(ANN))
        body = self.hook.next()
        self.assertEqual(body["text"], "小明、老陈、小林等 4 人 上线 · 大厅\n阿青 下线 · 大厅")

    def test_a_move_there_and_back_inside_a_window_shows_both(self):
        plugin = self.start(merge_seconds=0.5)
        plugin.send(moved(ANN, 2, 1), moved(ANN, 1, 2))
        self.assertEqual(self.hook.next()["text"], "阿青 从 大厅 移至 游戏后从 游戏 移至 大厅")

    def test_filters_drop_other_events_and_channels(self):
        plugin = self.start(events=["voice_on", "moved"], channels=["游戏"])
        plugin.send(
            joined(BOB, channel=2),  # Not an event asked for.
            voice(ANN, True),  # Not a channel asked for.
            voice(BOB, True, channel=2),
        )
        self.assertEqual(self.hook.next()["text"], "小明 加入语音 · 游戏")
        # A move counts for the channel it leaves too.
        plugin.send(moved(BOB, 1, 2))
        self.assertEqual(self.hook.next()["text"], "小明 从 游戏 移至 大厅")
        self.hook.none(within=0.5)

    def test_the_bot_itself_is_never_reported(self):
        plugin = self.start()
        plugin.send(
            {"t": "joined", "user": {"id": ME, "name": "动态播报", "channel": 1, "bot": True}},
            voice(ANN, True),
        )
        self.assertEqual(self.hook.next()["text"], "阿青 加入语音 · 大厅")

    def test_a_hello_drops_what_the_plugin_kept(self):
        plugin = self.start(merge_seconds=0.5)
        plugin.send(voice(ANN, True), dict(HELLO, users=[]), voice(ANN, False))
        # The window before the hello still goes out; the voice of a user
        # the new hello does not hold is not reported.
        self.assertEqual(self.hook.next()["text"], "阿青 加入语音 · 大厅")
        self.hook.none(within=1)


class Failures(unittest.TestCase):
    def test_a_hung_webhook_times_out_and_the_post_is_tried_again(self):
        # The first request outlasts the 5 s timeout.
        hook = Webhook(lambda n: time.sleep(7) or 204 if n == 1 else 204)
        self.addCleanup(hook.close)
        plugin = Plugin({"url": hook.url})
        plugin.send(HELLO, voice(ANN, True))
        self.assertEqual(hook.next()["text"], "阿青 加入语音 · 大厅")
        # While the POST hangs the plugin still reads: far more than a pipe
        # holds goes in at once.
        began = time.monotonic()
        plugin.send(*({"t": "renamed", "id": ANN, "name": "阿青"} for _ in range(5000)))
        self.assertLess(time.monotonic() - began, 2)
        # The timeout at 5 s, a wait of 1 s, then the second try.
        self.assertEqual(hook.next(within=10)["text"], "阿青 加入语音 · 大厅")
        log = plugin.end()
        self.assertIn("POST failed, trying again in 1 s", log)

    def test_a_failing_webhook_is_tried_four_times_and_the_post_dropped(self):
        hook = Webhook(lambda n: 500)
        self.addCleanup(hook.close)
        plugin = Plugin({"url": hook.url})
        plugin.send(HELLO, voice(ANN, True))
        began = time.monotonic()
        for _ in range(4):
            hook.next(within=6)
        self.assertGreaterEqual(time.monotonic() - began, 1 + 2 + 4 - 0.5)
        hook.none(within=1)
        log = plugin.end()
        self.assertIn("dropped a POST after 4 tries", log)

    def test_a_bad_config_stops_the_plugin_with_its_reason(self):
        plugin = Plugin({"url": "hooks.example.com", "merge_seconds": 1})
        self.assertIn("config.json: url must start with http:// or https://", plugin.end())
        plugin = Plugin({"url": "http://127.0.0.1:9", "events": ["typing"]})
        self.assertIn("unknown events ['typing']", plugin.end())


OK = json.dumps({"errcode": 0, "errmsg": "ok"}).encode()


class Formats(unittest.TestCase):
    """Each chat robot gets the merged text as its plain text message."""

    def robot(self, reply=(200, OK), **config):
        hook = Webhook(lambda n: reply)
        self.addCleanup(hook.close)
        plugin = Plugin(dict({"url": hook.url + "?key=k", "merge_seconds": 0.5}, **config))
        self.addCleanup(plugin.end)
        plugin.send(HELLO, voice(ANN, True), joined(BOB))
        body = hook.next()
        path, headers = hook.requests.get(timeout=1)
        self.assertEqual(headers["Content-Type"], "application/json; charset=utf-8")
        return body, path

    TEXT = "阿青 加入语音 · 大厅\n小明 上线 · 大厅"

    def test_wecom(self):
        body, path = self.robot(format="wecom")
        self.assertEqual(body, {"msgtype": "text", "text": {"content": self.TEXT}})
        self.assertEqual(path, "/hook?key=k")

    def test_feishu(self):
        reply = {"StatusCode": 0, "StatusMessage": "success", "code": 0, "data": {}, "msg": "success"}
        body, _ = self.robot((200, json.dumps(reply).encode()), format="feishu")
        self.assertEqual(body, {"msg_type": "text", "content": {"text": self.TEXT}})

    def test_dingtalk(self):
        body, path = self.robot((200, b'{"errcode":"0","errmsg":"ok"}'), format="dingtalk")
        self.assertEqual(body, {"msgtype": "text", "text": {"content": self.TEXT}})
        self.assertEqual(path, "/hook?key=k")

    def test_dingtalk_signs_the_url_with_the_secret(self):
        began = round(time.time() * 1000)
        _, path = self.robot(format="dingtalk", secret="SECabc")
        query = urllib.parse.parse_qs(urllib.parse.urlsplit(path).query)
        timestamp = query["timestamp"][0]
        self.assertTrue(began <= int(timestamp) <= round(time.time() * 1000))
        text = ("%s\n%s" % (timestamp, "SECabc")).encode()
        digest = hmac.new(b"SECabc", text, hashlib.sha256).digest()
        self.assertEqual(query["sign"], [base64.b64encode(digest).decode()])
        self.assertEqual(query["key"], ["k"])

    def test_telegram(self):
        reply = json.dumps({"ok": True, "result": {}}).encode()
        body, _ = self.robot((200, reply), format="telegram", chat_id=-1001234)
        self.assertEqual(body, {"chat_id": -1001234, "text": self.TEXT})

    def test_slack(self):
        body, _ = self.robot((200, b"ok"), format="slack")
        self.assertEqual(body, {"text": self.TEXT})

    def test_json_is_the_whole_post(self):
        body, _ = self.robot(format="json")
        self.assertEqual(body["text"], self.TEXT)
        self.assertEqual(len(body["events"]), 2)

    def test_a_200_that_says_failure_is_tried_again(self):
        refusals = {
            "wecom": b'{"errcode":93000,"errmsg":"invalid webhook url"}',
            "feishu": b'{"code":19024,"msg":"Key Words Not Found"}',
            "dingtalk": b'{"errcode":310000,"errmsg":"sign not match"}',
            "telegram": b'{"ok":false,"error_code":400,"description":"chat not found"}',
        }
        for format, refusal in refusals.items():
            with self.subTest(format):
                answers = {1: (200, refusal)}
                hook = Webhook(lambda n: answers.get(n, (200, b'{"errcode":0,"code":0,"ok":true}')))
                config = {"url": hook.url, "format": format}
                if format == "telegram":
                    config["chat_id"] = 1
                plugin = Plugin(config)
                plugin.send(HELLO, voice(ANN, True))
                first, again = hook.next(), hook.next(within=3)
                self.assertEqual(first, again)
                hook.none(within=0.5)
                log = plugin.end()
                hook.close()
                self.assertIn("POST failed, trying again in 1 s: the webhook answered", log)
                self.assertIn(refusal.decode(), log)

    def test_a_format_needs_its_keys(self):
        cases = [
            ({"format": "teams"}, "unknown format 'teams'"),
            ({"format": "telegram"}, "format telegram needs chat_id"),
            ({"format": "slack", "chat_id": 1}, "chat_id goes with format telegram only"),
            ({"format": "feishu", "secret": "s"}, "secret goes with format dingtalk only"),
        ]
        for config, reason in cases:
            plugin = Plugin(dict({"url": "http://127.0.0.1:9"}, **config))
            self.assertIn("config.json: " + reason, plugin.end())


if __name__ == "__main__":
    unittest.main()
