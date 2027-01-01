#!/usr/bin/env python3
"""Makes the list of extensions that Ntem installs from, out of a folder of them.

Usage: extension-list.py <folder with extensions> <new folder for the list>
"""

import hashlib
import json
import os
import re
import sys
from pathlib import Path

TEXTS = ("name", "keyword", "description", "author")


def entry(folder, files_folder):
    """What the list says about one extension. Copies its files."""
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,39}", folder.name):
        raise ValueError("the folder name may only have small letters, digits and dashes")
    manifest = json.loads((folder / "extension.json").read_text())
    for key in TEXTS:
        if not isinstance(manifest.get(key), str) or not manifest[key].strip():
            raise ValueError(f'extension.json needs a "{key}"')
    if type(manifest.get("version")) is not int or manifest["version"] < 1:
        raise ValueError('extension.json needs a "version": a whole number, 1 for the first')
    for key in ("command", "needs"):
        value = manifest.get(key)
        if not isinstance(value, list) or not all(isinstance(part, str) for part in value):
            raise ValueError(f'extension.json needs "{key}": a list of texts')
    if not manifest["command"]:
        raise ValueError('"command" is empty')

    files = []
    for path in sorted(folder.rglob("*")):
        name = path.relative_to(folder).as_posix()
        if path.is_symlink():
            raise ValueError(f"{name} is a link, which is not allowed")
        if path.is_dir():
            continue
        if not all(re.fullmatch(r"[A-Za-z0-9_-][A-Za-z0-9._-]*", part) for part in name.split("/")):
            raise ValueError(f"the file name {name} is not allowed")
        data = path.read_bytes()
        if len(data) > 1024 * 1024:
            raise ValueError(f"{name} is larger than 1 MB")
        checksum = hashlib.sha256(data).hexdigest()
        (files_folder / checksum).write_bytes(data)
        files.append({"path": name, "sha256": checksum, "executable": os.access(path, os.X_OK)})
    if len(files) > 50:
        raise ValueError("it has more than 50 files")
    keys = (*TEXTS, "version", "command", "needs")
    return {"id": folder.name, **{key: manifest[key] for key in keys}, "files": files}


def main(source, target):
    files_folder = target / "files"
    files_folder.mkdir(parents=True)
    entries, keywords, problems = [], {}, []
    for folder in sorted(source.iterdir()):
        try:
            made = entry(folder, files_folder)
            other = keywords.setdefault(made["keyword"].lower(), folder.name)
            if other != folder.name:
                raise ValueError(f"{other} already uses the keyword {made['keyword']}")
            entries.append(made)
        except (OSError, ValueError) as problem:
            problems.append(f"{folder.name}: {problem}")
    if problems:
        sys.exit("\n".join(problems))
    (target / "index.json").write_text(json.dumps({"extensions": entries}, indent=1) + "\n")


main(Path(sys.argv[1]), Path(sys.argv[2]))
