# Says "up" on its hello, then closes its stdin and keeps running.
import json
import os
import sys
import time

event = json.loads(sys.stdin.buffer.readline())
channel = event["server"]["channels"][0]["id"]
print(json.dumps({"t": "say", "channel": channel, "text": "up"}), flush=True)
os.close(0)
while True:
    time.sleep(3600)
