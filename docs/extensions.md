# Writing a Ntem extension

To use extensions that others made, open Settings → Add extensions and choose Install. This page
is about making one.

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

## Share it

Extensions in Ntem's own list live in the [`extensions`](../extensions) folder of this
repository. To add yours:

1. Put it in `extensions/<name>/`. The folder name has small letters, digits and dashes.
2. Add three more keys to its `extension.json`:

   ```json
   "author": "your GitHub name",
   "version": 1,
   "needs": ["python3"]
   ```

   `needs` names the programs that must already be on the computer. Ntem tells people
   which of them are missing.
3. Try it the way others will get it. Quit Ntem first if it is running.

   ```bash
   packaging/extension-list.py extensions /tmp/ntem-list
   NTEM_EXTENSION_LIST=/tmp/ntem-list ntem
   ```

4. Open a pull request. Once it is merged, the extension shows up in everyone's Ntem.

Raise `version` by one with every change, or nobody is offered the update. An update replaces
the whole folder, so keep anything you save somewhere else, such as `~/.local/share`. An
extension can have up to 50 files of 1 MB each, and no links.

## Safety

An extension is a normal program with all the access you have. Read the code of an
extension before you add it. "See code" in Settings shows it for those in the list.

The list is signed with the key of Ntem's packages, and Ntem refuses any other. It checks every
file it downloads against the list, and never replaces or removes a folder
you made yourself.
