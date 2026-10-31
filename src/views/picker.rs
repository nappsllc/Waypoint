//! The profile picker: the link, a tile per browser profile (the
//! browser's icon with the profile's picture, its name and e-mail), grouped
//! by browser or A to Z; click, 1–9, or arrows and Enter. Below: Add rule
//! (a rule built in place), Copy link and Settings as icons.

use super::*;
use crate::config::{self, Config, Rule, RuleKind};
use crate::ui::controls::wrap;
use crate::ui::{KeyIn, TextState};
use crate::wind::key;
use std::time::Instant;

const PAD: f32 = 18.0;
const HEAD_H: f32 = 60.0;
const GROUP_H: f32 = 30.0;
const GAP: f32 = 10.0;
const FOOT_H: f32 = 52.0;
const CTL: f32 = 28.0;
const GROUPS: [(&str, Key); 2] = [("browser", key!("common.by_browser")), ("name", key!("common.a_to_z"))];

/// Tile width, height and icon size for a picker size.
fn tile_of(size: &str) -> (f32, f32, f32) {
    match size {
        "small" => (96.0, 104.0, 40.0),
        "large" => (144.0, 156.0, 72.0),
        _ => (118.0, 128.0, 54.0),
    }
}

/// The narrowest the picker gets: room for the header's controls.
const MIN_W: f32 = 480.0;

/// Window width for `cols` tiles `tw` wide.
fn width_for(cols: usize, tw: f32) -> f32 {
    (2.0 * PAD + cols as f32 * (tw + GAP) - GAP).max(MIN_W)
}

/// Where tiles go: groups of tiles flowed into a number of columns.
struct Flow {
    /// Each group's heading, at its first tile's x.
    heads: Vec<(f32, f32)>,
    /// Each group's tiles.
    tiles: Vec<Vec<FRect>>,
    /// The grid's height (no gap below the last row).
    height: f32,
    /// Rows of tiles.
    rows: usize,
}

/// `groups` (each one's tile count and whether it starts a new line) in
/// `cols` columns of `tw`x`th` tiles, a heading over each group when
/// `heads`. Groups flow like words: one that fits in what is left of the
/// line goes beside the one before it; a longer one, or one that asks to,
/// starts a line, and a group longer than the line wraps under its heading.
fn flow(groups: &[(usize, bool)], cols: usize, tw: f32, th: f32, heads: bool) -> Flow {
    let cols = cols.max(1);
    let mut f = Flow { heads: Vec::new(), tiles: Vec::new(), height: 0.0, rows: 0 };
    let (mut y, mut col) = (0.0f32, 0usize);
    let line_h = |rows: usize| (if heads { GROUP_H } else { 0.0 }) + rows as f32 * (th + GAP);
    let (mut cur_h, mut cur_rows) = (0.0f32, 0usize);
    for &(len, new_line) in groups {
        if col > 0 && (new_line || col + len > cols) {
            y += cur_h;
            f.rows += cur_rows;
            (col, cur_h, cur_rows) = (0, 0.0, 0);
        }
        let x0 = col as f32 * (tw + GAP);
        f.heads.push((x0, y));
        let ty = y + if heads { GROUP_H } else { 0.0 };
        let span = if col == 0 { cols } else { cols - col };
        f.tiles.push(
            (0..len)
                .map(|k| FRect { x: x0 + (k % span) as f32 * (tw + GAP), y: ty + (k / span) as f32 * (th + GAP), w: tw, h: th })
                .collect(),
        );
        let rows = len.div_ceil(span);
        cur_h = cur_h.max(line_h(rows));
        cur_rows = cur_rows.max(rows);
        col += len.min(span);
        if rows > 1 || col >= cols {
            y += cur_h;
            f.rows += cur_rows;
            (col, cur_h, cur_rows) = (0, 0.0, 0);
        }
    }
    f.height = (y + cur_h - GAP).max(0.0);
    f.rows += cur_rows;
    f
}

/// The most tiles on one line: the longest run between new lines.
fn widest(groups: &[(usize, bool)]) -> usize {
    let (mut most, mut run) = (0, 0);
    for &(len, new_line) in groups {
        if new_line {
            run = 0;
        }
        run += len;
        most = most.max(run);
    }
    most.max(1)
}

/// Columns for `groups` of `tw`x`th` tiles when the user has not sized the
/// picker: each line in one row while that stays within `half` (half the
/// display's width), else the narrowest grid with at most twice the rows
/// (7 = 4 + 3); if even that is wider, as many as fit.
fn default_cols(groups: &[(usize, bool)], tw: f32, th: f32, heads: bool, half: f32) -> usize {
    let m = widest(groups);
    if width_for(m, tw) <= half {
        return m;
    }
    let most = 2 * flow(groups, m, tw, th, heads).rows;
    let two = (1..=m).find(|&c| flow(groups, c, tw, th, heads).rows <= most).unwrap_or(m);
    if width_for(two, tw) <= half {
        return two;
    }
    (((half - 2.0 * PAD + GAP) / (tw + GAP)).floor() as usize).clamp(1, two)
}

/// Columns for a picker the user dragged to `w` wide (`None`: the width
/// was not dragged) with `view_h` for the grid (`None`: nor the height):
/// whole tiles only (a tile partly in view does not count). A dragged width
/// keeps the columns it shows even if the last row is short (8 tiles 7
/// wide: 7 + 1); a dragged height alone takes the narrowest grid whose
/// rows it holds whole (8 tiles in two rows: 4 + 4).
fn snap_cols(groups: &[(usize, bool)], w: Option<f32>, view_h: Option<f32>, tw: f32, th: f32, heads: bool) -> usize {
    let m = widest(groups);
    let fit_cols = w.map_or(m, |w| (((w - 2.0 * PAD + GAP) / (tw + GAP)).floor() as usize).clamp(1, m));
    let by_rows = view_h.map_or(m, |v| (1..=m).find(|&c| flow(groups, c, tw, th, heads).height <= v + 0.5).unwrap_or(m));
    if w.is_some() { fit_cols.min(by_rows) } else { by_rows }
}

/// What the grid shows, in content coordinates (y from the grid's top).
enum Item {
    /// A browser's heading: the first target of the group (for its icon).
    Head { x: f32, y: f32, t: usize },
    /// Target `t`, the `n`th tile in order.
    Tile { r: FRect, t: usize, n: usize },
}

/// The "Add rule" sheet.
struct Sheet {
    kind: usize,
    pattern: TextState,
    target: usize,
    /// Then route all links from the same app to the profile for a while
    /// (the rule's `route_all`).
    route_all: bool,
}

struct Picker {
    url: String,
    host: String,
    source: Option<String>,
    targets: Vec<Target>,
    cfg: Config,
    /// Targets in tile order.
    order: Vec<usize>,
    items: Vec<Item>,
    content_h: f32,
    /// Position in `order`.
    sel: usize,
    scroll: f32,
    view_h: f32,
    th: Theme,
    pics: Pics,
    sheet: Option<Sheet>,
    chosen: Option<usize>,
    cancel: bool,
    settings: bool,
    copied: Option<Instant>,
    error: Option<String>,
    focus_next: Option<&'static str>,
    w: f32,
    h: f32,
    /// The columns the tiles were laid out for.
    cols_at: usize,
    /// The columns before the window opens (see [`default_cols`]).
    start_cols: usize,
    /// The display's work area (logical px), which the window stays within.
    screen: (f32, f32),
    /// The window's size before the drag (as opened, or as last snapped).
    settled: (f32, f32),
    /// The New rule sheet's height (logical px) as last drawn.
    sheet_h: f32,
    /// The window's size when the sheet opened (it may grow for it): the
    /// size to keep, not the grown one.
    before_sheet: Option<(f32, f32)>,
}

impl Picker {
    fn tile(&self) -> (f32, f32, f32) {
        tile_of(&self.cfg.picker_size)
    }

    fn by_name(&self) -> bool {
        self.cfg.picker_group == "name"
    }

    /// As many columns as the window holds; before it opens, the default
    /// (one row, or two equal ones past half the display's width).
    fn cols(&self) -> usize {
        if self.w > 0.0 {
            let tw = self.tile().0;
            return (((self.w - 2.0 * PAD + GAP) / (tw + GAP)).floor() as usize).max(1);
        }
        self.start_cols
    }

    /// Lay the tiles out for the current grouping.
    /// The tiles' groups in order: one per browser, or all A to Z.
    fn groups(&self) -> Vec<(String, Vec<usize>)> {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        if self.by_name() {
            let mut all: Vec<usize> = (0..self.targets.len()).collect();
            all.sort_by_key(|&i| display_name(&self.targets[i]).to_lowercase());
            groups.push((String::new(), all));
        } else {
            for (i, t) in self.targets.iter().enumerate() {
                match groups.iter_mut().find(|g| g.0 == t.browser) {
                    Some(g) => g.1.push(i),
                    None => groups.push((t.browser.clone(), vec![i])),
                }
            }
        }
        groups
    }

    /// Each group's tile count, and whether it starts a new line.
    fn group_sizes(&self) -> Vec<(usize, bool)> {
        let by_name = self.by_name();
        self.groups().iter().map(|(b, l)| (l.len(), !by_name && self.cfg.new_line.contains(b))).collect()
    }

    /// Lay the tiles out for the current grouping.
    fn layout(&mut self) {
        let (tw, th, _) = self.tile();
        let groups = self.groups();
        let heads = !self.by_name();
        let f = flow(&self.group_sizes(), self.cols(), tw, th, heads);
        let keep = self.order.get(self.sel).copied();
        self.items.clear();
        self.order.clear();
        for (g, (_, list)) in groups.iter().enumerate() {
            if heads {
                let (x, y) = f.heads[g];
                self.items.push(Item::Head { x, y, t: list[0] });
            }
            for (k, &t) in list.iter().enumerate() {
                self.items.push(Item::Tile { r: f.tiles[g][k], t, n: self.order.len() });
                self.order.push(t);
            }
        }
        self.content_h = f.height;
        self.sel = keep.and_then(|t| self.order.iter().position(|&o| o == t)).unwrap_or(0);
    }

    fn tile_rect(&self, n: usize) -> Option<FRect> {
        self.items.iter().find_map(|it| match it {
            Item::Tile { r, n: m, .. } if *m == n => Some(*r),
            _ => None,
        })
    }

    /// Select the `n`th tile and scroll it into view.
    fn select(&mut self, n: usize) {
        if self.order.is_empty() {
            return;
        }
        self.sel = n.min(self.order.len() - 1);
        if let Some(r) = self.tile_rect(self.sel) {
            if r.y < self.scroll {
                self.scroll = (r.y - GROUP_H).max(0.0);
            } else if r.y1() > self.scroll + self.view_h {
                self.scroll = r.y1() - self.view_h;
            }
        }
    }

    /// The tile above or below the selected one, nearest in x.
    fn step_row(&mut self, down: bool) {
        let Some(cur) = self.tile_rect(self.sel) else {
            return;
        };
        let cx = cur.x + cur.w / 2.0;
        let mut best: Option<(f32, f32, usize)> = None;
        for it in &self.items {
            let Item::Tile { r, n, .. } = it else {
                continue;
            };
            let dy = if down { r.y - cur.y } else { cur.y - r.y };
            if dy <= 1.0 {
                continue;
            }
            let dx = (r.x + r.w / 2.0 - cx).abs();
            if best.is_none_or(|(by, bx, _)| dy < by - 1.0 || ((dy - by).abs() <= 1.0 && dx < bx)) {
                best = Some((dy, dx, *n));
            }
        }
        if let Some((_, _, n)) = best {
            self.select(n);
        }
    }

    /// Add `rule` first (the newest choice wins), replacing one just like it.
    fn add_rule(&mut self, rule: Rule) {
        let mut cfg = config::load();
        cfg.rules.retain(|r| !(r.kind == rule.kind && r.pattern.eq_ignore_ascii_case(&rule.pattern) && r.target == rule.target));
        cfg.rules.insert(0, rule);
        if let Err(e) = config::save(&cfg) {
            self.error = Some(tr!("picker.save_failed", error = e));
        }
    }

    /// Open the link in target `t`; the window closes when it started.
    fn open(&mut self, t: usize) {
        if self.chosen.is_some() {
            return;
        }
        let Some(target) = self.targets.get(t).cloned() else {
            return;
        };
        match crate::launch::open(&target, &self.url) {
            Ok(()) => {
                // An app rule that routes all links: the series goes on in the
                // profile picked for it.
                let (follow, rule) = crate::router::routing_for_pick(&self.cfg, &self.url, self.source.as_deref());
                config::remember_last(&target.id, self.source.as_deref(), follow, rule);
                self.chosen = Some(t);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// What a new rule of `kind` would say for this link.
    fn suggest(&self, kind: RuleKind) -> String {
        let site = site_of(&self.host);
        let bare = {
            let u = self.url.split(['?', '#']).next().unwrap_or(&self.url);
            let u = u.split_once("://").map_or(u, |(_, r)| r);
            u.strip_prefix("www.").unwrap_or(u).trim_end_matches('/').to_string()
        };
        match kind {
            RuleKind::Domain | RuleKind::Contains | RuleKind::EndsWith => site,
            RuleKind::StartsWith => bare,
            RuleKind::Wildcard => format!("{site}/*"),
            RuleKind::Regex => format!("^https?://([a-z0-9-]+\\.)*{}/", site.replace('.', "\\.")),
            RuleKind::Source => self.source.as_deref().map(crate::router::app_name).unwrap_or_default(),
        }
    }

    fn open_sheet(&mut self) {
        let kind = 0;
        let pattern = TextState::new(&self.suggest(RuleKind::ALL[kind]));
        let target = self.order.get(self.sel).copied().unwrap_or(0);
        self.sheet = Some(Sheet { kind, pattern, target, route_all: false });
        self.before_sheet.get_or_insert((self.w, self.h));
        self.focus_next = Some("rule_pattern");
    }
}

/// Where the link's host (`hw` wide) and the rest of it (`rw`) go, from
/// `x` on. A link reads left to right in every language: a right-to-left
/// frame is drawn mirrored, so there the rest comes first and the host
/// after it, and the flip puts the host back on the left.
pub(super) fn link_runs(x: f32, hw: f32, rw: f32, rtl: bool) -> (f32, f32) {
    if rtl { (x + rw, x) } else { (x, x + hw) }
}

/// The host without a leading `www.` (what a site rule names).
fn site_of(host: &str) -> String {
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

impl Page for Picker {
    fn theme(&self) -> Theme {
        self.th
    }

    fn paint(&mut self, ui: &mut Ui, (w, h): (f32, f32)) {
        let tok = compact(ui);
        self.w = w;
        self.h = h;
        // Back at the size it had before the sheet grew it.
        if self.sheet.is_none() && self.before_sheet.is_some_and(|(bw, bh)| (bw - w).abs() < 1.0 && (bh - h).abs() < 1.0) {
            self.before_sheet = None;
        }
        // The window was resized: the grid follows.
        self.view_h = (h - HEAD_H - 8.0 - FOOT_H).max(40.0);
        if self.cols() != self.cols_at {
            self.cols_at = self.cols();
            self.layout();
            let s = self.sel;
            self.select(s);
        }
        self.scroll = self.scroll.clamp(0.0, (self.content_h - self.view_h).max(0.0));
        if let Some(id) = self.focus_next.take() {
            ui.focus.focus(id);
        }
        ui.enabled = self.sheet.is_none();
        fill_rect(ui, FRect { x: 0.0, y: 0.0, w, h }, tok.win);
        let inner = w - 2.0 * PAD;
        if self.targets.is_empty() {
            ui.text_at(12.5, tr!("picker.no_browsers"), ui.px(PAD), ui.px(HEAD_H + 20.0), tok.tx2, false);
        }

        // Keys: arrows, 1–9, Ctrl+C; Enter and Esc come back through `after`.
        if self.sheet.is_none() {
            for ev in &ui.input.keys.clone() {
                match *ev {
                    KeyIn::Key { vk, mods } if !mods.ctrl && !mods.alt => match vk {
                        key::LEFT => self.select(self.sel.saturating_sub(1)),
                        key::RIGHT => self.select(self.sel + 1),
                        key::UP => self.step_row(false),
                        key::DOWN => self.step_row(true),
                        key::HOME => self.select(0),
                        key::END => self.select(usize::MAX),
                        _ => {}
                    },
                    // Ctrl+C (Cmd+C): copy the link.
                    KeyIn::Key { vk: 0x43, mods } if mods.ctrl && !mods.alt => {
                        let _ = crate::clip::set_text(&self.url);
                        self.copied = Some(Instant::now());
                    }
                    KeyIn::Text(c @ '1'..='9') => {
                        let n = c as usize - '1' as usize;
                        if let Some(&t) = self.order.get(n) {
                            self.open(t);
                        }
                    }
                    _ => {}
                }
            }
        }

        // The tiles.
        let (_, _, icon) = self.tile();
        let grid_w = self.cols() as f32 * (self.tile().0 + GAP) - GAP;
        let gx = ((w - grid_w) / 2.0).round();
        let view = FRect { x: 0.0, y: HEAD_H, w, h: self.view_h };
        let max = (self.content_h - self.view_h).max(0.0);
        if ui.input.wheel != 0 && !ui.focus.list_open() && hovered(ui, view) {
            self.scroll -= ui.input.wheel as f32 / 120.0 * 48.0;
        }
        self.scroll = self.scroll.clamp(0.0, max);
        let oy = HEAD_H - self.scroll;
        let saved_clip = ui.input_clip;
        ui.input_clip = Some(phys(ui, view));
        let mut click = None;
        let mut hover_sel = None;
        let items = std::mem::take(&mut self.items);
        for it in &items {
            match *it {
                Item::Head { x, y, t } => {
                    let y = oy + y;
                    if y + GROUP_H < view.y || y > view.y1() {
                        continue;
                    }
                    let tg = &self.targets[t];
                    let x = gx + x + 4.0;
                    browser_icon(ui, &mut self.pics, tg, x, y + 6.0, 16.0);
                    let name = ui.fit_text(12.0, &tg.browser, grid_w - (x - gx) - 24.0);
                    ui.text_at(12.0, &name, ui.px(x + 22.0), ui.px(y + 14.0), tok.tx2, true);
                }
                Item::Tile { r, t, n } => {
                    let r = FRect { x: gx + r.x, y: oy + r.y, ..r };
                    if r.y1() < view.y || r.y > view.y1() {
                        continue;
                    }
                    let hov = hovered(ui, r);
                    if hov && ui.input.moved {
                        hover_sel = Some(n);
                    }
                    if self.sel == n {
                        fill_rounded(ui, r, 10.0, tok.acbg);
                        let p = phys(ui, r);
                        ui.fb.stroke_rounded(p, ui.px(10.0), ui.px(1.0), tok.acrg);
                    } else if hov {
                        fill_rounded(ui, r, 10.0, tok.hv);
                    }
                    if pressed(ui, r) {
                        click = Some(t);
                    }
                    self.paint_tile(ui, &tok, r, t, n, icon);
                }
            }
        }
        self.items = items;
        ui.input_clip = saved_clip;
        if let Some(n) = hover_sel {
            self.sel = n;
        }
        // The edges of a scrolled grid.
        if max > 0.0 {
            let th = view.h * view.h / self.content_h;
            let ty = view.y + (view.h - th) * self.scroll / max;
            fill_rounded(ui, FRect { x: w - 6.0, y: ty, w: 3.0, h: th }, 1.5, tok.bd);
        }
        // The header and everything below the grid cover tiles scrolled
        // past its edges.
        let below = HEAD_H + self.view_h;
        fill_rect(ui, FRect { x: 0.0, y: below, w, h: h - below }, tok.win);
        fill_rect(ui, FRect { x: 0.0, y: 0.0, w, h: HEAD_H - 4.0 }, tok.win);
        // One line: the app's icon and name, the link (its host stronger),
        // and the grouping at the right.
        let gl: Vec<&str> = GROUPS.iter().map(|g| g.1.get()).collect();
        let gw = ui.seg_width(&gl);
        let cy = PAD + CTL / 2.0 - 4.0;
        let mut x = PAD;
        let end = w - PAD - gw - 16.0;
        let d = 20.0;
        let px = ui.px(d) as u32;
        let app_img = self.source.as_deref().and_then(|a| self.pics.app(a, px)).cloned();
        match app_img {
            Some(img) => blit(ui, &img, ui.px(x), ui.px(cy - d / 2.0), false),
            None => {
                let s = ui.px(18.0);
                let (ix, iy) = (ui.px(x + 1.0), ui.px(cy) - s / 2.0);
                crate::icon_path::draw_icon(&mut ui.fb, "link", ix, iy, s, tok.tx2);
            }
        }
        x += d + 8.0;
        if let Some(app) = &self.source {
            let mut name = crate::router::app_label(app);
            // Linux gives the program's file name: "thunderbird" → "Thunderbird".
            if !name.chars().any(char::is_uppercase)
                && let Some(c) = name.chars().next()
            {
                name = c.to_uppercase().chain(name.chars().skip(1)).collect();
            }
            let name = ui.fit_text(12.5, &name, ((end - x) * 0.4).max(40.0));
            let (nx, ny) = (ui.px(x), ui.px(cy));
            ui.text_at(12.5, &name, nx, ny, tok.tx2, false);
            x += ui.text_w(12.5, &name) + 6.0;
            let (dx, dy) = (ui.px(x), ui.px(cy));
            ui.text_at(12.5, "\u{00b7}", dx, dy, tok.tx3, false);
            x += ui.text_w(12.5, "\u{00b7}") + 6.0;
        }
        let bare = self.url.split_once("://").map_or(self.url.as_str(), |(_, r)| r);
        let (host, rest) = match bare.find('/') {
            Some(i) if !self.host.is_empty() => bare.split_at(i),
            _ => (bare, ""),
        };
        let host = ui.fit_text(12.5, host, (end - x).max(20.0));
        let hw = ui.text_w(12.5, &host) + 0.5;
        let rest = if !rest.is_empty() && end - x - hw > 24.0 { ui.fit_text(12.5, rest, end - x - hw) } else { String::new() };
        let (hx, rx) = link_runs(x, hw, ui.text_w(12.5, &rest), crate::i18n::is_rtl());
        ui.text_at(12.5, &host, ui.px(hx), ui.px(cy), tok.tx, true);
        if !rest.is_empty() {
            ui.text_at(12.5, &rest, ui.px(rx), ui.px(cy), tok.tx3, false);
        }
        let mut g = GROUPS.iter().position(|g| g.0 == self.cfg.picker_group).unwrap_or(0);
        ui.area(FRect { x: w - PAD - gw, y: cy - CTL / 2.0, w: gw, h: CTL }, |ui| {
            ui.seg("group", &gl, &mut g, &tok);
        });
        if GROUPS[g].0 != self.cfg.picker_group {
            self.cfg.picker_group = GROUPS[g].0.into();
            let mut c = config::load();
            c.picker_group = self.cfg.picker_group.clone();
            let _ = config::save(&c);
            self.layout();
            self.scroll = 0.0;
            let s = self.sel;
            self.select(s);
        }

        if let Some(t) = click {
            self.open(t);
        }


        // Footer.
        let fy = h - FOOT_H;
        line(ui, 0.0, fy, w, 1.0, tok.sep);
        let bar = FRect { x: PAD, y: fy + (FOOT_H - CTL) / 2.0, w: inner, h: CTL };
        let copied = self.copied.is_some_and(|t| t.elapsed().as_millis() < 1500);
        ui.area(bar, |ui| {
            ui.lay.gap = 14.0;
            ui.row(|ui| {
                ui.lay.gap = 6.0;
                let icon = if copied { "check" } else { "copy" };
                if ui.width(CTL).cbutton("copy", "", Some(icon), false, &tok) {
                    let _ = crate::clip::set_text(&self.url);
                    self.copied = Some(Instant::now());
                }
                if ui.width(CTL).cbutton("settings", "", Some("set-sliders"), false, &tok) {
                    self.settings = true;
                    // Settings starts once the picker has closed, when it is
                    // no longer in front to hand the focus on.
                    #[cfg(windows)]
                    crate::platform::allow_foreground();
                }
            })
        });
        let mut open_sel = false;
        let mut add = false;
        let mut hint_end = bar.x;
        ui.area(bar, |ui| {
            ui.lay.gap = 8.0;
            ui.row_rtl(|ui| {
                let on = ui.enabled;
                ui.enabled = on && !self.targets.is_empty();
                if ui.width(button_w(ui, tr!("common.open"), 72.0)).cbutton("open", tr!("common.open"), None, true, &tok) {
                    open_sel = true;
                }
                ui.enabled = on;
                if ui.width(button_w(ui, tr!("common.cancel"), 72.0)).cbutton("cancel", tr!("common.cancel"), None, false, &tok) {
                    self.cancel = true;
                }
                ui.enabled = on && !self.targets.is_empty();
                add = ui.cbutton("add_rule", tr!("picker.add_rule"), Some("plus"), false, &tok);
                ui.enabled = on;
                hint_end = bar.x + ui.row_free() - 12.0;
            })
        });
        // [Shift] + click a link to always get this picker: right against
        // Add rule, and only where it fits whole beside the icon buttons.
        let (key, hint) = (tr!("picker.shift_key"), tr!("picker.shift_hint"));
        let (cap_w, plus_w) = (ui.text_w(10.5, key) + 10.0, ui.text_w(11.0, " + "));
        let hint_w = cap_w + plus_w + ui.text_w(11.0, hint);
        let hint_x = hint_end - hint_w;
        if hint_x >= bar.x + 2.0 * CTL + 6.0 + 14.0 {
            let cy = bar.y + CTL / 2.0;
            let cap = FRect { x: hint_x, y: cy - 9.0, w: cap_w, h: 18.0 };
            let pc = phys(ui, cap);
            ui.fb.stroke_rounded(pc, ui.px(4.0), ui.px(1.0), tok.sep);
            ui.text_at(10.5, key, ui.px(cap.x + 5.0), ui.px(cy), tok.tx3, false);
            ui.text_at(11.0, " + ", ui.px(cap.x1()), ui.px(cy), tok.tx3, false);
            ui.text_at(11.0, hint, ui.px(cap.x1() + plus_w), ui.px(cy), tok.tx3, false);
        }
        if open_sel && let Some(&t) = self.order.get(self.sel) {
            self.open(t);
        }
        if add {
            self.open_sheet();
        }
        if let Some(e) = &self.error {
            let e = ui.fit_text(11.0, e, inner);
            ui.text_at(11.0, &e, ui.px(PAD), ui.px(fy - 10.0), tok.er, false);
        }

        if self.sheet.is_some() {
            ui.enabled = true;
            self.paint_sheet(ui, &tok, w, h);
        }
    }

    fn after(&mut self, out: Out) {
        if out.escape {
            if self.sheet.is_some() {
                self.sheet = None;
            } else {
                self.cancel = true;
            }
        } else if out.enter && self.sheet.is_none() && let Some(&t) = self.order.get(self.sel) {
            self.open(t);
        }
    }

    fn done(&self) -> bool {
        self.chosen.is_some() || self.cancel || self.settings
    }

    /// The sheet, with a margin above and below it.
    fn needs(&self) -> Option<(u32, u32)> {
        self.sheet.as_ref().map(|_| (self.w.round() as u32, (self.sheet_h + 24.0).ceil() as u32))
    }

    /// After a drag: exactly whole tiles and the usual margins (see
    /// [`snap_cols`]), the height fitting the rows (up to the display).
    fn snap(&mut self, (w, h): (f32, f32)) -> Option<(u32, u32)> {
        let (tw, th, _) = self.tile();
        // Only what the drag changed counts: a wider window that the grid's
        // flow had made taller still means more columns, not more rows.
        let dragged = |a: f32, b: f32| (a - b).abs() >= 1.0;
        let w_in = dragged(w, self.settled.0).then_some(w);
        let view_in = dragged(h, self.settled.1).then_some(h - HEAD_H - 8.0 - FOOT_H);
        let cols = snap_cols(&self.group_sizes(), w_in, view_in, tw, th, !self.by_name());
        self.w = width_for(cols, tw);
        self.cols_at = self.cols();
        self.layout();
        let most = self.screen.1 - HEAD_H - 8.0 - FOOT_H - 48.0;
        let view = self.content_h.min(most).max(th);
        let size = (self.w.round() as u32, (HEAD_H + view + 8.0 + FOOT_H).round() as u32);
        self.settled = (size.0 as f32, size.1 as f32);
        Some(size)
    }

    fn tick(&mut self) -> bool {
        // The icons and pictures the first frame had no time for.
        if self.pics.load_the_rest() {
            return true;
        }
        // "Copied" turns back into "Copy link".
        match self.copied {
            Some(t) if t.elapsed().as_millis() >= 1500 => {
                self.copied = None;
                true
            }
            _ => false,
        }
    }
}

impl Picker {
    /// One tile's insides: the browser icon with the profile's picture on
    /// its corner, the name, the e-mail (or the browser), the 1–9 key.
    fn paint_tile(&mut self, ui: &mut Ui, tok: &Tok, r: FRect, t: usize, n: usize, icon: f32) {
        let tg = self.targets[t].clone();
        let ix = r.x + (r.w - icon) / 2.0;
        let iy = r.y + 14.0;
        browser_icon(ui, &mut self.pics, &tg, ix, iy, icon);
        if tg.profile.as_ref().is_some_and(|p| *p != tg.browser) {
            let d = (icon * 0.5).round();
            let (cx, cy) = (ix + icon - d * 0.32, iy + icon - d * 0.32);
            ui.fb.fill_circle(ui.px(cx), ui.px(cy), ui.px(d / 2.0 + 2.5), tok.win);
            profile_badge(ui, &mut self.pics, &tg, cx, cy, d);
        }
        let tw = r.w - 14.0;
        let name_y = iy + icon + 18.0;
        let name = ui.fit_text(12.5, display_name(&tg), tw);
        text_centered(ui, 12.5, &name, r.x + r.w / 2.0, name_y, tok.tx, true);
        let sub = match (shown_email(&tg), &tg.profile, self.by_name()) {
            (Some(e), _, _) => e.to_string(),
            (None, Some(_), true) => tg.browser.clone(),
            (None, Some(_), false) => String::new(),
            (None, None, _) => tr!("common.browser").into(),
        };
        if !sub.is_empty() {
            let sub = ui.fit_text(10.5, &sub, tw);
            text_centered(ui, 10.5, &sub, r.x + r.w / 2.0, name_y + 16.0, tok.tx2, false);
        }
        if n < 9 {
            let kr = FRect { x: r.x + 7.0, y: r.y + 7.0, w: 18.0, h: 18.0 };
            fill_rounded(ui, kr, 5.0, tok.key_bg);
            text_centered(ui, 10.5, &(n + 1).to_string(), kr.x + kr.w / 2.0, kr.y + kr.h / 2.0, tok.key_tx, true);
        }
    }

    /// The Add rule sheet: "When [URL contains] [text]", "Open in
    /// [profile]", whether it matches this link, Cancel / Add and open.
    fn paint_sheet(&mut self, ui: &mut Ui, tok: &Tok, w: f32, h: f32) {
        let names: Vec<String> = self.targets.iter().map(|t| t.label()).collect();
        // Each profile's icon for the Open in list, and the rule's site or
        // app icon for its field.
        let d = ui.px(18.0).round() as u32;
        let profiles: Vec<Option<Img>> = self.targets.clone().iter().map(|t| profile_pic(&mut self.pics, t, d, ui.theme.field_bg)).collect();
        let lead = self.sheet.as_ref().map(|sh| {
            let kind = RuleKind::ALL[sh.kind];
            let px = ui.px(16.0) as u32;
            if kind == RuleKind::Source {
                ("window", self.pics.app(sh.pattern.text.trim(), px).cloned())
            } else {
                let host = crate::favicon::host_of(kind, &sh.pattern.text);
                ("globe", host.and_then(|h| self.pics.site(&h, px).cloned()))
            }
        });
        let Some(sh) = self.sheet.as_mut() else {
            return;
        };
        let cw = (w - 24.0).min(460.0);
        // Room for the longest of the match lines (wrapped).
        let label_w = (ui.text_w(12.0, tr!("picker.rule.when")).max(ui.text_w(12.0, tr!("picker.rule.open_in"))) + 12.0).max(64.0);
        let msg_w = cw - 40.0 - label_w - 20.0;
        let msgs = [tr!("picker.rule.type"), tr!("rule.hint.domain"), tr!("common.bad_regex"), tr!("picker.rule.matches"), tr!("picker.rule.no_match")];
        let msg_lines = msgs.iter().map(|m| wrap(m, msg_w, |s| ui.text_w(11.5, s)).len()).max().unwrap_or(1).max(1);
        // The route-all checkbox and the note under it.
        let route_label = format!("{} {}", tr!("profile.route"), trn!("profile.minutes", crate::config::ROUTE_MINUTES));
        let note = wrap(tr!("profile.route_help"), cw - 40.0 - label_w - 26.0, |s| ui.text_w(11.5, s));
        let route_h = CTL + 2.0 + 15.0 * note.len() as f32 + 8.0;
        let ch = 236.0 + route_h + 15.0 * (msg_lines - 1) as f32;
        self.sheet_h = ch;
        let card = FRect { x: ((w - cw) / 2.0).round(), y: ((h - ch) / 2.0).round(), w: cw, h: ch };
        ui.modal_card(card);
        fill_rounded(ui, card, 12.0, tok.win);
        let p = phys(ui, card);
        ui.fb.stroke_rounded(p, ui.px(12.0), ui.px(1.0), tok.sep);
        let pad = 20.0;
        let inner = cw - 2.0 * pad;
        let x = card.x + pad;
        ui.text_at(14.0, tr!("picker.rule.title"), ui.px(x), ui.px(card.y + pad + 8.0), tok.tx, true);

        // When [kind] [pattern]
        let y1 = card.y + pad + 34.0;
        ui.text_at(12.0, tr!("picker.rule.when"), ui.px(x), ui.px(y1 + CTL / 2.0), tok.tx2, false);
        let kinds: Vec<&str> = RuleKind::ALL.iter().map(|k| k.label()).collect();
        let mut k = sh.kind;
        let mut kind_changed = false;
        let mut pattern_area = FRect { x: 0.0, y: y1, w: 0.0, h: CTL };
        ui.area(FRect { x: x + label_w, y: y1, w: inner - label_w, h: CTL }, |ui| {
            ui.lay.gap = 8.0;
            ui.row(|ui| {
                kind_changed = ui.width(dropdown_w(ui, &kinds, 164.0)).dropdown("rule_kind", &kinds, &mut k);
                let free = ui.row_free();
                let r = ui.alloc(Some(free), CTL);
                pattern_area = FRect { x: r.x / ui.k, y: y1, w: r.w / ui.k, h: CTL };
            })
        });
        // Open in [profile]
        let y2 = y1 + CTL + 12.0;
        ui.text_at(12.0, tr!("picker.rule.open_in"), ui.px(x), ui.px(y2 + CTL / 2.0), tok.tx2, false);
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut tsel = sh.target;
        ui.area(FRect { x: x + label_w, y: y2, w: inner - label_w, h: CTL }, |ui| {
            ui.row(|ui| {
                ui.item_pics = Some(std::rc::Rc::new(profiles));
                ui.width(inner - label_w).dropdown("rule_target", &refs, &mut tsel);
            })
        });
        sh.target = tsel;
        // [x] Then route all links here for 2 min, and what that is for.
        let yr = y2 + CTL + 10.0;
        let mut route_all = sh.route_all;
        ui.area(FRect { x: x + label_w, y: yr, w: inner - label_w, h: CTL }, |ui| {
            ui.row(|ui| ui.checkbox("rule_route_all", &route_label, &mut route_all, tok))
        });
        sh.route_all = route_all;
        for (i, l) in note.iter().enumerate() {
            ui.text_at(11.5, l, ui.px(x + label_w + 24.0), ui.px(yr + CTL + 6.0 + 15.0 * i as f32), tok.tx2, false);
        }
        // The pattern field last, so the dropdown lists draw over nothing
        // that comes after them.
        let mut st = std::mem::take(&mut sh.pattern);
        let example = RuleKind::ALL[sh.kind].example();
        ui.area(pattern_area, |ui| {
            ui.placeholder = Some(example);
            ui.field_icon = lead.as_ref().map(|l| l.0);
            ui.text_field("rule_pattern", &mut st);
        });
        if let Some((_, Some(img))) = &lead {
            field_picture(ui, img);
        }
        if kind_changed {
            sh.kind = k;
            let kind = RuleKind::ALL[k];
            let s = self.suggest(kind);
            st = TextState::new(&s);
        }
        let Some(sh) = self.sheet.as_mut() else {
            return;
        };
        sh.pattern = st;
        let kind = RuleKind::ALL[sh.kind];
        let mut rule = Rule::new(
            kind,
            sh.pattern.text.trim().to_string(),
            self.targets.get(sh.target).map(|t| t.id.clone()).unwrap_or_default(),
        );
        rule.route_all = sh.route_all;
        // Does it match this link?
        let y3 = y2 + CTL + 16.0 + route_h;
        let bad_regex = kind == RuleKind::Regex && crate::regex::Regex::new(&rule.pattern).is_err();
        let matches = !rule.pattern.is_empty() && crate::router::rule_matches(&rule, &self.url, &self.host, self.source.as_deref());
        let (msg, c, icon) = if rule.pattern.is_empty() {
            (if kind == RuleKind::Domain { tr!("rule.hint.domain") } else { tr!("picker.rule.type") }, tok.tx2, "info")
        } else if bad_regex {
            (tr!("common.bad_regex"), tok.er, "alert")
        } else if matches {
            (tr!("picker.rule.matches"), ui.theme.success, "okc")
        } else {
            (tr!("picker.rule.no_match"), tok.tx2, "info")
        };
        let s = ui.px(14.0);
        let (ix, iy) = (ui.px(x + label_w), ui.px(y3 + 7.0) - s / 2.0);
        crate::icon_path::draw_icon(&mut ui.fb, icon, ix, iy, s, c);
        for (i, l) in wrap(msg, msg_w, |s| ui.text_w(11.5, s)).iter().enumerate() {
            ui.text_at(11.5, l, ui.px(x + label_w + 20.0), ui.px(y3 + 7.0 + 15.0 * i as f32), c, false);
        }

        let bar = FRect { x, y: card.y1() - pad - CTL, w: inner, h: CTL };
        let ok = !rule.pattern.is_empty() && !bad_regex && !rule.target.is_empty();
        let (mut cancel, mut add, mut add_open) = (false, false, false);
        ui.area(bar, |ui| {
            ui.lay.gap = 8.0;
            ui.row_rtl(|ui| {
                ui.enabled = ok;
                add_open = ui.cbutton("rule_add_open", tr!("picker.rule.add_open"), None, matches, tok);
                add = ui.cbutton("rule_add", tr!("common.add_rule"), None, !matches, tok);
                ui.enabled = true;
                cancel = ui.width(button_w(ui, tr!("common.cancel"), 76.0)).cbutton("rule_cancel", tr!("common.cancel"), None, false, tok);
            })
        });
        if cancel {
            self.sheet = None;
        } else if add || add_open {
            let t = self.sheet.as_ref().map(|s| s.target).unwrap_or(0);
            self.add_rule(rule);
            self.sheet = None;
            if add_open {
                self.open(t);
            }
        }
    }
}

/// The window size for `n` targets at the configured tile size.
fn window_size(cfg: &Config, p: &mut Picker) -> (u32, u32, f32) {
    let (tw, th, _) = tile_of(&cfg.picker_size);
    let w = width_for(p.cols(), tw);
    // Room for both groupings, up to three rows and a bit (the rest scrolls).
    let mut tallest: f32 = 0.0;
    for g in ["browser", "name"] {
        p.cfg.picker_group = g.into();
        p.layout();
        tallest = tallest.max(p.content_h);
    }
    p.cfg.picker_group = cfg.picker_group.clone();
    p.layout();
    let cap = 3.0 * (th + GAP) + GROUP_H + th * 0.4;
    let view_h = tallest.clamp(th, cap);
    let h = HEAD_H + view_h + 8.0 + FOOT_H;
    (w.round() as u32, h.round() as u32, view_h)
}

/// The smallest picker: one row of tiles beside the header's controls.
fn min_size(cfg: &Config) -> (u32, u32) {
    let (_, th, _) = tile_of(&cfg.picker_size);
    (420, (HEAD_H + th + 8.0 + FOOT_H).round() as u32)
}

/// The picker for `url` (opened from `source`), and its window size and
/// smallest size.
fn build(url: String, source: Option<String>) -> (Picker, (u32, u32), (u32, u32)) {
    let cfg = config::load();
    crate::trace::mark("config loaded");
    let all = crate::browsers::detect(&cfg);
    crate::trace::mark(&format!("browsers detected ({} profiles)", all.len()));
    let shown: Vec<Target> = all.iter().filter(|t| !t.hidden).cloned().collect();
    let targets = if shown.is_empty() { all } else { shown };
    let screen = crate::wind::work_size().unwrap_or((1920.0, 1040.0));
    let (mut p, (w, h)) = with(url, source, targets, &cfg, screen);
    // The size the user dragged it to last time (it wins over the default).
    let min = min_size(&cfg);
    let st = config::load_state();
    crate::trace::mark("laid out, state loaded");
    let (w, h) = st.picker_window.map_or((w, h), |(sw, sh)| (sw.max(min.0), sh.max(min.1)));
    p.settled = (w as f32, h as f32);
    // Start on the profile used last.
    let last = st.last.map(|l| l.target);
    let start = last.and_then(|id| p.targets.iter().position(|t| t.id == id)).and_then(|t| p.order.iter().position(|&o| o == t));
    p.select(start.unwrap_or(0));
    (p, (w, h), min)
}

/// The picker over `targets`, and the window size they want on a display
/// whose work area is `screen` (logical px).
fn with(url: String, source: Option<String>, targets: Vec<Target>, cfg: &Config, screen: (f32, f32)) -> (Picker, (u32, u32)) {
    let mut p = Picker {
        host: crate::router::host_of(&url),
        url,
        source,
        targets,
        cfg: cfg.clone(),
        order: Vec::new(),
        items: Vec::new(),
        content_h: 0.0,
        sel: 0,
        scroll: 0.0,
        view_h: 0.0,
        th: crate::theme::resolve(cfg),
        // The first frame loads icons for 60 ms at most, then shows.
        pics: Pics { until: Some(std::time::Instant::now() + std::time::Duration::from_millis(60)), ..Pics::default() },
        sheet: None,
        chosen: None,
        cancel: false,
        settings: false,
        copied: None,
        error: None,
        focus_next: None,
        w: 0.0,
        h: 0.0,
        cols_at: 0,
        start_cols: 1,
        screen,
        settled: (0.0, 0.0),
        sheet_h: 0.0,
        before_sheet: None,
    };
    let (tw, th, _) = p.tile();
    p.start_cols = default_cols(&p.group_sizes(), tw, th, !p.by_name(), screen.0 / 2.0);
    let (w, h, view_h) = window_size(cfg, &mut p);
    p.view_h = view_h;
    p.cols_at = p.cols();
    (p, (w, h))
}

/// Tests (the Store's screenshots): the picker over `targets` at scale
/// `k`, with the Add rule sheet open or not, as drawn.
#[cfg(all(test, windows))]
pub(super) fn shot(url: &str, source: &str, targets: Vec<Target>, cfg: &Config, sheet: bool, k: f32) -> crate::pixbuf::PixBuf {
    let (mut p, (w, h)) = with(url.into(), Some(source.into()), targets, cfg, (1920.0, 1040.0));
    p.select(0);
    if sheet {
        p.open_sheet();
    }
    let mut s = super::sim::Sim::new(p, w, h, k);
    s.frame();
    // As the window grows for the sheet.
    if let Some((_, need)) = s.page.needs()
        && need > h
    {
        s = super::sim::Sim::new(s.page, w, need, k);
        s.frame();
    }
    std::mem::take(&mut s.img)
}

/// Show the picker for `url` (opened from `source`) until a profile is
/// chosen or it is closed.
pub fn run(url: String, source: Option<String>) {
    let (mut p, (w, h), min) = build(url, source);
    run_page(&mut p, tr!("picker.title"), w, h, true, Some(min));
    // The size the user gave it, not one grown for the sheet.
    let (pw, ph) = p.before_sheet.unwrap_or((p.w, p.h));
    let now = (pw.round() as u32, ph.round() as u32);
    if p.w > 0.0 && now != (w, h) {
        let mut st = config::load_state();
        st.picker_window = Some(now);
        let _ = config::save_state(&st);
    }
    if p.settings {
        crate::platform::spawn_self(&["--settings"]);
    }
}

// (The made-up home has Linux browsers.)
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::super::sim::Sim;
    use super::*;
    use crate::testenv;
    use crate::wind::Mods;

    fn picker(url: &str, source: Option<&str>) -> Sim<Picker> {
        let (p, (w, h), _) = build(url.into(), source.map(str::to_string));
        Sim::new(p, w, h, 1.0)
    }

    /// The middle of tile `n` on screen (logical px).
    fn tile(s: &Sim<Picker>, n: usize) -> (f32, f32) {
        let p = &s.page;
        let grid_w = p.cols() as f32 * (p.tile().0 + GAP) - GAP;
        let gx = ((s.w as f32 - grid_w) / 2.0).round();
        let r = p.tile_rect(n).unwrap();
        (gx + r.x + r.w / 2.0, HEAD_H - p.scroll + r.y + r.h / 2.0)
    }

    #[test]
    fn shows_every_profile_grouped_by_browser() {
        let _g = testenv::lock();
        let s = picker("https://github.com/acme/repo?x=1", Some("slack"));
        let names: Vec<String> = s.page.order.iter().map(|&t| s.page.targets[t].label()).collect();
        assert_eq!(names.len(), 4, "{names:?}");
        assert!(names[0].ends_with("Chrome") && names[2].ends_with("Firefox"), "{names:?}");
        assert!(s.has("open") && s.has("cancel") && s.has("add_rule") && s.has("group"));
        let p = s.problems();
        assert!(p.is_empty(), "{p:?}");
        s.save("picker");
    }

    #[test]
    fn a_number_key_opens_that_profile_and_remembers_it() {
        let _g = testenv::lock();
        let mut s = picker("https://github.com/x", Some("Slack"));
        s.type_text("2");
        assert!(s.done());
        let l = testenv::launched(1);
        assert_eq!(l, vec!["google-chrome --profile-directory=Profile 1 https://github.com/x"]);
        let last = config::load_state().last.unwrap();
        assert_eq!((last.target.as_str(), last.source.as_deref(), last.follow), ("chrome:Profile 1", Some("Slack"), 0));
    }

    #[test]
    fn arrows_and_enter_open_the_selected_tile() {
        let _g = testenv::lock();
        let mut s = picker("https://example.com", None);
        s.key(key::END);
        assert_eq!(s.page.sel, 3);
        s.key(key::HOME);
        s.key(key::RIGHT);
        s.key(key::RIGHT);
        s.key(key::LEFT);
        assert_eq!(s.page.sel, 1);
        s.key(key::DOWN);
        s.key(key::UP);
        s.key(key::RETURN);
        assert!(s.done());
        assert_eq!(testenv::launched(1), vec!["google-chrome --profile-directory=Profile 1 https://example.com"]);
    }

    #[test]
    fn a_click_on_a_tile_opens_it() {
        let _g = testenv::lock();
        let mut s = picker("https://example.com", None);
        let (x, y) = tile(&s, 3);
        s.hover(x, y);
        assert_eq!(s.page.sel, 3);
        s.click(x, y);
        assert!(s.done());
        assert_eq!(testenv::launched(1), vec!["firefox -P dev https://example.com"]);
    }

    #[test]
    fn open_button_and_starting_on_the_last_profile() {
        let _g = testenv::lock();
        config::remember_last("firefox:default-release", None, 0, None);
        let mut s = picker("https://example.com", None);
        assert_eq!(s.page.order[s.page.sel], s.page.targets.iter().position(|t| t.id == "firefox:default-release").unwrap());
        s.click_id("open");
        assert_eq!(testenv::launched(1), vec!["firefox -P default-release https://example.com"]);
    }

    #[test]
    fn esc_and_cancel_open_nothing() {
        let _g = testenv::lock();
        let mut s = picker("https://example.com", None);
        s.key(key::ESCAPE);
        assert!(s.done());
        let mut s = picker("https://example.com", None);
        s.click_id("cancel");
        assert!(s.done());
        assert!(testenv::launched(0).is_empty());
    }

    #[test]
    fn copy_link_and_settings() {
        let _g = testenv::lock();
        let mut s = picker("https://example.com/a", None);
        s.click_id("copy");
        assert!(s.page.copied.is_some());
        s.key_with(0x43, Mods { ctrl: true, ..Mods::default() });
        s.page.copied = Some(Instant::now() - std::time::Duration::from_secs(2));
        assert!(s.tick());
        assert!(!s.tick());
        s.click_id("settings");
        assert!(s.done() && s.page.settings);
    }

    #[test]
    fn a_to_z_order_is_saved() {
        let _g = testenv::lock();
        let mut s = picker("https://example.com", None);
        let r = s.rect("group").unwrap();
        s.click(r.x + r.w * 0.8, r.y + r.h / 2.0);
        assert_eq!(s.page.cfg.picker_group, "name");
        assert_eq!(config::load().picker_group, "name");
        let names: Vec<String> = s.page.order.iter().map(|&t| display_name(&s.page.targets[t]).to_lowercase()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        let p = s.problems();
        assert!(p.is_empty(), "{p:?}");
    }

    #[test]
    fn add_rule_saves_it_and_opens_the_link() {
        let _g = testenv::lock();
        let mut s = picker("https://www.github.com/acme/repo", Some("Slack"));
        s.key(key::RIGHT);
        s.click_id("add_rule");
        let sh = s.page.sheet.as_ref().unwrap();
        assert_eq!((sh.pattern.text.as_str(), sh.target), ("github.com", s.page.order[1]));
        assert!(s.has("rule_add_open"));
        s.save("picker-add-rule");
        s.click_id("rule_add_open");
        assert!(s.done());
        let cfg = config::load();
        assert_eq!(cfg.rules.len(), 1);
        assert_eq!((cfg.rules[0].kind, cfg.rules[0].pattern.as_str(), cfg.rules[0].target.as_str()), (RuleKind::Domain, "github.com", "chrome:Profile 1"));
        assert_eq!(testenv::launched(1).len(), 1);
    }

    #[test]
    fn add_rule_suggestions_and_cancel() {
        let _g = testenv::lock();
        let mut s = picker("https://www.github.com/acme/repo?q=1#top", Some("/usr/bin/slack"));
        for (kind, want) in [
            (RuleKind::Domain, "github.com"),
            (RuleKind::Contains, "github.com"),
            (RuleKind::StartsWith, "github.com/acme/repo"),
            (RuleKind::Wildcard, "github.com/*"),
            (RuleKind::Regex, "^https?://([a-z0-9-]+\\.)*github\\.com/"),
            (RuleKind::Source, "slack"),
        ] {
            assert_eq!(s.page.suggest(kind), want, "{kind:?}");
        }
        s.click_id("add_rule");
        // Another kind: its suggestion; a pattern that does not match: Add only.
        s.page.sheet.as_mut().unwrap().pattern = TextState::new("[");
        s.page.sheet.as_mut().unwrap().kind = RuleKind::ALL.iter().position(|k| *k == RuleKind::Regex).unwrap();
        s.frame();
        s.page.sheet.as_mut().unwrap().pattern = TextState::new("gitlab.com");
        s.page.sheet.as_mut().unwrap().kind = 0;
        s.frame();
        s.page.sheet.as_mut().unwrap().pattern = TextState::new("");
        s.frame();
        s.click_id("rule_cancel");
        assert!(s.page.sheet.is_none() && !s.done());
        s.click_id("add_rule");
        s.key(key::ESCAPE);
        assert!(s.page.sheet.is_none() && !s.done());
        s.click_id("add_rule");
        s.page.sheet.as_mut().unwrap().pattern = TextState::new("gitlab.com");
        s.frame();
        s.click_id("rule_add");
        assert!(s.page.sheet.is_none() && !s.done());
        assert_eq!(config::load().rules[0].pattern, "gitlab.com");
        assert!(testenv::launched(0).is_empty());
    }

    #[test]
    fn a_small_window_scrolls_and_keeps_the_selection_in_view() {
        let _g = testenv::lock();
        let c = Config { picker_size: "large".into(), ..Config::default() };
        config::save(&c).unwrap();
        let mut s = picker("https://example.com", None);
        s.resize(420, 300);
        assert!(s.page.cols() < 4);
        s.key(key::END);
        assert!(s.page.scroll > 0.0);
        s.wheel(120 * 5, 200.0, 150.0);
        assert_eq!(s.page.scroll, 0.0);
        s.wheel(-120 * 5, 200.0, 150.0);
        assert!(s.page.scroll > 0.0);
    }

    #[test]
    fn no_browsers_and_a_browser_that_will_not_start() {
        let _g = testenv::lock();
        let c = Config {
            hidden: vec!["chrome:Default".into(), "chrome:Profile 1".into(), "firefox:default-release".into(), "firefox:dev".into()],
            picker_size: "small".into(),
            custom_browsers: vec![config::CustomBrowser { name: "Broken".into(), path: "/nonexistent/browser".into(), args: "--x {url}".into() }],
            ..Config::default()
        };
        config::save(&c).unwrap();
        let mut s = picker("https://example.com", None);
        assert_eq!(s.page.targets.len(), 1);
        s.type_text("1");
        assert!(!s.done());
        assert!(s.page.error.as_deref().unwrap().contains("Broken"));
        s.page.targets.clear();
        s.page.layout();
        s.frame();
        assert!(s.page.order.is_empty());
        s.key(key::RETURN);
        assert!(!s.done());
    }

    #[test]
    fn site_names() {
        assert_eq!(site_of("www.a.com"), "a.com");
        assert_eq!(site_of("a.com"), "a.com");
        assert_eq!(tile_of("small").0, 96.0);
        assert_eq!(min_size(&Config::default()).0, 420);
    }

    /// The picker and its Add rule sheet fit in every language.
    #[test]
    fn fits_in_every_language() {
        let _g = testenv::lock();
        for lang in crate::ui::preview::langs() {
            crate::i18n::with_lang(lang, || {
                let mut s = picker("https://github.com/acme/repo?x=1", Some("slack"));
                let p = s.problems();
                assert!(p.is_empty(), "{lang} picker: {p:#?}");
                s.click_id("add_rule");
                assert!(s.page.sheet.is_some());
                let p = s.problems();
                assert!(p.is_empty(), "{lang} add rule: {p:#?}");
                for (k, pattern) in [(1, "zzz"), (5, "("), (0, "")] {
                    let sh = s.page.sheet.as_mut().unwrap();
                    sh.kind = k;
                    sh.pattern = TextState::new(pattern);
                    s.frame();
                    let p = s.problems();
                    assert!(p.is_empty(), "{lang} add rule {k} {pattern:?}: {p:#?}");
                }
                s.save(&format!("lang/{lang}/picker-rule"));
            });
        }
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    // Medium tiles: 118 wide, so n tiles take 36 + 128n - 10 px.
    const TW: f32 = 118.0;

    /// `n` tiles in one group (A to Z).
    fn one(n: usize) -> Vec<(usize, bool)> {
        vec![(n, false)]
    }

    #[test]
    fn one_row_while_it_fits_half_the_display() {
        // 1920 px display: half is 960, which holds 7 tiles (922 px).
        assert_eq!(default_cols(&one(3), TW, TH, false, 960.0), 3);
        assert_eq!(default_cols(&one(7), TW, TH, false, 960.0), 7);
        assert_eq!(width_for(7, TW), 922.0);
    }

    #[test]
    fn two_equal_rows_past_half() {
        // 8 tiles (1050 px) are past 960: two rows of 4.
        assert_eq!(default_cols(&one(8), TW, TH, false, 960.0), 4);
        // Odd counts split with the extra tile on the first row.
        assert_eq!(default_cols(&one(9), TW, TH, false, 960.0), 5);
        assert_eq!(default_cols(&one(7), TW, TH, false, 800.0), 4);
        assert_eq!(default_cols(&one(14), TW, TH, false, 960.0), 7);
    }

    #[test]
    fn as_many_as_fit_when_two_rows_are_still_wider() {
        // 20 tiles: two rows of 10 (1306 px) are past 960, which holds 7.
        assert_eq!(default_cols(&one(20), TW, TH, false, 960.0), 7);
        // A tiny display still gets one column.
        assert_eq!(default_cols(&one(5), TW, TH, false, 100.0), 1);
    }

    #[test]
    fn never_narrower_than_the_header() {
        assert_eq!(default_cols(&one(1), TW, TH, false, 960.0), 1);
        assert_eq!(width_for(1, TW), MIN_W);
        assert_eq!(default_cols(&one(0), TW, TH, false, 960.0), 1);
    }

    // Snapping a dragged picker: 8 medium tiles, A to Z (no group headers).
    const TH: f32 = 128.0;
    const ROW: f32 = TH; // one row of grid
    const ROWS2: f32 = 2.0 * TH + 10.0;

    #[test]
    fn dragged_past_the_last_tile_shrinks_back_to_it() {
        // 9.5 tiles' worth for 8 tiles: one row of 8 (1050 px).
        assert_eq!(snap_cols(&one(8), Some(1250.0), None, TW, TH, false), 8);
        assert_eq!(width_for(8, TW), 1050.0);
    }

    #[test]
    fn dragged_into_two_rows() {
        // Narrower than 8 tiles: as many as show whole, 7 + 1.
        assert_eq!(snap_cols(&one(8), Some(1000.0), None, TW, TH, false), 7);
        // Taller by a whole row (width as it was): 4 + 4.
        assert_eq!(snap_cols(&one(8), None, Some(ROWS2), TW, TH, false), 4);
        assert_eq!(snap_cols(&one(8), Some(1050.0), Some(ROWS2), TW, TH, false), 4);
        // Taller by less than a row: still one.
        assert_eq!(snap_cols(&one(8), None, Some(ROWS2 - 20.0), TW, TH, false), 8);
        // Shorter again: back to one row, whatever the width.
        assert_eq!(snap_cols(&one(8), None, Some(ROW), TW, TH, false), 8);
        // 9 tiles, 6 showing whole: 6 + 3.
        assert_eq!(snap_cols(&one(9), Some(800.0), None, TW, TH, false), 6);
        // 9 tiles, height alone for two rows: 5 + 4.
        assert_eq!(snap_cols(&one(9), None, Some(ROWS2), TW, TH, false), 5);
    }

    #[test]
    fn a_partly_shown_tile_does_not_count() {
        // 9 tiles in two rows of 5 (666 px); dragged to show half a sixth.
        assert_eq!(width_for(5, TW), 666.0);
        assert_eq!(snap_cols(&one(9), Some(666.0 + 64.0), None, TW, TH, false), 5);
        // All of the sixth: 6 + 3.
        assert_eq!(snap_cols(&one(9), Some(666.0 + 128.0), None, TW, TH, false), 6);
        // Showing all of the ninth (and a bit): one row.
        assert_eq!(snap_cols(&one(9), Some(1178.0 + 20.0), None, TW, TH, false), 9);
    }

    #[test]
    fn only_what_was_dragged_counts() {
        // A tall window made wider (its height not dragged) gets columns.
        assert_eq!(snap_cols(&one(8), Some(1100.0), None, TW, TH, false), 8);
        // Both dragged (a corner): the larger number of rows wins.
        assert_eq!(snap_cols(&one(8), Some(1100.0), Some(ROWS2), TW, TH, false), 4);
    }

    #[test]
    fn group_headers_count_in_the_rows() {
        // By browser each line has a 30 px heading: 2 x 128 + 10 is not two lines.
        assert_eq!(snap_cols(&one(8), None, Some(ROWS2), TW, TH, true), 8);
        assert_eq!(snap_cols(&one(8), None, Some(ROWS2 + 2.0 * 30.0), TW, TH, true), 4);
    }

    #[test]
    fn one_column() {
        assert_eq!(snap_cols(&one(5), Some(150.0), None, TW, TH, false), 1);
        assert_eq!(snap_cols(&one(1), Some(2000.0), Some(900.0), TW, TH, false), 1);
    }

    #[test]
    fn scale_does_not_change_the_shape() {
        // At 150 % the window reports physical px; the host divides by the
        // scale first, so 1575 px wide is the 1050 px grid of 8.
        let k = 1.5;
        assert_eq!(snap_cols(&one(8), Some(1575.0 / k), None, TW, TH, false), 8);
        assert_eq!(snap_cols(&one(8), Some(1500.0 / k), None, TW, TH, false), 7);
    }

    // Chrome 3, Edge 2, Firefox 1, by browser.
    const BROWSERS: [(usize, bool); 3] = [(3, false), (2, false), (1, false)];

    #[test]
    fn browsers_flow_side_by_side_without_breaks() {
        let f = flow(&BROWSERS, 6, TW, TH, true);
        assert_eq!((f.rows, f.heads[1], f.heads[2]), (1, (384.0, 0.0), (640.0, 0.0)));
        assert_eq!(widest(&BROWSERS), 6);
    }

    #[test]
    fn a_browser_can_start_a_new_line() {
        // Chrome 000 / Edge 00 / Firefox 0.
        let g = [(3, false), (2, true), (1, true)];
        assert_eq!(widest(&g), 3);
        let f = flow(&g, 3, TW, TH, true);
        let line = 30.0 + TH + 10.0;
        assert_eq!((f.rows, f.heads[1], f.heads[2]), (3, (0.0, line), (0.0, 2.0 * line)));
        assert_eq!(f.height, 3.0 * line - 10.0);
        // The default is as wide as the widest line, and snapping never
        // goes wider than that.
        assert_eq!(default_cols(&g, TW, TH, true, 960.0), 3);
        assert_eq!(snap_cols(&g, Some(1050.0), None, TW, TH, true), 3);
        // Only Edge breaks: Chrome alone, then Edge and Firefox side by side.
        let g = [(3, false), (2, true), (1, false)];
        let f = flow(&g, 3, TW, TH, true);
        assert_eq!((f.rows, f.heads[2]), (2, (256.0, line)));
    }

    #[test]
    fn a_broken_line_wider_than_the_window_wraps() {
        // 5 Chrome profiles in 3 columns: two rows under one heading.
        let g = [(5, false), (2, true)];
        let f = flow(&g, 3, TW, TH, true);
        assert_eq!(f.rows, 3);
        assert_eq!(f.tiles[0][3], FRect { x: 0.0, y: 30.0 + TH + 10.0, w: TW, h: TH });
        // Dragging the height alone to two lines' worth: as narrow as fits.
        let two = flow(&g, 5, TW, TH, true).height;
        assert_eq!(snap_cols(&g, None, Some(two), TW, TH, true), 5);
    }

    #[test]
    fn tile_size_counts() {
        // Large tiles (144): 6 take 898 px, 7 take 1052.
        assert_eq!(default_cols(&one(6), 144.0, 156.0, false, 960.0), 6);
        assert_eq!(default_cols(&one(7), 144.0, 156.0, false, 960.0), 4);
    }
}
