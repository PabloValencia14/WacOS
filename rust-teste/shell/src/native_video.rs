// Snipping Tool owns the capture, encoder, audio, permissions and destination.
// Only bind to the separate recording toolbar, never the editor or selection UI.
use comum::windows::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    System::Com::*,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::time::{Duration, Instant};
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ACTION: AtomicI32 = AtomicI32::new(0);
static VISIBLE: AtomicBool = AtomicBool::new(false);
pub fn active() -> bool {
    ACTIVE.load(Relaxed)
}
pub fn visible(value: bool) {
    VISIBLE.store(value, Relaxed);
}
pub fn action(id: i32) {
    if active() {
        ACTION.store(id, Relaxed);
    }
}

#[derive(Default)]
struct Candidates {
    toolbar: Vec<HWND>,
    selector: bool,
}

unsafe fn recorder(h: HWND) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    let path = crate::apps::exe_of_pid(pid).to_ascii_lowercase();
    path.contains(r"\microsoft.screensketch_") && path.ends_with(r"\snippingtool.exe")
        || path.ends_with(r"\screenclippinghost.exe") && path.contains(r"\windows\systemapps\")
}

unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> BOOL {
    if IsWindowVisible(h).as_bool() {
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_ok() && r.right - r.left >= 120 && r.bottom - r.top > 15 {
            let small = r.bottom - r.top < 320;
            if (small || crate::shell::class_name(h) == "XamlWindow") && recorder(h) {
                let set = &mut *(l.0 as *mut Candidates);
                if small {
                    set.toolbar.push(h)
                } else {
                    set.selector = true
                }
            }
        }
    }
    BOOL(1)
}
type Button = IUIAutomationInvokePattern;
unsafe fn buttons(u: &IUIAutomation, h: HWND) -> Option<(Button, Button, Option<Button>, bool)> {
    let root = u.ElementFromHandle(h).ok()?;
    let list = root
        .FindAll(TreeScope_Descendants, &u.CreateTrueCondition().ok()?)
        .ok()?;
    let (mut stop, mut pause, mut discard, mut paused) = (None, None, None, false);
    for i in 0..list.Length().ok()?.min(96) {
        let Ok(el) = list.GetElement(i) else { continue };
        if !el.CurrentIsEnabled().unwrap_or_default().as_bool() {
            continue;
        }
        let Ok(btn) = el.GetCurrentPatternAs::<Button>(UIA_InvokePatternId) else {
            continue;
        };
        let id = el
            .CurrentAutomationId()
            .unwrap_or_default()
            .to_string()
            .to_lowercase();
        let name = el
            .CurrentName()
            .unwrap_or_default()
            .to_string()
            .to_lowercase();
        let key = format!("{id} {name}");
        let has = |words: &[&str]| words.iter().any(|w| key.contains(w));
        if has(&[
            "stoprecord",
            "stopbutton",
            "stop recording",
            "detener",
            "parar grava",
        ]) {
            stop = Some(btn)
        } else if has(&[
            "pause",
            "pausa",
            "resume",
            "reanudar",
            "retomar",
            "continuar",
        ]) {
            paused = ["resume", "reanudar", "retomar", "continuar"]
                .iter()
                .any(|w| name.contains(w));
            pause = Some(btn)
        } else if has(&[
            "discard",
            "descartar",
            "eliminar grabación",
            "delete recording",
        ]) {
            discard = Some(btn)
        }
    }
    Some((stop?, pause?, discard, paused))
}
unsafe fn cloak(h: HWND, on: bool) {
    let value = BOOL(on as i32);
    let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(13), &value as *const _ as _, 4);
}
pub fn start(target: HWND) {
    if ACTIVE.swap(true, Relaxed) {
        return;
    }
    ACTION.store(0, Relaxed);
    VISIBLE.store(false, Relaxed);
    let target = target.0 as isize;
    std::thread::spawn(move || unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let message = RegisterWindowMessageW(comum::windows::core::w!("ShellCapturaGravacao"));
        let notify = |s: usize| {
            let _ = PostMessageW(HWND(target as _), message, WPARAM(s), LPARAM(0));
        };
        crate::principal::start_windows_video();
        if let Ok(u) =
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        {
            let start = Instant::now();
            let mut linked = HWND::default();
            let mut last = 0;
            let mut misses = 0;
            let mut seen = None;
            let mut hidden = false;
            let mut fallback = false;
            loop {
                std::thread::sleep(Duration::from_millis(if last == 0 { 350 } else { 200 }));
                let mut windows: Vec<HWND> = Vec::new();
                if linked.is_invalid() {
                    if start.elapsed() > Duration::from_secs(120) {
                        break;
                    }
                    let mut set = Candidates::default();
                    let _ = EnumWindows(Some(collect), LPARAM(&mut set as *mut _ as isize));
                    windows = set.toolbar;
                    if set.selector || !windows.is_empty() {
                        seen = Some(Instant::now());
                    }
                    if seen.is_some_and(|t| t.elapsed() > Duration::from_secs(2))
                        || (seen.is_none() && start.elapsed() > Duration::from_secs(10))
                    {
                        break;
                    }
                } else if IsWindowVisible(linked).as_bool() && recorder(linked) {
                    windows.push(linked)
                } else {
                    break;
                }
                let found = windows
                    .into_iter()
                    .find_map(|h| buttons(&u, h).map(|b| (h, b)));
                let Some((h, (stop, pause, discard, paused))) = found else {
                    if last != 0 {
                        if hidden {
                            cloak(linked, false);
                            hidden = false;
                        }
                        misses += 1;
                        if misses > 4 {
                            break;
                        }
                    }
                    continue;
                };
                misses = 0;
                if last == 0 {
                    crate::log!("Snipping Tool: recording toolbar connected");
                }
                linked = h;
                let state = if paused { 2 } else { 1 };
                if state != last {
                    notify(state);
                    last = state;
                }
                let hide = VISIBLE.load(Relaxed) && !fallback && discard.is_some();
                if hidden != hide {
                    cloak(h, hide);
                    hidden = hide;
                }
                let action = ACTION.swap(0, Relaxed);
                let button = match action {
                    16 => Some(stop),
                    17 => Some(pause),
                    18 => discard,
                    _ => continue,
                };
                if button.is_none_or(|b| b.Invoke().is_err()) || action == 18 {
                    cloak(h, false);
                    hidden = false;
                    fallback = true;
                }
            }
            if hidden {
                cloak(linked, false);
            }
            if last != 0 {
                notify(6);
            }
        }
        if init.is_ok() {
            CoUninitialize();
        }
        crate::log!("Snipping Tool: recording monitor ended");
        ACTIVE.store(false, Relaxed);
    });
}
