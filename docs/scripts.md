# Script commands

A script command is one file that Ntem shows in its search. It can be written in any language. Comments at the top say what it is called and what to do with what it prints.

They are the same comments as in [Raycast's script commands](https://github.com/raycast/script-commands), so many of those work as they are.

## A first one

Open Settings → Scripts → “Open folder” (`~/.config/com.ntem.launcher/scripts`), and save this there as `weather.sh`:

```bash
#!/bin/bash
# @raycast.title Weather
# @raycast.mode compact
# @raycast.icon ⛅
# @raycast.argument1 { "type": "text", "placeholder": "City" }

curl -s "https://wttr.in/$1?format=3"
```

Close and show Ntem, type `weather`, press Enter, and fill in a city. The file does not have to be marked as a program.

Scripts can be in folders too. The name of the folder then shows next to the script.

## What you can put in the comments

Any sign for a comment works, such as `#`, `//` or `--`. `@ntem.` and `@vicinae.` do the same as `@raycast.`.

| Comment | Meaning |
|---|---|
| `title` | Its name. The only one that is needed. |
| `mode` | What to do with what it prints; see below. `fullOutput` if left out. |
| `icon` | An emoji, or a PNG or SVG picture next to the script. Pictures from the internet are not fetched. |
| `packageName` | What to show next to the name, instead of the folder. |
| `keywords` | Other words that find it, such as `["rain", "forecast"]`. |
| `argument1` to `argument3` | Something to fill in first; see below. |
| `needsConfirmation` | `true` asks for a second Enter. |
| `currentDirectoryPath` | The folder it runs in. The folder of the script if left out. |
| `refreshTime` | For `inline`: how old its line may get, such as `30s`, `5m`, `2h` or `1d`. At least 10 seconds. |

Comments that Ntem does not know are ignored.

### Modes

| Mode | What happens |
|---|---|
| `fullOutput` | All it prints is shown as it comes, with colours. Enter copies it, `Ctrl+R` runs it again, and Esc stops it. |
| `compact` | Its last line shows at the bottom of Ntem. |
| `silent` | Ntem closes at once, and its last line is a notification. |
| `inline` | Its first line shows next to its name, also before you type. It runs again when you show Ntem and the line is older than `refreshTime`. Only the first 10 such scripts do so, each for at most 10 seconds. |
| `terminal` | It runs in a terminal window, for programs that ask questions. |

If you close Ntem while a `compact` script runs, its line comes as a notification. A script that ends with an error shows the last line it wrote to its error output.

### Arguments

Each is JSON on one line. The script gets them in order, as `$1`, `$2` and `$3`.

```bash
# @raycast.argument1 { "type": "text", "placeholder": "Name" }
# @raycast.argument2 { "type": "password", "placeholder": "Token", "optional": true }
# @raycast.argument3 { "type": "dropdown", "placeholder": "Size", "data": [{"title": "Small", "value": "s"}, {"title": "Large", "value": "l"}] }
```

`"percentEncoded": true` makes the text ready for a web address. Nothing you fill in is stored.

Everyone on the computer can see what a command is started with, and so also what you fill in. To keep a password out of sight, name a variable for it:

```bash
# @raycast.argument2 { "type": "password", "placeholder": "Token", "env": "TOKEN" }
```

The script then finds it in `$TOKEN`, and `$2` is empty. `"${TOKEN:-$2}"` works in both Ntem and Raycast. It can't be used in the `terminal` mode.

## Scripts made for Macs

Ntem gives scripts `open`, `pbcopy` and `pbpaste`, which use the browser and clipboard of your desktop. `open` takes an address or a file, but none of its options. Programs of those names that you have come first.

AppleScript does not exist on Linux. Ntem lists such scripts in Settings → Scripts with the reason, as it does with scripts whose language is not installed.

## Keys and safety

Scripts can have a shortcut, an alias, or be hidden, just like apps: press `Ctrl+K` on one. `ntem --open script:weather.sh` runs one from elsewhere.

A script can do anything you can. Read one that someone else made before you add it.
