//! The Linux tray icon: a StatusNotifierItem (`sni`) on the session bus,
//! run on the main thread of `waypoint --tray` (from Rustshot's tray).
//!
//! The item registers with `org.kde.StatusNotifierWatcher` and again
//! whenever a watcher appears (the panel restarted). No watcher (GNOME
//! without the AppIndicator extension): no icon, said once on stderr; the
//! process stays so the icon shows once a watcher starts. A broken
//! connection is made again.

use crate::anyhow::Result;
use crate::dbus::{self, Bus, Conn, Kind};
use crate::sni::{self, Ask, Sni, View};
use crate::tray;
use std::time::{Duration, Instant};

/// How long one wait for the bus lasts.
const TICK: Duration = Duration::from_millis(250);
/// Before connecting again after the connection broke.
const RECONNECT: Duration = Duration::from_secs(5);

pub fn run() {
    let mut told = false;
    while tray::wanted() {
        let conn = match Conn::session() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("waypoint: no tray icon: {e}");
                return;
            }
        };
        match session(conn, &mut told) {
            Ok(()) => return,
            Err(e) => eprintln!("waypoint: tray: {e}; connecting again"),
        }
        std::thread::sleep(RECONNECT);
    }
}

/// Serve the item on `c` until the setting goes off (`Ok`) or the
/// connection breaks (`Err`).
fn session(mut c: Conn, told: &mut bool) -> Result<()> {
    dbus::add_match(&mut c, &sni::watcher_rule())?;
    let mut sni = Sni::new(View::current());
    let name = sni::claim_name(&mut c, &sni::item_name(std::process::id()));
    let mut register = true;
    let mut checked = Instant::now();
    loop {
        if register {
            register = false;
            match sni::register(&mut c, &name) {
                Ok(true) => *told = false,
                Ok(false) if !*told => {
                    *told = true;
                    eprintln!("waypoint: no tray on this desktop (no StatusNotifierWatcher); the icon shows once one starts");
                }
                Ok(false) => {}
                Err(e) => eprintln!("waypoint: tray: could not register the icon: {e}"),
            }
        }
        if let Some(m) = c.wait_any(TICK)? {
            match m.kind {
                Kind::Call => {
                    // The menu as it is when it opens (the clipboard changes).
                    if m.path.as_deref() == Some(sni::MENU_PATH) {
                        for s in sni.update(View::current()) {
                            c.send(s)?;
                        }
                    }
                    let (reply, ask) = sni.handle(&m);
                    if let Some(r) = reply {
                        c.send(r)?;
                    }
                    match ask {
                        Some(Ask::Activate) => tray::click(),
                        Some(Ask::Item(item)) => tray::activate(item),
                        None => {}
                    }
                }
                Kind::Signal => {
                    if let Some(appeared) = sni::watcher_change(&m) {
                        register = appeared;
                    }
                }
                _ => {}
            }
        }
        if checked.elapsed() >= tray::POLL || tray::quitting() {
            checked = Instant::now();
            if !tray::wanted() {
                sni::release_name(&mut c, &name);
                return Ok(());
            }
        }
    }
}
