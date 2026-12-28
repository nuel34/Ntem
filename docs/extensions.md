# Writing a Ntem extension

An extension is a folder with a small settings file and a program in any language.
Ntem runs the program when you type the extension's keyword, and lists what it returns.

Try the example:

```bash
mkdir -p ~/.config/com.ntem.launcher/extensions
cp -r examples/extensions/text-tools ~/.config/com.ntem.launcher/extensions/
```

Close and open Ntem, then type `text hello world`.

## `extension.json`

```json
{
  "name": "Text tools",
  "keyword": "text",
  "description": "Change the case of some text, encode it, or count it",
  "command": ["python3", "text_tools.py"]
}
```

- `keyword` is one word that no other extension uses. It wins over a web shortcut with the
  same keyword.
- `command` is the program and its first arguments. It runs inside the extension's folder,
  without a shell. A file in the folder is used before a program of the same name on `PATH`,
  and must be executable.

## Search

Ntem adds `search` and the text after the keyword, for example
`python3 text_tools.py search "hello world"`. The program prints a JSON list:

```json
[
  {
    "title": "HELLO WORLD",
    "subtitle": "Capitals",
    "action": { "copy": "HELLO WORLD" }
  }
]
```

`subtitle` is optional. Each result has one action, used when it is chosen:

| Action | Effect |
|---|---|
| `{ "copy": "text" }` | Copies the text |
| `{ "open": "https://example.com" }` | Opens a web address, or a file given by its full path |
| `{ "run": ["stop", "42"] }` | Runs the program again with `run stop 42` |

The program has 3 seconds to answer, and up to 50 results are shown.

## Safety

An extension is a normal program with all the access you have. Read the code of an
extension before you add it.
