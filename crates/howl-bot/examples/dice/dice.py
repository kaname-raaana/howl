# Rolls dice. `/roll NdM` rolls N dice of M sides, and `/roll` alone one
# of 6 sides. A message that mentions the bot gets a roll of one die. Each
# answer mentions who asked.
import json
import random
import re
import sys

USAGE = "用法：/roll [NdM]，N 为 1 到 20，M 为 2 到 1000"


def roll(args):
    """The answer to `/roll args`, without the mention."""
    found = re.fullmatch(r"([0-9]+)[dD]([0-9]+)", args or "1d6")
    if not found:
        return USAGE
    n, m = int(found.group(1)), int(found.group(2))
    if not (1 <= n <= 20 and 2 <= m <= 1000):
        return USAGE
    rolls = [random.randint(1, m) for _ in range(n)]
    shown = " + ".join(str(r) for r in rolls)
    if n > 1:
        shown += " = %d" % sum(rolls)
    return "%dd%d：%s" % (n, m, shown)


def answer(event, text):
    asker = event["from"]
    mention = "@" + asker["name"]
    say = {
        "t": "say",
        "channel": event["channel"],
        "text": "%s %s" % (mention, text),
        # Offsets count bytes of the UTF-8 text.
        "mentions": [{"user": asker["id"], "start": 0, "end": len(mention.encode())}],
    }
    print(json.dumps(say), flush=True)


# Bytes in, ASCII out: the lines are UTF-8 whatever the locale says.
for line in sys.stdin.buffer:
    event = json.loads(line)
    if event.get("t") == "command" and event.get("name") == "roll":
        answer(event, roll(event.get("args", "")))
    elif event.get("t") == "chat" and event.get("mentions_me"):
        answer(event, "🎲 %d" % random.randint(1, 6))
