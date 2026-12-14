#![cfg_attr(not(test), windows_subsystem = "windows")]

mod layout;
mod tray;
mod win;

use layout::{complementary, half, split, Rect, Slot};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

const AUTO_PAIR_WINDOW: Duration = Duration::from_secs(10);
const SIZE_TOLERANCE: i32 = 12;

const HELP: &str = "\
duosnap - align two windows

The tray icon shows duosnap is running. Double-click it for this help.

Ctrl+Alt+1   focused window -> left half
Ctrl+Alt+2   focused window -> right half

Snap one app left, focus the other, snap it right within 10 seconds:
they pair and bind automatically. That is the quickest way to set up a
working pair.

Ctrl+Alt+3   focused window -> top half
Ctrl+Alt+4   focused window -> bottom half
Ctrl+Alt+5   pair the two most recent windows 50/50
Ctrl+Alt+6   pair them 65/35
Ctrl+Alt+7   pair them stacked 50/50
Ctrl+Alt+8   bind/unbind the pair (resizing one keeps the split)
Ctrl+Alt+0   quit

Bind mode: resize either window and the other follows so the two stay
flush at the same ratio. Press 8 again to release them.";

struct Pair {
    first: isize,
    second: isize,
    ratio: f64,
    vertical: bool,
    bound: bool,
    last_first: Rect,
    last_second: Rect,
}

#[derive(Clone, Copy)]
struct SnapMark {
    hwnd: isize,
    slot: Slot,
    work: Rect,
    at: Instant,
}

struct Shared {
    mru: Mutex<Vec<isize>>,
    pair: Mutex<Option<Pair>>,
    last_snap: Mutex<Option<SnapMark>>,
}

fn log_file() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("TEMP"))
        .unwrap_or_else(|_| ".".to_string());
    let dir = std::path::PathBuf::from(base).join("duosnap");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("duosnap.log")
}

pub(crate) fn log(msg: &str) {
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
        last_snap: Mutex::new(None),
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

    let tray_shared = Arc::clone(&shared);
    if tray::install(Box::new(move |action| on_tray(action, &tray_shared))) {
        log("tray icon installed");
    } else {
        log("tray icon unavailable, hotkeys still work");
    }

    let tracker = Arc::clone(&shared);
    thread::spawn(move || track(tracker));

    win::message_loop(|id| handle(id, &shared));

    tray::remove();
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
        1 => snap_current(shared, Slot::Left),
        2 => snap_current(shared, Slot::Right),
        3 => snap_current(shared, Slot::Top),
        4 => snap_current(shared, Slot::Bottom),
        5 => make_pair(shared, 0.5, false),
        6 => make_pair(shared, 0.65, false),
        7 => make_pair(shared, 0.5, true),
        8 => toggle_bind(shared),
        9 => {
            tray::remove();
            win::quit();
        }
        _ => {}
    }
}

fn on_tray(action: tray::Action, shared: &Shared) {
    match action {
        tray::Action::Pair50 => make_pair(shared, 0.5, false),
        tray::Action::Pair65 => make_pair(shared, 0.65, false),
        tray::Action::PairStack => make_pair(shared, 0.5, true),
        tray::Action::ToggleBind => toggle_bind(shared),
        tray::Action::Help => win::info("duosnap", HELP),
        tray::Action::Quit => {
            tray::remove();
            win::quit();
        }
    }
}

fn accepts(h: isize, target: Rect) -> bool {
    win::window_rect(h)
        .map(|r| (r.w - target.w).abs() <= SIZE_TOLERANCE && (r.h - target.h).abs() <= SIZE_TOLERANCE)
        .unwrap_or(false)
}

fn clear_last_snap(shared: &Shared) {
    if let Ok(mut mark) = shared.last_snap.lock() {
        *mark = None;
    }
}

fn snap_current(shared: &Shared, slot: Slot) {
    let h = win::foreground();
    if !win::is_candidate(h) {
        log("snap skipped: focused window is not eligible");
        return;
    }
    let Some(work) = win::work_area(h) else {
        log("snap skipped: no monitor work area");
        return;
    };

    let target = half(work, slot);
    win::place(h, target);
    log(&format!("snap {slot:?} -> {target:?} accepted {}", accepts(h, target)));

    let previous = shared.last_snap.lock().ok().and_then(|mark| *mark);
    let mut paired = false;
    if let Some(p) = previous {
        if p.hwnd != h
            && p.at.elapsed() < AUTO_PAIR_WINDOW
            && p.work == work
            && complementary(p.slot, slot)
        {
            paired = auto_pair(shared, p, h, slot, work);
        }
    }

    if paired {
        clear_last_snap(shared);
    } else if let Ok(mut mark) = shared.last_snap.lock() {
        *mark = Some(SnapMark { hwnd: h, slot, work, at: Instant::now() });
    }
}

fn auto_pair(shared: &Shared, previous: SnapMark, current: isize, slot: Slot, work: Rect) -> bool {
    let vertical = matches!(slot, Slot::Top | Slot::Bottom);
    let current_is_first = matches!(slot, Slot::Left | Slot::Top);
    let (first, second) = if current_is_first {
        (current, previous.hwnd)
    } else {
        (previous.hwnd, current)
    };

    if !win::is_candidate(first) || !win::is_candidate(second) {
        return false;
    }

    let (a, b) = split(work, 0.5, vertical);
    win::place(first, a);
    win::place(second, b);
    if !accepts(first, a) || !accepts(second, b) {
        log("auto-pair skipped: a window refused the half-screen size");
        return false;
    }

    let last_first = win::window_rect(first).unwrap_or(a);
    let last_second = win::window_rect(second).unwrap_or(b);
    if let Ok(mut pair) = shared.pair.lock() {
        *pair = Some(Pair {
            first,
            second,
            ratio: 0.5,
            vertical,
            bound: true,
            last_first,
            last_second,
        });
    }
    log(&format!("auto-pair + bind {first} + {second}"));
    true
}

fn make_pair(shared: &Shared, ratio: f64, vertical: bool) {
    let recent = recent_windows(shared);
    if recent.len() < 2 {
        log("pair skipped: need two recently used windows");
        return;
    }

    let mut first = None;
    let mut work = Rect { x: 0, y: 0, w: 0, h: 0 };
    for &h in &recent {
        if !win::is_candidate(h) {
            continue;
        }
        let Some(area) = win::work_area(h) else {
            continue;
        };
        let (target, _) = split(area, ratio, vertical);
        win::place(h, target);
        if accepts(h, target) {
            first = Some(h);
            work = area;
            break;
        }
        log(&format!("pair: window {h} refused the size, trying next"));
    }

    let Some(first) = first else {
        log("pair skipped: no resizable window found");
        return;
    };

    let (a, b) = split(work, ratio, vertical);
    for &h in &recent {
        if h == first || !win::is_candidate(h) {
            continue;
        }
        win::place(h, b);
        if !accepts(h, b) {
            log(&format!("pair: window {h} refused the size, trying next"));
            continue;
        }
        let last_first = win::window_rect(first).unwrap_or(a);
        let last_second = win::window_rect(h).unwrap_or(b);
        if let Ok(mut pair) = shared.pair.lock() {
            *pair = Some(Pair {
                first,
                second: h,
                ratio,
                vertical,
                bound: false,
                last_first,
                last_second,
            });
        }
        clear_last_snap(shared);
        log(&format!("pair {first} + {h} ratio {ratio:.2} vertical {vertical}"));
        return;
    }

    log("pair skipped: no second resizable window found");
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
