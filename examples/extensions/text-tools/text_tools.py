"""Vela extension: type `text hello world` and press Enter to copy a result."""

import base64
import json
import sys

text = sys.argv[2] if len(sys.argv) > 2 else ""
results = []
if text:
    changed = [
        ("Capitals", text.upper()),
        ("Small letters", text.lower()),
        ("Title case", text.title()),
        ("Base64", base64.b64encode(text.encode()).decode()),
        ("Count", f"{len(text.split())} words, {len(text)} characters"),
    ]
    results = [
        {"title": value, "subtitle": name, "action": {"copy": value}}
        for name, value in changed
    ]
print(json.dumps(results))
