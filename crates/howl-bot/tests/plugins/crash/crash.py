# Says "up" on each hello, and exits on a mention.
import json
import sys

for line in sys.stdin.buffer:
    event = json.loads(line)
    if event["t"] == "hello":
        channel = event["server"]["channels"][0]["id"]
        print(json.dumps({"t": "say", "channel": channel, "text": "up"}), flush=True)
    elif event["t"] == "chat" and event["mentions_me"]:
        sys.exit(1)
