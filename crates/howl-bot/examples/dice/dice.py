# Answers each chat message that mentions the bot with a roll of a die,
# and mentions who asked.
import json
import random
import sys

# Bytes in, ASCII out: the lines are UTF-8 whatever the locale says.
for line in sys.stdin.buffer:
    event = json.loads(line)
    if event.get("t") == "chat" and event.get("mentions_me"):
        asker = event["from"]
        mention = "@" + asker["name"]
        say = {
            "t": "say",
            "channel": event["channel"],
            "text": "%s 🎲 %d" % (mention, random.randint(1, 6)),
            # Offsets count bytes of the UTF-8 text.
            "mentions": [{"user": asker["id"], "start": 0, "end": len(mention.encode())}],
        }
        print(json.dumps(say), flush=True)
