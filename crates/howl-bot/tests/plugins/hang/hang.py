# Says "up" on its hello, then never reads again.
import json
import sys
import time

event = json.loads(sys.stdin.buffer.readline())
channel = event["server"]["channels"][0]["id"]
print(json.dumps({"t": "say", "channel": channel, "text": "up"}), flush=True)
while True:
    time.sleep(3600)
