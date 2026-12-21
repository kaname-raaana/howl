# Says on each hello who is in voice: "阿青:on", "阿青:off", or "阿青:?"
# when the hello holds no voice.
import json
import sys

MARK = {True: "on", False: "off", None: "?"}

for line in sys.stdin.buffer:
    event = json.loads(line)
    if event["t"] == "hello":
        channel = event["server"]["channels"][0]["id"]
        users = sorted(event["users"], key=lambda u: u["name"])
        text = " ".join("%s:%s" % (u["name"], MARK[u.get("voice")]) for u in users if not u["bot"])
        print(json.dumps({"t": "say", "channel": channel, "text": text or "-"}), flush=True)
