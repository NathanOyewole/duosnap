#![cfg_attr(not(test), windows_subsystem = "windows")]

mod layout;
mod win;

use layout::{half, split, Rect, Slot};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const KEYS: [(i32, u32); 9] = [
    (1, 0x31),
    (2, 0x32),
    (3, 0x33),
    (4, 0x34),
    (5, 0x35),
    (6, 0x36),
    (7, 0x37),
    (8, 0x38),
    (9, 0x30),
];

const HELP: &str = "\
duosnap - align two windows

Ctrl+Alt+1   current window -> left half
Ctrl+Alt+2   current window -> right half
Ctrl+Alt+3   current window -> top half
Ctrl+Alt+4   current window -> bottom half
Ctrl+Alt+5   pair two most recent windows side by side (50/50)
Ctrl+Alt+6   pair them 65/35
Ctrl+Alt+7   pair them stacked 50/50
Ctrl+Alt+8   bind/unbind the pair (resizing one keeps the split)
Ctrl+Alt+0   quit

Bind mode: after pairing, press 8. Resize either window and the
other follows so the two stay flush. Press 8 again to release.";

struct Pair {
    first: isize,
    second: isize,
    ratio: f64,
    vertical: bool,
    bound: bool,
    last_first: Rect,
    last_second: Rect,
}

struct Shared {
    mru: Mutex<Vec<isize>>,
    pair: Mutex<Option<Pair>>,
}

fn log_file() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("TEMP"))
        .unwrap_or_else(|_| ".".to_string());
    let dir = std::path::PathBuf::from(base).join("duosnap");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("duosnap.log")
}

fn log(msg: &str) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_file()) {
        let _ = writeln!(f, "{stamp} {msg}");
    }
}

fn main() {
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        win::info("duosnap", HELP);
        return;
    }

    win::dpi_aware();

    if !win::single_instance() {
        log("duosnap already running");
        return;
    }

    let shared = Arc::new(Shared {
        mru: Mutex::new(Vec::new()),
        pair: Mutex::new(None),
    });

    let mut registered = 0;
    for (id, vk) in KEYS {
        if win::register_hotkey(id, vk) {
            registered += 1;
        } else {
            log(&format!("hotkey {id} unavailable (already taken)"));
        }
    }
    log(&format!("duosnap started, {registered} hotkeys registered"));

    let tracker = Arc::clone(&shared);
    thread::spawn(move || track(tracker));

    win::message_loop(|id| handle(id, &shared));
    log("duosnap exited");
}

fn track(shared: Arc<Shared>) {
    loop {
        let current = win::foreground();
        if win::is_candidate(current) {
            touch(&shared, current);
        }
        maintain(&shared);
        thread::sleep(Duration::from_millis(120));
    }
}

fn touch(shared: &Shared, h: isize) {
    if let Ok(mut mru) = shared.mru.lock() {
        mru.retain(|&w| w != h && win::is_window(w));
        mru.insert(0, h);
        mru.truncate(12);
    }
}

fn recent_windows(shared: &Shared) -> Vec<isize> {
    shared
        .mru
        .lock()
        .map(|mru| mru.iter().copied().filter(|&h| win::is_window(h)).collect())
        .unwrap_or_default()
}

fn handle(id: i32, shared: &Shared) {
    let current = win::foreground();
    if win::is_candidate(current) {
        touch(shared, current);
    }

    match id {
        1 => snap_current(Slot::Left),
        2 => snap_current(Slot::Right),
        3 => snap_current(Slot::Top),
        4 => snap_current(Slot::Bottom),
        5 => make_pair(shared, 0.5, false),
        6 => make_pair(shared, 0.65, false),
        7 => make_pair(shared, 0.5, true),
        8 => toggle_bind(shared),
        9 => win::quit(),
        _ => {}
    }
}

fn snap_current(slot: Slot) {
    let h = win::foreground();
    if !win::is_candidate(h) {
        return;
    }
    if let Some(work) = win::work_area(h) {
        let target = half(work, slot);
        win::place(h, target);
        log(&format!("snap {slot:?} -> {target:?}"));
    }
}

fn make_pair(shared: &Shared, ratio: f64, vertical: bool) {
    let picks = recent_windows(shared);
    if picks.len() < 2 {
        log("pair skipped: need two recently used windows");
        return;
    }
    let first = picks[0];
    let second = picks[1];
    if let Some(work) = win::work_area(first) {
        let (a, b) = split(work, ratio, vertical);
        win::place(first, a);
        win::place(second, b);
        let stored_a = win::window_rect(first).unwrap_or(a);
        let stored_b = win::window_rect(second).unwrap_or(b);
        if let Ok(mut pair) = shared.pair.lock() {
            *pair = Some(Pair {
                first,
                second,
                ratio,
                vertical,
                bound: false,
                last_first: stored_a,
                last_second: stored_b,
            });
        }
        log(&format!(
            "pair {first} + {second} ratio {ratio:.2} vertical {vertical}"
        ));
    }
}

fn toggle_bind(shared: &Shared) {
    let mut guard = match shared.pair.lock() {
        Ok(g) => g,
        Err(_) => return,
    };

    if let Some(pair) = guard.as_mut() {
        pair.bound = !pair.bound;
        if pair.bound {
            if let (Some(a), Some(b)) = (win::window_rect(pair.first), win::window_rect(pair.second)) {
                let union = Rect::union(a, b);
                let (first_target, second_target) = split(union, pair.ratio, pair.vertical);
                win::place(pair.first, first_target);
                win::place(pair.second, second_target);
                pair.last_first = win::window_rect(pair.first).unwrap_or(first_target);
                pair.last_second = win::window_rect(pair.second).unwrap_or(second_target);
            }
        }
        log(&format!("bind {}", if pair.bound { "on" } else { "off" }));
        return;
    }

    drop(guard);
    make_pair(shared, 0.5, false);
    if let Ok(mut pair) = shared.pair.lock() {
        if let Some(p) = pair.as_mut() {
            p.bound = true;
            log("bind on (fresh 50/50 pair)");
        }
    }
}

fn maintain(shared: &Shared) {
    let mut guard = match shared.pair.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let Some(pair) = guard.as_mut() else {
        return;
    };
    if !pair.bound {
        return;
    }
    if !win::is_window(pair.first) || !win::is_window(pair.second) {
        *guard = None;
        log("pair dropped: a window closed");
        return;
    }

    let (Some(a), Some(b)) = (win::window_rect(pair.first), win::window_rect(pair.second)) else {
        *guard = None;
        return;
    };

    if !a.size_changed(pair.last_first) && !b.size_changed(pair.last_second) {
        pair.last_first = a;
        pair.last_second = b;
        return;
    }

    let union = Rect::union(pair.last_first, pair.last_second);

    if a.size_changed(pair.last_first) && !b.size_changed(pair.last_second) {
        let adjusted = match pair.vertical {
            false => Rect { x: a.right(), y: union.y, w: union.right() - a.right(), h: union.h },
            true => Rect { x: union.x, y: a.bottom(), w: union.w, h: union.bottom() - a.bottom() },
        };
        if too_small(adjusted) {
            retile(pair, union);
            return;
        }
        win::place(pair.second, adjusted);
        pair.last_first = a;
        pair.last_second = win::window_rect(pair.second).unwrap_or(adjusted);
        pair.ratio = ratio_of(a, union, pair.vertical);
    } else if b.size_changed(pair.last_second) && !a.size_changed(pair.last_first) {
        let adjusted = match pair.vertical {
            false => Rect { x: union.x, y: union.y, w: b.x - union.x, h: union.h },
            true => Rect { x: union.x, y: union.y, w: union.w, h: b.y - union.y },
        };
        if too_small(adjusted) {
            retile(pair, union);
            return;
        }
        win::place(pair.first, adjusted);
        pair.last_second = b;
        pair.last_first = win::window_rect(pair.first).unwrap_or(adjusted);
        pair.ratio = ratio_of(adjusted, union, pair.vertical);
    } else {
        retile(pair, union);
    }
}

fn too_small(r: Rect) -> bool {
    r.w < 120 || r.h < 80
}

fn ratio_of(r: Rect, union: Rect, vertical: bool) -> f64 {
    let total = if vertical { union.h } else { union.w }.max(1) as f64;
    let part = if vertical { r.h } else { r.w } as f64;
    (part / total).clamp(0.1, 0.9)
}

fn retile(pair: &mut Pair, union: Rect) {
    let (first_target, second_target) = split(union, pair.ratio, pair.vertical);
    win::place(pair.first, first_target);
    win::place(pair.second, second_target);
    pair.last_first = win::window_rect(pair.first).unwrap_or(first_target);
    pair.last_second = win::window_rect(pair.second).unwrap_or(second_target);
}
