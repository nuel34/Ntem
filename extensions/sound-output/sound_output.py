"""Lists speakers, headphones and microphones. Enter switches to one."""

import json
import subprocess
import sys


def pactl(*arguments):
    return subprocess.run(
        ["pactl", *arguments], capture_output=True, text=True, timeout=1, check=True
    ).stdout


def devices(kind, label):
    chosen = pactl(f"get-default-{kind}").strip()
    for device in json.loads(pactl("--format=json", "list", f"{kind}s")):
        name = device["name"]
        # What a speaker plays can also be listened to, but is no microphone.
        if kind == "source" and name.endswith(".monitor"):
            continue
        title = device.get("description") or name
        yield {
            "title": title,
            "subtitle": f"{label}, in use now" if name == chosen else label,
            "action": {"run": [kind, name]},
        }


if sys.argv[1] == "run":
    kind, name = sys.argv[2:4]
    pactl(f"set-default-{kind}", name)
else:
    words = sys.argv[2].lower().split()
    results = [*devices("sink", "Sound output"), *devices("source", "Microphone")]
    print(
        json.dumps(
            [
                result
                for result in results
                if all(word in f"{result['title']} {result['subtitle']}".lower() for word in words)
            ]
        )
    )
