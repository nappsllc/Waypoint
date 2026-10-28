# BrowserProfiler

Open every link in the right browser **and profile**: work links in the
work Chrome profile, a client's tools in theirs, everything else wherever
you pick. A tiny, dependency-free app for Windows, macOS and Linux, in the
spirit of Browser Tamer.

- **Rules first.** Sites (domain, wildcard, contains, regex) and the app
  the link came from (Outlook, Slack, Kiro, Cursor, Mabl…) send links to a
  profile without asking.
- **A picker otherwise.** One window with your browsers and profiles: click,
  press 1–9, or use the arrows and Enter. Tick "Remember the choice for
  github.com / Outlook" to make a rule on the spot.
- **Sign-ins stay together.** When an app starts a login (Kiro: kiro.dev →
  Microsoft → AWS → `localhost` callback; Mabl: Microsoft → Okta), the whole
  chain happens in one tab of the profile you chose. If the app opens another
  login link a moment later, it follows the same profile.
- **Clean links.** Outlook Safe Links and Google, Facebook, YouTube and Slack
  redirects are unwrapped before routing.
- **Tiny.** No toolkit and no runtime dependencies besides the OS: the UI is
  drawn by Rustshot's own small window and control kit. About 1 MB, under
  10 MB of memory, and nothing runs in the background: the app starts for a
  link and exits.

## How it works

BrowserProfiler registers as your default browser. When any app opens a
link, the OS starts BrowserProfiler with it:

1. The link is unwrapped (Safe Links and the like).
2. **Site rules**, top to bottom: the first match wins.
3. **App rules**: the app that opened the link (the foreground window on
   Windows, the Apple Event's sender on macOS, the parent process on Linux).
4. **Sign-in follow**: a login page or `localhost` callback from the same app
   within a few minutes goes to the profile used just before.
5. The **fallback** profile, if you set one.
6. Otherwise, the **picker**. Hold **Shift** while clicking a link to always
   get the picker.

The link is passed to the browser byte for byte (OAuth `state` and
signatures intact), and only `http`, `https` and `file` links are accepted.

Links you click *inside* a browser stay in that browser. To move one, hand
it over with the `browserprofiler:` link (below).

## Moving a link from the browser

BrowserProfiler also handles `browserprofiler:<url>`. Make a bookmark with
one of these as its address:

**Open this page elsewhere**

```
javascript:location.href='browserprofiler:'+location.href
```

**Open the next link I click elsewhere**

```
javascript:(()=>{addEventListener('click',e=>{const a=e.target.closest('a[href]');if(!a)return;e.preventDefault();e.stopImmediatePropagation();location.href='browserprofiler:'+a.href},{capture:true,once:true})})()
```

The browser asks once whether to open BrowserProfiler; tick "Always allow".
The usual rules apply, then the picker.

## Install

Download the build for your OS from Releases, or build it (below).

- **Windows:** put `BrowserProfiler.exe` somewhere permanent, run
  `BrowserProfiler.exe --register`, then pick BrowserProfiler in the
  Default apps page that opens. Or open Settings and click *Make default*.
- **macOS:** move `BrowserProfiler.app` to Applications, open it, and click
  *Make default* in Settings (confirm macOS's dialog).
- **Linux:** put `browserprofiler` on your PATH and run
  `browserprofiler --register` (xdg-utils). `--unregister` restores the
  previous default browser.

Run it with no arguments for Settings.

```
browserprofiler <url>                         route a link (what the OS runs)
browserprofiler --pick <url> [--source <app>] always show the picker
browserprofiler --settings                    Settings
browserprofiler --register | --unregister     become / stop being the default browser
```

## Browsers found

Chrome, Edge, Brave, Vivaldi, Opera, Opera GX, Chromium and Arc with all
their profiles (name, account e-mail and profile colour); Firefox, Firefox
Developer Edition, LibreWolf, Waterfox, Floorp and Zen with their profiles;
Safari and Orion on macOS; and on Windows anything else registered as a
browser. Add any other program
under Settings → General → Other browsers (`{url}` places the link in its
arguments).

## Settings

Everything is in one file, saved as you change it:

- Windows: `%APPDATA%\BrowserProfiler\config.json`
- macOS: `~/Library/Application Support/BrowserProfiler/config.json`
- Linux: `~/.config/BrowserProfiler/config.json`

```json
{
  "defaultTarget": null,
  "rules": [
    { "kind": "domain", "pattern": "atlassian.net", "target": "chrome:Profile 1", "enabled": true },
    { "kind": "source", "pattern": "outlook", "target": "chrome:Profile 1", "enabled": true }
  ],
  "followLogin": true,
  "followMinutes": 5,
  "unwrapLinks": true,
  "theme": "system"
}
```

Rule kinds: `domain` (the host or any subdomain), `wildcard` (`*` and `?`
over the URL), `contains`, `regex` (case-insensitive) and `source` (the app's
name, `*` allowed).

## Build

Rust 1.88 or newer.

```
cargo build --release
```

- Linux needs the X11 and Xrandr development headers.
- macOS: `packaging/macos/bundle.sh` makes `target/BrowserProfiler.app`.
- Windows: the icon and version info are embedded when `rc.exe` (Windows SDK)
  is found.

## License

Apache-2.0. The window and drawing kit comes from
[Rustshot](https://github.com/nappsllc/rustshot) (Apache-2.0). The Inter font
and Lucide icons are under their own licenses: see `NOTICE` and
`THIRD_PARTY_NOTICES.md`.
