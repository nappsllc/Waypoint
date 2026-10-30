<p align="center">
  <img src="assets/icon-256.png" alt="Waypoint" width="128" height="128">
</p>

<h1 align="center">Waypoint</h1>

<p align="center">
  <b>Open every link in the right browser and profile.</b><br>
  Tiny, good-looking and open source. Windows, macOS and Linux.
</p>

<p align="center">
  <a href="https://www.rust-lang.org"><img alt="Rust" src="https://img.shields.io/badge/Rust-2024%20edition-000000?style=flat-square&logo=rust&logoColor=white"></a>
  <a href="https://github.com/nappsllc/waypoint/releases/latest"><img alt="release" src="https://img.shields.io/github/v/release/nappsllc/waypoint?sort=semver&style=flat-square&color=007ec6&label=release"></a>
  <a href="https://github.com/nappsllc/waypoint/releases"><img alt="downloads" src="https://img.shields.io/github/downloads/nappsllc/waypoint/total?style=flat-square&color=44cc11&logo=github&label=Downloads"></a>
  <a href="https://github.com/nappsllc/waypoint/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/nappsllc/waypoint/ci.yml?branch=main&style=flat-square&label=CI"></a>
  <a href="https://github.com/nappsllc/Waypoint/actions/workflows/badges.yml"><img alt="tests" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fnappsllc%2FWaypoint%2Fbadges%2Ftests.json&style=flat-square"></a>
  <a href="https://github.com/nappsllc/Waypoint/actions/workflows/badges.yml"><img alt="coverage" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fnappsllc%2FWaypoint%2Fbadges%2Fcoverage.json&style=flat-square"></a>
  <a href="https://buymeacoffee.com/denis.platonov"><img alt="Buy me a coffee" src="https://raw.githubusercontent.com/pachadotdev/buymeacoffee-badges/main/bmc-yellow.svg"></a>
</p>

<p align="center">
  <img src="docs/screenshots/picker.png" alt="The Waypoint picker: a tile per browser profile" width="666">
</p>

## Why I built it

I live in a handful of browser profiles.

What I wanted was simple: a link router that **uses no memory when it isn't
doing anything**, is **lightweight**, **looks nice**, and **gets the job
done**: the right profile, not just the right browser, sign-ins that stay
together, and no fuss.

I couldn't find one. What's out there is bloated (a whole browser engine
running in the tray to show one list), ugly, or doesn't work: no profile
support, broken on one of the three systems, or it loses track of a login
halfway through. So I built my own.

**Waypoint is about 1 MB, has no runtime dependencies, and isn't running at
all until you click a link.** The OS starts it for the link. Waypoint
either opens the link right away by your rules or shows the picker, then
exits.

| | Windows 11 x64 | Linux x86_64 |
|---|---|---|
| Program size | **0.84 MB**, one exe | 1.3 MB, one file |
| Memory while idle | **0 MB**: not running | **0 MB** |
| A link a rule decides | 2.7 MB private, for about 0.1 s | |
| Picker open | 5.2 MB private | 3.1 MB private (7.6 MB resident) |
| Settings open | 6.1 MB private | 4.2 MB private (8.5 MB resident) |
| Optional tray icon | | about 4 MB resident |

Measured on release builds. On Windows, a link a rule decides reaches its
browser about 0.12 s after the click, and the picker shows in about 0.35 s.

## What it does

- **Rules first.** You can route links by site, by part of the URL
  (contains, starts with, ends with, a `*` pattern or a regex), or by the
  app the link came from (Kiro, for example). A matching
  rule sends the link to its profile without asking.
- **A picker otherwise.** Big tiles show each browser's icon with the
  profile's picture on its corner, the profile's name and its e-mail. You
  can group them by browser or list them A to Z, use the mouse or the
  keyboard, and resize the window.
- **Add a rule on the spot.** *Add rule…* in the picker builds one from
  the link you're opening.
- **Sign-ins stay together.** A rule can route every link its app opens
  for the next minute or two to the same profile, so a login that hops
  (Kiro: kiro.dev → AWS → Microsoft) stays in one place.
- **Shift for the other account.** Hold **Shift** as you click any link,
  even an app's *Sign in*, and the picker opens whatever the rules say.
  Free and work accounts of the same app (Kiro, Claude…) each sign in to
  their own profile, and the rest of that sign-in follows your pick.
- **Clean links.** Outlook Safe Links and Google, Facebook, YouTube and
  Slack redirects are unwrapped first.
- **Nice to look at.** Light and dark follow your system, with the Inter
  font and Lucide icons. Everything is drawn by Waypoint's own tiny
  renderer (from [Rustshot](https://github.com/nappsllc/rustshot)): no
  web view, no GUI toolkit.
- **Speaks your language.** 35 languages, following your system's
  language, or pick one in Settings → General → Language. English is built
  in; another language is a small file Waypoint downloads from this
  repository's release the first time it's needed (checked against the
  hash the app was built with).

## Install

Get the file for your system from
[Releases](https://github.com/nappsllc/waypoint/releases/latest).

**Windows**

- `waypoint-<version>-setup.exe`: the installer. It installs for your user
  only (no admin) and opens Windows' Default apps page, where you click
  *Set default* for Waypoint.
- `waypoint-<version>-setup-unsigned.exe`: the same installer without a
  code signature. SmartScreen asks once: *More info* → *Run anyway*.
- `waypoint-<version>-windows-x64.exe`: the portable exe. Put it somewhere
  permanent and open it.
- [Microsoft Store](https://apps.microsoft.com/detail/9ND6S5NQJX6C):
  *Waypoint Link Router*, updated by the Store.

Uninstalling (Settings → Apps, or *Uninstall Waypoint* in the Start menu)
removes Waypoint from the browser list and asks whether to keep your
settings. `uninstall.exe /S` keeps them, `/S /PURGE` removes them.

You don't need the Visual C++ runtime. The exe links the C runtime
statically and uses only what Windows 10 and 11 already have.

**macOS.** Open the `.dmg`, drag Waypoint to Applications and open it.

**Linux (X11).** Install the `.deb`, or unpack the tarball and put
`waypoint` on your PATH (for example `~/.local/bin`). It needs xdg-utils.

## Getting started

<img src="docs/screenshots/welcome.png" alt="The welcome screen" width="480" align="right">

The first time you open Waypoint, a short welcome walks you through three
steps:

1. **Make Waypoint the default browser.** That's how links from other
   apps reach it. On Windows this opens the Default apps page, on macOS
   it shows the system's dialog, and on Linux it uses xdg-settings.
   Settings can give the default back to your previous browser.
2. **Your profiles.** Every browser and profile Waypoint found. Turn off
   the ones you never want in the picker.
3. **The picker.** Pick the tile size and the order.

You can skip it, and open it again later with `waypoint --welcome`.

<br clear="right">

## The picker

<img src="docs/screenshots/add-rule.png" alt="Add rule from the picker" width="480" align="right">

When no rule decides, the picker opens in the middle of the screen your
mouse is on. The top line shows the app the link came from (with its
icon) and the link itself.

| Key | Action |
|---|---|
| **1**–**9** | Open in that profile |
| **← → ↑ ↓**, **Home**, **End** | Move between the tiles |
| **Enter** | Open in the selected profile |
| **Esc** | Cancel |
| **Ctrl+C** (**⌘C**) | Copy the link |

The buttons at the bottom left copy the link and open Settings.
*Add rule…* opens a small form: *When* [Site is / URL contains / starts
with / ends with / matches a pattern / matches a regex / App is] →
*Open in* [profile]. It's filled in from the current link, and it tells
you right away whether the rule matches. Choose *Add and open* and this
link opens too.

The picker opens with every profile in one row, up to half the width of
your screen; past that, in two equal rows. Drag its edge or corner to
resize it: when you let go it settles on whole tiles (a tile only partly
in view doesn't count, so drag past all of it to add a column), and
Waypoint remembers that size for next time.

Grouped by browser, a browser can start its own line: tick it under
*Settings → General → Start on a new line*.

```
Chrome  ■ ■ ■
Edge    ■ ■
Firefox ■
```

To get the picker even when a rule matches, hold **Shift** while you click
the link. That's how you use another account: Shift+click an app's
*Sign in*, pick the profile with that account, and the rest of the sign-in
goes there too.

<br clear="right">

## Rules and Settings

<img src="docs/screenshots/profile.png" alt="A profile's page in Settings" width="480" align="right">

Settings has a page for each profile. There you can:

- **Show in the picker:** hide the profile without losing its rules.
- **Use when no rule matches:** open links in this profile without asking.
- **Rules:** add, switch off or delete rules. *Pick a running app…*
  makes an *App is* rule from an app that's open right now.

Rules are checked in this order:

1. The link is unwrapped (Safe Links and the like).
2. **URL rules**, top to bottom. The first match wins.
3. **App rules**: the app the link came from. On Windows and Linux that's
   the program that started Waypoint (on Windows, the window in front
   when it was the shell), on macOS the sender of the Apple Event.
4. **Route all links**: right after a rule with *Then route all links
   here* opens a link, every link the same app opens for the next
   minutes goes to that profile too.
5. The profile set for *when no rule matches*, if any.
6. Otherwise, the picker.

Waypoint passes the link to the browser byte for byte, so OAuth `state`
values and signatures stay intact. It accepts only `http`, `https` and
`file` links.

<br clear="right">

### Logins that hop between apps

Signing in to an app often takes more than one link. Kiro opens
`app.kiro.dev/signin` first, then AWS's sign-in page
(`oidc.us-east-2.amazonaws.com/authorize`), which goes on to Microsoft
inside the browser. Every one of those links has to land in the same
profile, or the login breaks. A rule can say "and route everything after
me here for a few minutes". Here is the setup for Kiro, with the account
you use most in Edge's *Profile 17*:

| # | Rule | Opens in | Then route all links here for |
|---|------|----------|-------------------------------|
| 1 | *URL contains* `app.kiro.dev/signin` | Profile 17 | On, 2 min |
| 2 | *App is* `kiro` | Profile 17 | Off |

**1. Signing in.** You click *Sign in* in Kiro. The link matches rule 1
(site and URL rules are checked before app rules), opens in Profile 17
and starts a 2-minute timer. The AWS link Kiro opens next goes to
Profile 17 too, because the timer is running, so the whole login happens
in one profile. While it runs, the rule in Settings shows the time left
and a *Stop* button.

**2. Everyday links.** Any other link from Kiro (docs, a pull request, a
dashboard) matches rule 2 and opens in Profile 17 with no timer. Only a
sign-in starts one.

**3. The other account.** To sign in with your other account (say the
paid work one in another profile), hold **Shift** as you click *Sign in*.
The picker opens, even though rule 1 matches. Pick the other profile: the
link opens there, and rule 1's 2-minute timer starts in **that** profile,
so the AWS step follows your pick instead of going to Profile 17. When
the timer ends, Kiro's links go back to Profile 17. The same works for
Claude or any app that signs in through the browser.

Without a URL rule, the switch also works on an *App is* rule: then every
link the app opens in those minutes follows, not just a sign-in. Links
from other apps are never caught by another app's timer.

You don't need a proxy, and nothing is intercepted. It's just routing.

## Moving a link that's already in a browser

Links you click inside a browser stay in that browser. To send one
elsewhere, Waypoint also opens `waypoint:<url>` links. Make a bookmark
with one of these as its address:

**Open this page elsewhere**

```
javascript:location.href='waypoint:'+location.href
```

**Open the next link I click elsewhere**

```
javascript:(()=>{addEventListener('click',e=>{const a=e.target.closest('a[href]');if(!a)return;e.preventDefault();e.stopImmediatePropagation();location.href='waypoint:'+a.href},{capture:true,once:true})})()
```

The browser asks once whether to open Waypoint; tick *Always allow*. The
usual rules apply, then the picker.

## Tray icon (optional)

<img src="docs/screenshots/settings.png" alt="Settings: Tray and Updates" width="480" align="right">

By default nothing runs in the background. If you'd like an icon anyway,
turn on **Settings → General → Keep in tray**. Waypoint then starts at
login and adds an icon to the notification area, menu bar or panel, with
these items:

- **Open link from clipboard**: shows the picker for a link you copied.
- **Settings…**
- **Quit Waypoint**

The icon costs about 4 MB. On macOS it also receives links directly, so
they open a little faster. On Windows and Linux each link still starts its
own short-lived Waypoint, so the icon doesn't change the speed. Turn the
switch off and the icon and its login item are gone. On GNOME, the icon
needs the AppIndicator extension.

<br clear="right">

## Updates

Waypoint checks GitHub for a new release once a day, quietly, and tells
you in Settings (and in the tray menu). **Nothing is installed until you
click Update.** It then downloads the release and checks its SHA-256
against the release's `SHA256SUMS`. Next it installs: the setup runs
silently, or the portable exe, the macOS app or the Linux binary is
replaced. Waypoint then restarts.

- You can turn the daily check off in Settings → General → Updates, or
  check by hand there or with `waypoint --check-update`.
- The Microsoft Store version is updated by the Store.
- A `.deb` install is updated by your package manager. For that one,
  Waypoint opens the release page instead.

Downloads come only from this repository's releases, over HTTPS, through
your system's own `curl`.

## Browsers it finds

Waypoint finds these browsers, with all their profiles (name, account
e-mail, picture and colour):

- Chrome, Edge, Brave, Vivaldi, Yandex, Opera, Opera GX, Chromium and Arc.
- Firefox (also ESR, and the Microsoft Store build), Firefox Developer
  Edition, Firefox Nightly, LibreWolf, Waterfox, Floorp and Zen. A Firefox
  profile signed in to a Mozilla account shows its e-mail, and the default
  profile goes by it.
- Safari and Orion on macOS.
- On Windows, any browser from the Microsoft Store, and anything else
  registered as a browser.
- Linux Flatpaks.

To add any other program, use Settings → General → Other browsers (`{url}`
places the link in its arguments).

## Command line

```
waypoint                               Settings (the welcome the first time)
waypoint <url>                         route a link (what the OS runs)
waypoint --pick <url> [--source <app>] always show the picker
waypoint --settings                    Settings
waypoint --welcome                     the welcome again
waypoint --register | --unregister     become / stop being the default browser
waypoint --tray                        the tray icon (when Keep in tray is on)
waypoint --check-update                is a newer version out?
```

## Where settings live

Everything is in one file, saved as you change it:

- Windows: `%APPDATA%\Waypoint\config.json`
- macOS: `~/Library/Application Support/Waypoint/config.json`
- Linux: `~/.config/Waypoint/config.json`

```json
{
  "defaultTarget": null,
  "rules": [
    { "kind": "domain", "pattern": "atlassian.net", "target": "chrome:Profile 1", "enabled": true },
    { "kind": "startsWith", "pattern": "github.com/acme", "target": "chrome:Profile 2", "enabled": true },
    { "kind": "source", "pattern": "kiro", "target": "chrome:Profile 1", "enabled": true,
      "routeAll": true, "routeMinutes": 2 }
  ],
  "unwrapLinks": true,
  "pickerSize": "medium",
  "pickerGroup": "browser",
  "newLine": ["Edge", "Firefox"],
  "keepInTray": false,
  "autoUpdate": true,
  "theme": "system"
}
```

Rule kinds:

- `domain`: the host or any subdomain.
- `contains`, `startsWith`, `endsWith`: part of the URL.
- `wildcard`: `*` and `?` over the URL.
- `regex`: case-insensitive.
- `source`: the app's name, `*` allowed.

Each rule can also have `routeAll` (after it opens a link, route every
link from the same app to its profile too) for `routeMinutes`.

## Privacy

Waypoint sends nothing anywhere. The only network request it makes itself
is the daily update check to GitHub, which you can turn off. Links go
straight from your app to your browser.

## Build

Rust 1.89 or newer. There are no crates besides the `windows` bindings.

```
cargo build --release
```

- Linux needs the X11 and Xrandr development headers.
- macOS: `packaging/macos/bundle.sh` makes `Waypoint.app`, and
  `packaging/macos/package.sh` the zip and dmg.
- Packages: `packaging/linux/` builds the tarball and deb, and
  `packaging/windows/` the NSIS installer and MSIX.
- CI builds all of them on every push, and a `v*` tag publishes a release
  (`.github/workflows/`).

## Translations

Every string the app shows lives in `lang/`, one file per language
(`en.txt` is the source). Besides English they're machine translated, so
corrections are very welcome: edit the line in the language's file and
send a pull request. A translation whose `{placeholders}` don't match
English's is left out at build time, and English shows instead.

## More cool apps?

Check out [powernapps.net](https://powernapps.net/r/waypoint).
Also by me: [Rustshot](https://github.com/nappsllc/rustshot), tiny
screenshots, editing and video capture.

## License

Apache-2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE)). The window and drawing
kit comes from [Rustshot](https://github.com/nappsllc/rustshot)
(Apache-2.0). The Inter font (SIL OFL 1.1) and Lucide icons (ISC) are
under their own licenses: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
