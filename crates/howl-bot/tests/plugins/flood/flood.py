# On a mention, says 2000 messages as fast as it can, then reads on.
import json
import sys

for line in sys.stdin.buffer:
    event = json.loads(line)
    if event["t"] == "chat" and event["mentions_me"]:
        for i in range(2000):
            say = {"t": "say", "channel": event["channel"], "text": "flood %d" % i}
            sys.stdout.write(json.dumps(say) + "\n")
        sys.stdout.flush()
