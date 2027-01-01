# Roadmap

**The goal:** a fast launcher, used from the keyboard, that works properly on any mainstream Linux desktop, for people who have never edited a configuration file.

**Who it is for:** Linux users in general. The main test is someone with GNOME on Ubuntu or Fedora, or with KDE Plasma. Hyprland and Sway stay supported, but do not decide what comes first.

## What 1.0 has to do

1. Install with a few commands on Debian, Ubuntu, Fedora and Arch, and update with the system.
2. Open with its shortcut on GNOME and KDE from the first start.
3. Switch windows, paste and use app shortcuts on GNOME, KDE, Hyprland, Sway and X11.
4. Do what it does today reliably: apps, files, clipboard, snippets, sums, software, scripts, music and extensions.
5. Say plainly when a desktop can't do something, and what to do instead.

## The order

| Version | What | Done when |
|---|---|---|
| 0.8 | Extension list, new settings, script commands, music | It has been tried on a real desktop |
| 0.9 | KDE | Everything in point 3 works on a real KDE desktop |
| 0.10 | GNOME, with a small Shell extension for what GNOME lets no app do | The same on real Ubuntu and Fedora desktops |
| 0.11 | Other people try it: a demo video, asking for testers, and fixing what they report | About 10 people have used it for a week |
| 1.0 | Fixes only | No serious bugs are known |

After 1.0, in the order people ask for:

- Snippets that expand while you type in any app, and a Hyper key. Both need the same small keyboard helper.
- Raycast's own extensions, besides its script commands.
- Translations.
- Packages for ARM computers.

There are no dates: a version is out when it is ready.

## What it will not do

AI chat, dictation, notes, accounts, or keeping track of how people use it.

## How it is made

- A risky idea starts as a small experiment. If it turns out fragile, it is dropped or waits.
- Each version has one big feature. New ideas go on the list for after 1.0.
- A feature is tried on a real desktop before it is released, not only with stand-ins.

## Where it could go wrong

- **GNOME** lets only Shell extensions switch windows, and an update of GNOME can break those. Ntem has to keep working without it.
- **Testing** needs real KDE and GNOME desktops. If you use one, [reports of what does not work](https://github.com/nuel34/Ntem/issues) help a lot.
