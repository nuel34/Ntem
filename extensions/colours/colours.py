"""Reads a colour and gives the other ways to write it. Enter copies one."""

import colorsys
import json
import re
import sys


def parse(text):
    """Red, green and blue from 0 to 1, or None."""
    text = text.strip().lower()
    digits = re.fullmatch(r"#?([0-9a-f]{3}|[0-9a-f]{6})", text)
    if digits:
        digits = digits[1] if len(digits[1]) == 6 else "".join(digit * 2 for digit in digits[1])
        return tuple(int(digits[at : at + 2], 16) / 255 for at in (0, 2, 4))
    numbers = [float(number) for number in re.findall(r"\d+(?:\.\d+)?", text)]
    if len(numbers) < 3:
        return None
    first, second, third = numbers[:3]
    if text.startswith("hsl"):
        if second > 100 or third > 100:
            return None
        return colorsys.hls_to_rgb(first % 360 / 360, third / 100, second / 100)
    if (text.startswith("rgb") or text[0].isdigit()) and max(first, second, third) <= 255:
        return first / 255, second / 255, third / 255
    return None


def ways(colour):
    red, green, blue = (round(part * 255) for part in colour)
    hue, light, strength = colorsys.rgb_to_hls(*colour)
    yield "Hex", f"#{red:02x}{green:02x}{blue:02x}"
    yield "RGB", f"rgb({red}, {green}, {blue})"
    yield "HSL", f"hsl({round(hue * 360) % 360}, {round(strength * 100)}%, {round(light * 100)}%)"


colour = parse(sys.argv[2]) if sys.argv[1] == "search" else None
print(
    json.dumps(
        [
            {"title": value, "subtitle": name, "action": {"copy": value}}
            for name, value in (ways(colour) if colour else [])
        ]
    )
)
