# Forwards who comes online, goes offline, joins or leaves voice and
# changes channel to the webhook in config.json. Events within
# `merge_seconds` go out as one POST, each user's net change once.
import base64
import hashlib
import hmac
import json
import queue
import sys
import threading
import time
import urllib.parse
import urllib.request

EVENTS = ("online", "offline", "voice_on", "voice_off", "moved")
# `json` is the whole POST, for a receiver of your own. The others are chat
# robots, which get the ready text as a plain text message.
FORMATS = ("json", "wecom", "feishu", "dingtalk", "telegram", "slack")
# One try of a POST may take this long.
TIMEOUT = 5
# Waits before the second, third and fourth try. Then the POST is dropped.
RETRY_WAITS = (1, 2, 4)
# POSTs that wait for the webhook. More are dropped, so a dead webhook
# never stops the plugin from reading its events.
BACKLOG = 64


def log(text):
    print(text, file=sys.stderr, flush=True)


class Target:
    """Where and how the POSTs go."""

    def __init__(self, config):
        self.url = config.get("url", "")
        if not self.url.startswith(("http://", "https://")):
            raise ValueError("url must start with http:// or https://")
        self.format = config.get("format", "json")
        if self.format not in FORMATS:
            raise ValueError("unknown format %r: use %s" % (self.format, ", ".join(FORMATS)))
        self.chat_id = config.get("chat_id")
        if self.format == "telegram" and self.chat_id is None:
            raise ValueError("format telegram needs chat_id")
        if self.format != "telegram" and self.chat_id is not None:
            raise ValueError("chat_id goes with format telegram only")
        self.secret = config.get("secret")
        if self.secret is not None and self.format != "dingtalk":
            raise ValueError("secret goes with format dingtalk only")


def load_config():
    with open("config.json", encoding="utf-8") as f:
        config = json.load(f)
    target = Target(config)
    events = config.get("events") or list(EVENTS)
    unknown = [e for e in events if e not in EVENTS]
    if unknown:
        raise ValueError("unknown events %s: use %s" % (unknown, ", ".join(EVENTS)))
    merge = config.get("merge_seconds", 0)
    if not isinstance(merge, (int, float)) or merge < 0:
        raise ValueError("merge_seconds must be a number of 0 or more")
    return target, set(events), set(config.get("channels") or []), merge


class Howl:
    """What the plugin knows of the server, from `hello` and the events."""

    def __init__(self, hello):
        self.me = hello["me"]["id"]
        self.server(hello["server"])
        # A user's state: None when offline, else (channel id, in voice).
        self.states = {}
        self.names = {}
        for u in hello["users"]:
            self.states[u["id"]] = (u["channel"], u.get("voice", False))
            self.names[u["id"]] = u["name"]

    def server(self, server):
        self.name = server["name"]
        self.channels = {c["id"]: c["name"] for c in server["channels"]}

    def channel(self, id):
        return self.channels.get(id, "频道 %d" % id)

    def apply(self, event):
        """The user's id and new state that `event` makes, or None."""
        t = event["t"]
        if t == "server":
            self.server(event)
            return None
        if t == "renamed":
            self.names[event["id"]] = event["name"]
            return None
        if t == "joined":
            user = event["user"]
            id, new = user["id"], (user["channel"], user.get("voice", False))
            self.names[id] = user["name"]
        else:
            id = event.get("id")
            old = self.states.get(id)
            if old is None:
                return None
            if t == "left":
                new = None
            elif t == "moved":
                new = (event["channel"], old[1])
            elif t == "voice":
                new = (event["channel"], event["on"])
            else:
                return None
        if id == self.me:
            return None
        self.states[id] = new
        return id, new


def change(howl, a, b):
    """(event, phrase, channel id, from channel id) of a user who goes from
    state `a` to state `b`, which differ."""
    if a is None:
        return "online", "上线并加入语音" if b[1] else "上线", b[0], None
    if b is None:
        return "offline", "下线", a[0], None
    if a[0] != b[0]:
        phrase = "从 %s 移至 %s" % (howl.channel(a[0]), howl.channel(b[0]))
        return "moved", phrase, b[0], a[0]
    if b[1]:
        return "voice_on", "加入语音", b[0], None
    return "voice_off", "离开语音", b[0], None


def net_change(howl, path):
    """The one change shown for a user whose states in a window were
    `path`, from the state before its first event to the last one.

    Start and end differ: the change from start to end. They are the same
    but the user changed in between: "{there}后{back}", as "上线后下线".
    Otherwise None."""
    start, end = path[0], path[-1]
    if start != end:
        return change(howl, start, end)
    mid = next((s for s in path if s != start), None)
    if mid is None:
        return None
    _, there, _, _ = change(howl, start, mid)
    event, back, channel, came_from = change(howl, mid, end)
    return event, there + "后" + back, channel, came_from


def line(names, event, phrase, channel):
    """A line of text: "阿青、老陈 上线 · 大厅"; a move names its own
    channels."""
    if len(names) > 3:
        who = "、".join(names[:3]) + "等 %d 人" % len(names)
    else:
        who = "、".join(names)
    if event == "moved":
        return "%s %s" % (who, phrase)
    return "%s %s · %s" % (who, phrase, channel)


class Window:
    """Each user's states from the first event of a window on, in the order
    users first changed."""

    def __init__(self):
        self.paths = {}
        self.at = {}

    def add(self, id, old, new, at):
        self.paths.setdefault(id, [old]).append(new)
        self.at[id] = at

    def body(self, howl, events, channels):
        """The POST body, or None when nothing passes the filters."""
        items = []
        for id, path in self.paths.items():
            found = net_change(howl, path)
            if found is None:
                continue
            event, phrase, channel, came_from = found
            if event not in events:
                continue
            shown = {channel, howl.channel(channel)}
            if came_from is not None:
                shown |= {came_from, howl.channel(came_from)}
            if channels and not shown & channels:
                continue
            item = {
                "channel": howl.channel(channel),
                "event": event,
                "user": {"id": id, "name": howl.names.get(id, id[:8])},
                "at": self.at[id],
            }
            if came_from is not None:
                item["from"] = howl.channel(came_from)
            item["text"] = line([item["user"]["name"]], event, phrase, item["channel"])
            items.append((phrase, item))
        if not items:
            return None
        # People with the same phrase in the same channel share a line.
        groups = {}
        for phrase, item in items:
            key = (item["event"], phrase, item["channel"])
            groups.setdefault(key, []).append(item["user"]["name"])
        text = "\n".join(line(names, *key) for key, names in groups.items())
        return {
            "server": howl.name,
            "at": max(item["at"] for _, item in items),
            "text": text,
            "events": [item for _, item in items],
        }


def encode(format, body, chat_id=None):
    """The bytes and headers that POST `body` in `format`."""
    text = body["text"]
    if format in ("wecom", "dingtalk"):
        body = {"msgtype": "text", "text": {"content": text}}
    elif format == "feishu":
        body = {"msg_type": "text", "content": {"text": text}}
    elif format == "telegram":
        body = {"chat_id": chat_id, "text": text}
    elif format == "slack":
        body = {"text": text}
    data = json.dumps(body, ensure_ascii=False).encode("utf-8")
    return data, {"Content-Type": "application/json; charset=utf-8"}


def refusal(format, reply):
    """The reply of a robot that answers 200 but did not send the message,
    or None. Slack and the robots' other failures use the HTTP status,
    which urlopen raises for."""
    if format in ("json", "slack"):
        return None
    try:
        answer = json.loads(reply)
    except ValueError:
        answer = None
    if not isinstance(answer, dict):
        return reply[:200]
    if format == "telegram":
        failed = answer.get("ok") is not True
    else:
        # DingTalk's documented reply holds errcode as the string "0".
        failed = str(answer.get("code" if format == "feishu" else "errcode")) != "0"
    return reply[:200] if failed else None


def signed(url, secret):
    """`url` with DingTalk's signature: valid for an hour, so it is made
    for each try."""
    timestamp = str(round(time.time() * 1000))
    text = "%s\n%s" % (timestamp, secret)
    digest = hmac.new(secret.encode(), text.encode(), hashlib.sha256).digest()
    sign = urllib.parse.quote_plus(base64.b64encode(digest))
    return "%s%stimestamp=%s&sign=%s" % (url, "&" if "?" in url else "?", timestamp, sign)


def post(target, body):
    data, headers = encode(target.format, body, target.chat_id)
    url = signed(target.url, target.secret) if target.secret else target.url
    request = urllib.request.Request(url, data=data, headers=headers)
    with urllib.request.urlopen(request, timeout=TIMEOUT) as response:
        reply = response.read()
    problem = refusal(target.format, reply.decode("utf-8", "replace"))
    if problem is not None:
        raise RuntimeError("the webhook answered %s" % problem)


def send_all(target, waiting):
    while True:
        body = waiting.get()
        for tries, wait in enumerate(RETRY_WAITS + (None,), 1):
            try:
                post(target, body)
                break
            except Exception as e:
                if wait is None:
                    log("dropped a POST after %d tries: %s" % (tries, e))
                else:
                    log("POST failed, trying again in %d s: %s" % (wait, e))
                    time.sleep(wait)


def read_lines(lines):
    # Bytes in: the lines are UTF-8 whatever the locale says.
    for raw in sys.stdin.buffer:
        lines.put(raw)
    lines.put(None)


def main():
    try:
        target, events, channels, merge = load_config()
    except (OSError, ValueError) as e:
        log("config.json: %s" % e)
        sys.exit(1)
    waiting = queue.Queue(BACKLOG)
    threading.Thread(target=send_all, args=(target, waiting), daemon=True).start()
    lines = queue.Queue()
    threading.Thread(target=read_lines, args=(lines,), daemon=True).start()

    howl = None
    window, due = Window(), None

    def flush():
        nonlocal window, due
        body = window.body(howl, events, channels) if howl else None
        window, due = Window(), None
        if body is None:
            return
        try:
            waiting.put_nowait(body)
        except queue.Full:
            log("dropped a POST: %d wait for the webhook" % BACKLOG)

    while True:
        try:
            timeout = None if due is None else max(0, due - time.monotonic())
            raw = lines.get(timeout=timeout)
        except queue.Empty:
            flush()
            continue
        if raw is None:
            flush()
            return
        event = json.loads(raw)
        if event.get("t") == "hello":
            flush()
            howl = Howl(event)
            continue
        if howl is None:
            continue
        id = event.get("id") or event.get("user", {}).get("id")
        old = howl.states.get(id)
        changed = howl.apply(event)
        if changed is None:
            continue
        id, new = changed
        window.add(id, old, new, event.get("at") or int(time.time() * 1000))
        if due is None:
            due = time.monotonic() + merge
        if merge == 0:
            flush()


main()
