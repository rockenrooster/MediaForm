//! `mfcheck ui run <case files or folders>` (plans/04-quality.md §5.3): drives a development instance of
//! MediaForm through JSON cases and checks its state dump. Everything stays off-screen: the instance runs
//! with `MEDIAFORM_DEV_OFFSCREEN=1`, input is posted to its window (never `SendInput`), nothing is
//! activated, and pictures are read with `PrintWindow`.
//!
//! A case: `{ "name", "launch": { "args", "dpi", "size", "keep_data", "settings" }, "steps": [...] }`.
//! Steps (one operation each): `wait` / `expect` {path: expected} (with `timeout` ms), `sleep` ms,
//! `move` / `click` / `dblclick` / `rclick` control-or-[x,y] (optional `at` [fx,fy] inside the control),
//! `drag` control with `from` and `to` fractions, `key` "Ctrl+Shift+O" or "Alt+Enter", `wheel` control-or-[x,y] with
//! `delta`, `shift`, `horizontal` (both `times` over, in one go), `drop` [files] with `append`, `size` [w,h] (client), `nc` "min" |
//! "max" | "close", `shot` name, `close`, `restart`, `second-launch` [args], `burst` [files] (one launch per
//! file, all at once; `append`; `late` {"index", "ms"} holds one launch up before it hands over; `stall`
//! {"index", "ms"} creates that launch and the rest that much later), `lose-device` (the render thread acts as if
//! the graphics driver had restarted), `hold` key with `ms` and `rate` (a held key: down, repeats, up), `warm` folder
//! (reads its files into the file cache), `kill` (ends the process without closing it, as a crash or a power cut does, and
//! starts it again), `end-session` "shutdown" (what Windows sends when it shuts down; then the process is ended and started
//! again), "setup" (the same from an installer: the program must end by itself, and is started again) or "cancelled",
//! `closing` (posts the close and goes on without waiting; "busy": with the window's thread held up, so that the next
//! launch's file is taken in before the window closes), `next-launch` [files] (after `closing`: a window of its own, with
//! which the case goes on; `each`: one launch per file, all at once, and with no files the window must come by itself),
//! `files` folder with `count` or `min` (so many files in it, or at least), `picture` file or folder with `size` (the size
//! of a screenshot, or of the copied picture "{data}/clipboard.dib"). `restart`, `kill` and `end-session` take
//! other `args` for the new start.
//! Paths: `phase`, `counters.time-pos`, `queue_items.0`, `controls.<name>.<field>`. Expected: a value, or
//! `{"min","max"}`, `{"not": v}`, `{"contains": s}`, `{"len": n}`, `{"eq_path": p}`, `{"ne_path": p}`, `{"eq_saved": name}`,
//! `{"saved_plus": [name, n]}`.
//! Strings may use `{root}` and `{corpus}`.
//!
//! `--jobs N` runs N cases at a time, each worker as a development instance of its own (`uitest`, `uitest2`, …). A case
//! that measures time, memory or load says `"alone": true` and runs by itself once the others are done; with the name of a
//! group instead of `true` it runs beside the cases of that group, and by itself if it fails there.

use std::cell::RefCell;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetClientRect, GetWindowRect, PostMessageW, RegisterWindowMessageW, SMTO_ABORTIFHUNG,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SendMessageTimeoutW, SetWindowPos, WM_CLOSE, WM_COPYDATA,
};
use windows::core::{PCWSTR, w};

/// The development instance the cases run as: `--instance <name>` lets separate runs go side by side.
fn instance(args: &[String]) -> &str {
    crate::flag_value(args, "--instance").unwrap_or("uitest")
}

const COPY_DEV_DROP: usize = 0x4D46_0100;
const COPY_DEV_COMMAND: usize = 0x4D46_0101;

struct Env {
    root: PathBuf,
    exe: PathBuf,
    /// The folder the program loads the engine from.
    engine: PathBuf,
    shots: PathBuf,
    /// The development instance, with data folders and a window of its own.
    instance: String,
    roaming: PathBuf,
    local: PathBuf,
    /// What the running case printed: it comes out with the case's verdict, not between the lines of another.
    said: RefCell<String>,
}

impl Env {
    fn new(root: &Path, exe: &Path, engine: &Path, shots: &Path, instance: &str) -> Env {
        let data = |name: &str| {
            let base = std::env::var_os(name).map(PathBuf::from).unwrap_or_default();
            base.join(format!("MediaForm.{instance}"))
        };
        Env {
            root: root.to_path_buf(),
            exe: exe.to_path_buf(),
            engine: engine.to_path_buf(),
            shots: shots.to_path_buf(),
            instance: instance.to_string(),
            roaming: data("APPDATA"),
            local: data("LOCALAPPDATA"),
            said: RefCell::default(),
        }
    }

    fn say(&self, line: String) {
        let mut said = self.said.borrow_mut();
        said.push_str(&line);
        said.push('\n');
    }
}

/// A running MediaForm: started by this harness, or by a MediaForm that was closing.
struct Proc {
    handle: OwnedHandle,
    id: u32,
}

impl From<Child> for Proc {
    fn from(child: Child) -> Proc {
        let id = child.id();
        Proc {
            handle: child.into(),
            id,
        }
    }
}

impl AsRawHandle for Proc {
    fn as_raw_handle(&self) -> RawHandle {
        self.handle.as_raw_handle()
    }
}

impl Proc {
    fn open(id: u32) -> Option<Proc> {
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, PROCESS_VM_READ,
        };
        let access = PROCESS_QUERY_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_VM_READ;
        // SAFETY: the handle is ours from here on.
        unsafe {
            let h = OpenProcess(access, false, id).ok()?;
            Some(Proc {
                handle: OwnedHandle::from_raw_handle(h.0),
                id,
            })
        }
    }

    /// The exit code, once the process has ended or if it does within `ms`.
    fn ended(&self, ms: u32) -> Option<i32> {
        use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
        let h = HANDLE(self.as_raw_handle());
        let mut code = 0u32;
        // SAFETY: our own open handle.
        unsafe {
            if WaitForSingleObject(h, ms) != WAIT_OBJECT_0 {
                return None;
            }
            let _ = GetExitCodeProcess(h, &mut code);
        }
        Some(code as i32)
    }

    fn kill(&self) {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Threading::TerminateProcess;
        // SAFETY: a process this harness started, or one started by such a process.
        let _ = unsafe { TerminateProcess(HANDLE(self.as_raw_handle()), 1) };
        self.ended(5000);
    }
}

struct Session {
    child: Proc,
    hwnd: HWND,
    seq: usize,
    saved: serde_json::Map<String, Value>,
    dpi: Option<u32>,
    exit_code: Option<i32>,
    /// The window's thread, held up by `closing` "busy" until the next launch's file has arrived.
    held: Option<OwnedHandle>,
}

pub fn repo_root() -> PathBuf {
    let mut d = std::env::current_dir().unwrap_or_default();
    loop {
        if d.join("engine").join("engine.lock.json").exists() {
            return d;
        }
        if !d.pop() {
            return std::env::current_dir().unwrap_or_default();
        }
    }
}

fn expand(s: &str, env: &Env) -> String {
    let corpus = env.root.join("tools").join("corpus").join("out");
    s.replace("{root}", &env.root.to_string_lossy())
        .replace("{corpus}", &corpus.to_string_lossy())
        .replace("{data}", &env.roaming.to_string_lossy())
}

/// `song {1..3000}.mp3` is that many names.
fn numbered(s: &str) -> Vec<String> {
    let range = s.split_once('{').and_then(|(a, rest)| {
        let (range, b) = rest.split_once('}')?;
        let (from, to) = range.split_once("..")?;
        Some((a, from.parse::<u32>().ok()?, to.parse::<u32>().ok()?, b))
    });
    match range {
        Some((a, from, to, b)) => (from..=to).map(|n| format!("{a}{n}{b}")).collect(),
        None => vec![s.to_string()],
    }
}

fn lparam_xy(x: i32, y: i32) -> LPARAM {
    LPARAM((((y as u32 & 0xffff) << 16) | (x as u32 & 0xffff)) as isize)
}

fn post(hwnd: HWND, msg: u32, wp: usize, lp: LPARAM) {
    // SAFETY: posting to the instance's window.
    let _ = unsafe { PostMessageW(Some(hwnd), msg, WPARAM(wp), lp) };
}

fn class_is_main(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    // SAFETY: a sized buffer.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n]) == "MediaForm.Main"
}

fn registered(name: PCWSTR) -> u32 {
    // SAFETY: registering a message name.
    unsafe { RegisterWindowMessageW(name) }
}

/// The strings of a step's or a launch's list, with their placeholders filled in.
fn strings(list: &Value, env: &Env) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(Value::as_str).map(|s| expand(s, env)).collect()
}

/// The program as the case starts it: off-screen, silent, the development instance of `env`.
fn program(env: &Env, case: &Value) -> Command {
    let launch = &case["launch"];
    let mut cmd = Command::new(&env.exe);
    cmd.env("MEDIAFORM_DEV", &env.instance)
        .env("MEDIAFORM_DEV_OFFSCREEN", "1")
        .env("MEDIAFORM_ENGINE_DIR", &env.engine)
        .env_remove("MEDIAFORM_DEV_HC");
    for (k, v) in launch["env"].as_object().into_iter().flatten() {
        cmd.env(k, v.as_str().unwrap_or(""));
    }
    match launch["dpi"].as_u64() {
        Some(d) => cmd.env("MEDIAFORM_DEV_DPI", d.to_string()),
        None => cmd.env_remove("MEDIAFORM_DEV_DPI"),
    };
    cmd
}

/// The main window of this instance in another process than `not`, and that process: found by its title, which ends in
/// the instance's name.
fn window_of_instance(env: &Env, not: u32) -> Option<(HWND, u32)> {
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId};
    use windows::core::BOOL;
    extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        // SAFETY: `lp` points at the vector below while EnumWindows runs.
        unsafe { (*(lp.0 as *mut Vec<HWND>)).push(hwnd) };
        BOOL(1)
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: the callback only uses `all` during the enumeration.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut Vec<HWND> as isize)) };
    let name = format!("MediaForm ({})", env.instance);
    all.into_iter().filter(|h| class_is_main(*h)).find_map(|h| {
        let (mut text, mut id) = ([0u16; 512], 0u32);
        // SAFETY: a sized buffer and an out-pointer.
        let n = unsafe {
            GetWindowThreadProcessId(h, Some(&mut id));
            GetWindowTextW(h, &mut text)
        };
        let title = String::from_utf16_lossy(&text[..n as usize]);
        (id != not && title.ends_with(&name)).then_some((h, id))
    })
}

impl Session {
    /// Starts the program with the case's arguments, or others.
    fn launch(env: &Env, case: &Value, args: Option<&Value>) -> Result<Session, String> {
        let launch = &case["launch"];
        let dpi = launch["dpi"].as_u64().map(|d| d as u32);
        let child = program(env, case)
            .args(strings(args.unwrap_or(&launch["args"]), env))
            .spawn()
            .map_err(|e| format!("could not start MediaForm: {e}"))?;
        let mut s = Session {
            child: child.into(),
            held: None,
            hwnd: HWND::default(),
            seq: 0,
            saved: serde_json::Map::new(),
            dpi,
            exit_code: None,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(h) = crate::firstframe::process_windows(s.child.id)
                .into_iter()
                .find(|h| class_is_main(*h))
            {
                s.hwnd = h;
                break;
            }
            if let Some(code) = s.child.ended(0) {
                return Err(format!("MediaForm exited at start ({code})"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if s.hwnd.is_invalid() {
            s.kill();
            return Err("no window within 10 s".into());
        }
        if let Some(size) = launch["size"].as_array() {
            let (w, h) = (
                size[0].as_i64().unwrap_or(1280) as i32,
                size[1].as_i64().unwrap_or(720) as i32,
            );
            s.set_client_size(w, h);
        }
        Ok(s)
    }

    fn set_client_size(&self, w: i32, h: i32) {
        let (mut wr, mut cr) = (RECT::default(), RECT::default());
        // SAFETY: plain queries and a move that does not activate.
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut wr);
            let _ = GetClientRect(self.hwnd, &mut cr);
            let dw = (wr.right - wr.left) - (cr.right - cr.left);
            let dh = (wr.bottom - wr.top) - (cr.bottom - cr.top);
            let _ = SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                w + dw,
                h + dh,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Asks for `state.json` with a fresh sequence number (posted, so it is answered after earlier input).
    fn dump(&mut self, env: &Env) -> Result<Value, String> {
        self.seq += 1;
        let path = env.roaming.join("state.json");
        post(self.hwnd, registered(w!("MediaForm.Dump")), self.seq, LPARAM(0));
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                    if v["seq"].as_u64() == Some(self.seq as u64) {
                        return Ok(v);
                    }
                }
            }
            if let Some(code) = self.child.ended(0) {
                return Err(format!("MediaForm exited ({code})"));
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        Err("no state dump within 5 s".into())
    }

    fn kill(&mut self) {
        self.child.kill();
    }

    fn close(&mut self) -> Result<(), String> {
        post(self.hwnd, WM_CLOSE, 0, LPARAM(0));
        self.ends("of WM_CLOSE")
    }

    /// The program ends by itself within 5 s, with exit code 0; else it is ended here.
    fn ends(&mut self, of: &str) -> Result<(), String> {
        self.exit_code = self.child.ended(5000);
        match self.exit_code {
            Some(0) => Ok(()),
            Some(code) => Err(format!("exit code {code}")),
            None => {
                self.kill();
                Err(format!("did not exit within 5 s {of}"))
            }
        }
    }

    /// Starts the program again once it has ended, as the case does or with the step's `args`; what the case remembered
    /// stays.
    fn again(&mut self, env: &Env, case: &Value, step: &Value) -> Result<(), String> {
        let next = Session::launch(env, case, step.get("args"))?;
        let (saved, seq) = (std::mem::take(&mut self.saved), self.seq);
        *self = Session { saved, seq, ..next };
        Ok(())
    }

    /// Sends a message and waits for its answer.
    fn send(&self, msg: u32, wp: usize, lp: isize) -> Result<usize, String> {
        let mut answer = 0usize;
        // SAFETY: a message without pointers to the instance's window.
        let sent = unsafe {
            SendMessageTimeoutW(
                self.hwnd,
                msg,
                WPARAM(wp),
                LPARAM(lp),
                SMTO_ABORTIFHUNG,
                5000,
                Some(&mut answer),
            )
        };
        if sent.0 == 0 {
            return Err(format!("the window did not answer message {msg:#06x} within 5 s"));
        }
        Ok(answer)
    }

    fn running(&mut self) -> bool {
        self.child.ended(0).is_none()
    }

    fn client_origin(&self) -> (i32, i32) {
        let mut p = POINT::default();
        // SAFETY: plain query.
        let _ = unsafe { ClientToScreen(self.hwnd, &mut p) };
        (p.x, p.y)
    }
}

/// The point a step names: a control (centre, or `at` fractions) or `[x, y]` in client pixels.
fn point(step: &Value, target: &Value, dump: &Value) -> Result<(i32, i32), String> {
    if let Some(a) = target.as_array() {
        return Ok((
            a[0].as_f64().unwrap_or(0.0) as i32,
            a[1].as_f64().unwrap_or(0.0) as i32,
        ));
    }
    let name = target.as_str().ok_or("a control name or [x, y] is needed")?;
    let c = control(dump, name).ok_or(format!("no control named {name:?} in the dump"))?;
    let (fx, fy) = match step.get("at").and_then(Value::as_array) {
        Some(a) => (
            a[0].as_f64().unwrap_or(0.5),
            a.get(1).and_then(Value::as_f64).unwrap_or(0.5),
        ),
        None => (0.5, 0.5),
    };
    let f = |k: &str| c[k].as_f64().unwrap_or(0.0);
    Ok(((f("x") + f("w") * fx) as i32, (f("y") + f("h") * fy) as i32))
}

fn control<'a>(dump: &'a Value, name: &str) -> Option<&'a Value> {
    dump["controls"].as_array()?.iter().find(|c| c["name"] == name)
}

fn lookup<'a>(dump: &'a Value, path: &str) -> Option<&'a Value> {
    let mut parts = path.split('.');
    let first = parts.next()?;
    let mut cur = if first == "controls" {
        control(dump, parts.next()?)?
    } else {
        dump.get(first)?
    };
    for p in parts {
        cur = match p.parse::<usize>() {
            Ok(i) if cur.is_array() => cur.get(i)?,
            _ => cur.get(p)?,
        };
    }
    Some(cur)
}

fn holds(
    dump: &Value,
    path: &str,
    want: &Value,
    saved: &serde_json::Map<String, Value>,
) -> Result<(), String> {
    let got = lookup(dump, path).cloned().unwrap_or(Value::Null);
    // `{"saved_plus": [name, n]}`: at most the remembered value plus n (memory that must come back, G9.5).
    if let Some(a) = want.get("saved_plus").and_then(Value::as_array) {
        let name = a.first().and_then(Value::as_str).unwrap_or("");
        let plus = a.get(1).and_then(Value::as_f64).unwrap_or(0.0);
        let base = saved.get(name).and_then(Value::as_f64);
        return match (got.as_f64(), base) {
            (Some(g), Some(b)) if g <= b + plus => Ok(()),
            _ => Err(format!(
                "{path} is {got}, remembered {name} was {base:?} (+{plus} allowed)"
            )),
        };
    }
    if let Some(name) = want.get("eq_saved").and_then(Value::as_str) {
        let s = saved.get(name).cloned().unwrap_or(Value::Null);
        return if s == got {
            Ok(())
        } else {
            Err(format!("{path} is {got}, remembered {name} was {s}"))
        };
    }
    let ok = match want {
        Value::Object(o)
            if o.keys().all(|k| {
                ["min", "max", "not", "contains", "len", "eq_path", "ne_path"].contains(&k.as_str())
            }) =>
        {
            let n = got.as_f64();
            o.iter().all(|(k, v)| match k.as_str() {
                "min" => n.zip(v.as_f64()).map(|(a, b)| a >= b).unwrap_or(false),
                "max" => n.zip(v.as_f64()).map(|(a, b)| a <= b).unwrap_or(false),
                "not" => &got != v,
                "contains" => got
                    .as_str()
                    .zip(v.as_str())
                    .map(|(a, b)| a.contains(b))
                    .unwrap_or(false),
                "len" => got.as_array().map(|a| a.len() as u64) == v.as_u64(),
                "eq_path" => v.as_str().and_then(|p| lookup(dump, p)) == Some(&got),
                "ne_path" => v.as_str().and_then(|p| lookup(dump, p)) != Some(&got),
                _ => false,
            })
        }
        Value::Number(_) => got.as_f64() == want.as_f64(),
        _ => &got == want,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{path} is {got}, expected {want}"))
    }
}

fn vk_of(name: &str) -> Option<u16> {
    let n = name.to_ascii_lowercase();
    Some(match n.as_str() {
        "space" => 0x20,
        "enter" | "return" => 0x0D,
        "esc" | "escape" => 0x1B,
        "tab" => 0x09,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "backspace" => 0x08,
        "apps" | "menu" => 0x5D,
        "delete" => 0x2E,
        "comma" | "," => 0xBC,
        "period" | "." => 0xBE,
        "[" => 0xDB,
        "minus" | "-" => 0xBD,
        "plus" | "=" => 0xBB,
        "]" => 0xDD,
        "f10" => 0x79,
        "f11" => 0x7A,
        _ if n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric() => {
            n.as_bytes()[0].to_ascii_uppercase() as u16
        }
        _ if n.starts_with("num") && n.len() == 4 => 0x60 + n[3..].parse::<u16>().ok()?,
        _ => return None,
    })
}

/// A key with its modifiers going down ("Ctrl+Shift+O"), or the keyboard repeating it while it is held.
fn key_down(s: &Session, spec: &str, repeat: bool) -> Result<(), String> {
    let parts: Vec<&str> = spec.split('+').collect();
    let (mods, key) = parts.split_at(parts.len() - 1);
    let vk = vk_of(key[0]).ok_or(format!("unknown key {spec:?}"))? as usize;
    let held = |name: &str| mods.iter().any(|m| m.eq_ignore_ascii_case(name)) as isize;
    // lParam bit 30: the key was down already.
    let again = (repeat as isize) << 30;
    if held("alt") == 1 {
        // Sent, not posted: a posted one also makes the character that Windows beeps for (automated runs are silent).
        s.send(0x0104, vk, 1 | 1 << 29 | again)?;
    } else if held("ctrl") + held("shift") > 0 {
        let bits = held("ctrl") | held("shift") << 1 | (repeat as isize) << 2;
        post(s.hwnd, registered(w!("MediaForm.Key")), vk, LPARAM(bits));
    } else {
        post(s.hwnd, 0x0100, vk, LPARAM(1 | again));
    }
    Ok(())
}

/// The key goes up again. Only the photo view listens for that, and only for keys without modifiers.
fn key_up(s: &Session, spec: &str) {
    if let Some(vk) = vk_of(spec) {
        post(
            s.hwnd,
            0x0101,
            vk as usize,
            LPARAM(0xC000_0001u32 as i32 as isize),
        );
    }
}

fn send_key(s: &Session, spec: &str) -> Result<(), String> {
    key_down(s, spec, false)?;
    key_up(s, spec);
    Ok(())
}

fn copy_data(s: &Session, kind: usize, lines: &[String]) {
    let text: Vec<u16> = lines.join("\0").encode_utf16().chain([0]).collect();
    let cds = COPYDATASTRUCT {
        dwData: kind,
        cbData: (text.len() * 2) as u32,
        lpData: text.as_ptr() as *mut _,
    };
    // SAFETY: the block lives for the synchronous call.
    unsafe {
        let _ = SendMessageTimeoutW(
            s.hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG,
            5000,
            None,
        );
    }
}

fn clear_data(env: &Env) {
    let files = [
        "settings.json",
        "state.json",
        "download.mp4",
        "download.mkv",
        "clipboard.dib",
    ];
    for f in files {
        let _ = std::fs::remove_file(env.roaming.join(f));
    }
    // Screenshots too: the engine refuses a name that exists (case 69).
    for d in [
        env.roaming.join("watch_later"),
        env.local.join("watch_later"),
        env.roaming.join("screenshots"),
        env.roaming.join("updates"),
    ] {
        let _ = std::fs::remove_dir_all(d);
    }
}

const OPS: &[&str] = &[
    "wait",
    "expect",
    "sleep",
    "move",
    "click",
    "dblclick",
    "rclick",
    "drag",
    "key",
    "wheel",
    "drop",
    "size",
    "nc",
    "shot",
    "close",
    "restart",
    "second-launch",
    "exited",
    "print",
    "burst",
    "independent",
    "pixel",
    "click-row",
    "remember",
    "no-overlap",
    "lose-device",
    "hold",
    "warm",
    "copy",
    "kill",
    "end-session",
    "closing",
    "next-launch",
    "files",
    "picture",
];

/// The width and height of a PNG file or of a copied picture (`clipboard.dib`). A folder stands for the one file in it.
fn picture_size(path: &Path) -> Option<(i64, i64)> {
    let file = if path.is_dir() {
        std::fs::read_dir(path).ok()?.flatten().next()?.path()
    } else {
        path.to_path_buf()
    };
    let b = std::fs::read(file).ok()?;
    let four = |at: usize| b.get(at..at + 4)?.try_into().ok();
    if b.starts_with(b"\x89PNG") {
        let n = |at| four(at).map(|b| u32::from_be_bytes(b) as i64);
        Some((n(16)?, n(20)?))
    } else {
        let n = |at| four(at).map(|b| i32::from_le_bytes(b).abs() as i64);
        Some((n(4)?, n(8)?))
    }
}

fn step(env: &Env, case_name: &str, case: &Value, s: &mut Session, st: &Value) -> Result<(), String> {
    let op = st
        .as_object()
        .and_then(|o| o.keys().find(|k| OPS.contains(&k.as_str())))
        .ok_or(format!("unknown step {st}"))?
        .clone();
    let arg = &st[&op];
    match op.as_str() {
        "sleep" => std::thread::sleep(Duration::from_millis(arg.as_u64().unwrap_or(100))),
        "wait" | "expect" => {
            let timeout = if op == "wait" {
                st["timeout"].as_u64().unwrap_or(5000)
            } else {
                0
            };
            let deadline = Instant::now() + Duration::from_millis(timeout);
            let conds = arg.as_object().ok_or("wait needs an object")?;
            loop {
                let d = s.dump(env)?;
                let failed: Vec<String> = conds
                    .iter()
                    .filter_map(|(p, v)| holds(&d, p, v, &s.saved).err())
                    .collect();
                if failed.is_empty() {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err(failed.join("; "));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        "no-overlap" => {
            // plans/02-ui.md §11 item 5: hit areas at least 40×40 (scaled), neighbours never overlapping; and nothing
            // outside the window (a sheet's rows go under its edges as they scroll).
            let d = s.dump(env)?;
            let side = |i: usize| d["client"][i].as_f64().unwrap_or(0.0) + 0.5;
            let scale = d["dpi"].as_f64().unwrap_or(96.0) / 96.0;
            let ctl: Vec<&Value> = d["controls"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|c| c["visible"] == true)
                .collect();
            let r = |c: &Value| {
                let f = |k: &str| c[k].as_f64().unwrap_or(0.0);
                (f("x"), f("y"), f("x") + f("w"), f("y") + f("h"))
            };
            let mut problems = Vec::new();
            for (i, a) in ctl.iter().enumerate() {
                let ra = r(a);
                let inside = ra.0 >= -0.5 && ra.1 >= -0.5 && ra.2 <= side(0) && ra.3 <= side(1);
                if a["layer"] != "Sheet" && !inside {
                    problems.push(format!("{} leaves the window ({ra:?})", a["name"]));
                }
                let big = |k: &str| a[k].as_f64().unwrap_or(0.0) >= 40.0 * scale - 0.5;
                let small_ok = matches!(a["name"].as_str(), Some("seek" | "volume" | "timeright"))
                    || a["layer"] != "Bottom";
                let large_enough = big("w") && big("h");
                if !(small_ok || large_enough) {
                    problems.push(format!("{} is {}×{}", a["name"], a["w"], a["h"]));
                }
                for b in ctl.iter().skip(i + 1).filter(|b| b["layer"] == a["layer"]) {
                    let rb = r(b);
                    let nested = matches!((a["name"].as_str(), b["name"].as_str()), (Some(x), Some(y)) if x.starts_with("sheetrow") && y.starts_with("sheetremove"));
                    if !nested
                        && ra.0 < rb.2 - 0.5
                        && rb.0 < ra.2 - 0.5
                        && ra.1 < rb.3 - 0.5
                        && rb.1 < ra.3 - 0.5
                    {
                        problems.push(format!("{} overlaps {}", a["name"], b["name"]));
                    }
                }
            }
            if !problems.is_empty() {
                return Err(problems.join("; "));
            }
        }
        "remember" => {
            let d = s.dump(env)?;
            for p in arg.as_array().into_iter().flatten().filter_map(Value::as_str) {
                s.saved
                    .insert(p.to_string(), lookup(&d, p).cloned().unwrap_or(Value::Null));
            }
        }
        "click-row" => {
            // A row of the open flyout or sheet, by its label (the start of it is enough).
            let want = arg.as_str().ok_or("click-row needs a label")?;
            let d = s.dump(env)?;
            let find = |key: &str| -> Option<usize> {
                d[key]
                    .as_array()?
                    .iter()
                    .position(|l| l.as_str().map(|l| l.starts_with(want)).unwrap_or(false))
            };
            let name = match (find("flyout_rows"), find("sheet_rows")) {
                (Some(i), _) => format!("flyrow{i}"),
                (None, Some(i)) => format!("sheetrow{i}"),
                _ => return Err(format!("no flyout or sheet row starts with {want:?}")),
            };
            let (x, y) = point(&json!({}), &json!(name), &d)?;
            post(s.hwnd, 0x0200, 0, lparam_xy(x, y));
            post(s.hwnd, 0x0201, 1, lparam_xy(x, y));
            post(s.hwnd, 0x0202, 0, lparam_xy(x, y));
        }
        "move" | "click" | "dblclick" | "rclick" => {
            // Controls that exist only under the pointer (a queue row's remove button) are reached "via" another.
            if let Some(via) = st["via"].as_str() {
                let d = s.dump(env)?;
                let (x, y) = point(&json!({}), &json!(via), &d)?;
                post(s.hwnd, 0x0200, 0, lparam_xy(x, y));
                std::thread::sleep(Duration::from_millis(60));
            }
            // Bars appear on movement, so controls are looked up after a first move into the window.
            let d = s.dump(env)?;
            if !arg.is_array()
                && control(&d, arg.as_str().unwrap_or(""))
                    .map(|c| c["visible"] == false)
                    .unwrap_or(false)
            {
                post(
                    s.hwnd,
                    0x0200,
                    0,
                    lparam_xy(
                        d["client"][0].as_i64().unwrap_or(2) as i32 / 2,
                        d["client"][1].as_i64().unwrap_or(2) as i32 / 2,
                    ),
                );
                std::thread::sleep(Duration::from_millis(60));
            }
            let d = s.dump(env)?;
            let (x, y) = point(st, arg, &d)?;
            let lp = lparam_xy(x, y);
            post(s.hwnd, 0x0200, 0, lp);
            match op.as_str() {
                "click" => {
                    post(s.hwnd, 0x0201, 1, lp);
                    post(s.hwnd, 0x0202, 0, lp);
                }
                "dblclick" => {
                    post(s.hwnd, 0x0201, 1, lp);
                    post(s.hwnd, 0x0202, 0, lp);
                    post(s.hwnd, 0x0203, 1, lp);
                    post(s.hwnd, 0x0202, 0, lp);
                }
                "rclick" => {
                    post(s.hwnd, 0x0204, 2, lp);
                    post(s.hwnd, 0x0205, 0, lp);
                }
                _ => {}
            }
        }
        "drag" => {
            let d = s.dump(env)?;
            let frac = |v: &Value| -> Value {
                match v {
                    Value::Array(_) => v.clone(),
                    _ => json!([v.as_f64().unwrap_or(0.5), 0.5]),
                }
            };
            let a = point(&json!({"at": frac(&st["from"])}), arg, &d)?;
            let b = point(&json!({"at": frac(&st["to"])}), arg, &d)?;
            post(s.hwnd, 0x0200, 0, lparam_xy(a.0, a.1));
            post(s.hwnd, 0x0201, 1, lparam_xy(a.0, a.1));
            for i in 1..=8 {
                let t = i as f64 / 8.0;
                let (x, y) = (
                    a.0 as f64 + (b.0 - a.0) as f64 * t,
                    a.1 as f64 + (b.1 - a.1) as f64 * t,
                );
                post(s.hwnd, 0x0200, 1, lparam_xy(x as i32, y as i32));
                std::thread::sleep(Duration::from_millis(15));
            }
            post(s.hwnd, 0x0202, 0, lparam_xy(b.0, b.1));
        }
        "key" => {
            let key = arg.as_str().ok_or("key needs a string")?;
            for _ in 0..st["times"].as_u64().unwrap_or(1) {
                send_key(s, key)?;
            }
        }
        "wheel" => {
            let d = s.dump(env)?;
            let (x, y) = point(st, arg, &d)?;
            post(s.hwnd, 0x0200, 0, lparam_xy(x, y));
            let (ox, oy) = s.client_origin();
            let delta = st["delta"].as_i64().unwrap_or(120) as i16 as u16 as usize;
            let keys = if st["shift"] == true { 0x0004 } else { 0 };
            let msg = if st["horizontal"] == true { 0x020E } else { 0x020A };
            for _ in 0..st["times"].as_u64().unwrap_or(1) {
                post(s.hwnd, msg, (delta << 16) | keys, lparam_xy(ox + x, oy + y));
            }
        }
        "drop" => {
            let mut lines = vec![if st["append"] == true { "append" } else { "replace" }.to_string()];
            lines.extend(
                arg.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .flat_map(|f| numbered(&expand(f, env)))
                    .map(|p| {
                        std::path::absolute(&p)
                            .map(|a| a.to_string_lossy().into_owned())
                            .unwrap_or(p)
                    }),
            );
            copy_data(s, COPY_DEV_DROP, &lines);
        }
        "lose-device" => copy_data(s, COPY_DEV_COMMAND, &["lose-device".to_string()]),
        "copy" => {
            // `"copy": [from, to]`, with `bytes` only the start of it: a download on its way, and then whole.
            let path = |i: usize| {
                arg[i]
                    .as_str()
                    .map(|p| expand(p, env))
                    .ok_or("copy needs two paths")
            };
            let (from, to) = (path(0)?, path(1)?);
            let mut data = std::fs::read(&from).map_err(|e| format!("copy {from}: {e}"))?;
            if let Some(n) = st["bytes"].as_u64() {
                data.truncate(n as usize);
            }
            if let Some(folder) = Path::new(&to).parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            std::fs::write(&to, data).map_err(|e| format!("copy to {to}: {e}"))?;
        }
        "picture" => {
            let path = expand(arg.as_str().ok_or("picture needs a file or a folder")?, env);
            let want = (st["size"][0].as_i64(), st["size"][1].as_i64());
            let deadline = Instant::now() + Duration::from_millis(st["timeout"].as_u64().unwrap_or(2000));
            loop {
                let size = picture_size(Path::new(&path));
                if size.map(|(w, h)| (Some(w), Some(h))) == Some(want) {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err(format!("{path} is {size:?}, expected {}", st["size"]));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        "warm" => {
            // Reads every file of a folder once, so that timings measure MediaForm and not the drive (the corpus
            // lives on a slow pooled drive on the reference PC; plans/05-photos.md G9.1).
            let dir = expand(arg.as_str().ok_or("warm needs a folder")?, env);
            for e in std::fs::read_dir(&dir)
                .map_err(|e| format!("warm {dir}: {e}"))?
                .flatten()
            {
                let _ = std::fs::read(e.path());
            }
        }
        "hold" => {
            // A held key: down, then the keyboard's repeats at `rate` a second for `ms`, then up.
            let key = arg.as_str().ok_or("hold needs a key")?;
            let ms = st["ms"].as_u64().unwrap_or(1000);
            let every = Duration::from_millis(1000 / st["rate"].as_u64().unwrap_or(30).max(1));
            key_down(s, key, false)?;
            let start = Instant::now();
            let mut next = start + every;
            while start.elapsed() < Duration::from_millis(ms) {
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                key_down(s, key, true)?;
                next += every;
            }
            key_up(s, key);
        }
        "size" => {
            let a = arg.as_array().ok_or("size needs [w, h]")?;
            s.set_client_size(
                a[0].as_i64().unwrap_or(1280) as i32,
                a[1].as_i64().unwrap_or(720) as i32,
            );
        }
        "nc" => {
            let (name, code) = match arg.as_str() {
                Some("min") => ("minimize", 8),
                Some("max") => ("maximize", 9),
                Some("close") => ("close", 20),
                _ => return Err("nc needs min, max or close".into()),
            };
            let d = s.dump(env)?;
            let (x, y) = point(st, &json!(name), &d)?;
            let (ox, oy) = s.client_origin();
            let lp = lparam_xy(ox + x, oy + y);
            post(s.hwnd, 0x00A0, code, lp);
            post(s.hwnd, 0x00A1, code, lp);
            post(s.hwnd, 0x00A2, code, lp);
        }
        "shot" => {
            // Let the compositor show what the last input changed.
            std::thread::sleep(Duration::from_millis(st["settle"].as_u64().unwrap_or(250)));
            let img = crate::shot::capture(s.hwnd).ok_or("the window could not be captured")?;
            let dpi = s.dpi.map(|d| format!("-{d}")).unwrap_or_default();
            let path = env
                .shots
                .join(format!("{case_name}-{}{dpi}.png", arg.as_str().unwrap_or("shot")));
            crate::shot::save_png(&img, &path).map_err(|e| format!("saving {}: {e}", path.display()))?;
        }
        "close" => s.close()?,
        "print" => {
            let d = s.dump(env)?;
            for p in arg.as_array().into_iter().flatten().filter_map(Value::as_str) {
                env.say(format!(
                    "  {p} = {}",
                    lookup(&d, p).cloned().unwrap_or(Value::Null)
                ));
            }
        }
        "exited" => {
            let deadline = Instant::now() + Duration::from_millis(st["timeout"].as_u64().unwrap_or(5000));
            loop {
                if let Some(code) = s.child.ended(0) {
                    if code != 0 {
                        return Err(format!("exit code {code}"));
                    }
                    break;
                }
                if Instant::now() >= deadline {
                    return Err("still running".into());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        "restart" => {
            s.close()?;
            s.again(env, case, st)?;
        }
        "kill" => {
            s.kill();
            s.again(env, case, st)?;
        }
        "end-session" => {
            const WM_QUERYENDSESSION: u32 = 0x0011;
            const WM_ENDSESSION: u32 = 0x0016;
            const CLOSEAPP: isize = 1;
            let (yes, flags) = match arg.as_str() {
                Some("shutdown") => (1, 0),
                Some("setup") => (1, CLOSEAPP),
                Some("cancelled") => (0, 0),
                _ => return Err("end-session needs shutdown, setup or cancelled".into()),
            };
            if s.send(WM_QUERYENDSESSION, 0, flags)? == 0 {
                return Err("the window refuses to end the session".into());
            }
            s.send(WM_ENDSESSION, yes, flags)?;
            if flags == CLOSEAPP {
                s.ends("of an installer's request")?;
                s.again(env, case, st)?;
            } else if yes == 1 {
                if !s.running() {
                    return Err("the program ended before Windows ended it".into());
                }
                s.kill();
                s.again(env, case, st)?;
            }
        }
        "closing" => {
            if arg == "busy" {
                use windows::Win32::System::Threading::{OpenThread, SuspendThread, THREAD_SUSPEND_RESUME};
                use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
                // SAFETY: the instance's own window thread, let go again by `next-launch`.
                unsafe {
                    let id = GetWindowThreadProcessId(s.hwnd, None);
                    let thread = OpenThread(THREAD_SUSPEND_RESUME, false, id).map_err(|e| e.to_string())?;
                    SuspendThread(thread);
                    s.held = Some(OwnedHandle::from_raw_handle(thread.0));
                }
            }
            post(s.hwnd, WM_CLOSE, 0, LPARAM(0));
        }
        "next-launch" => {
            let files = strings(arg, env);
            let sets = if st["each"] == true {
                files.into_iter().map(|f| vec![f]).collect()
            } else {
                vec![files]
            };
            let mut started: Vec<Proc> = Vec::new();
            for set in sets {
                let child = program(env, case).args(set).spawn();
                started.push(
                    child
                        .map_err(|e| format!("could not start MediaForm: {e}"))?
                        .into(),
                );
            }
            if let Some(thread) = s.held.take() {
                use windows::Win32::Foundation::HANDLE;
                // Long enough for the launch to start and send its file.
                std::thread::sleep(Duration::from_millis(500));
                // SAFETY: the thread `closing` held up.
                unsafe { windows::Win32::System::Threading::ResumeThread(HANDLE(thread.as_raw_handle())) };
            }
            let deadline = Instant::now() + Duration::from_secs(8);
            let found = loop {
                let found = window_of_instance(env, s.child.id);
                if found.is_some() || Instant::now() >= deadline {
                    break found;
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            let Some((hwnd, id)) = found else {
                started.iter().for_each(Proc::kill);
                return Err("no launch got a window of its own".into());
            };
            let next = Proc::open(id).ok_or("the new instance ended at once")?;
            let old = std::mem::replace(&mut s.child, next);
            s.hwnd = hwnd;
            for p in started.iter().chain([&old]).filter(|p| p.id != id) {
                match p.ended(5000) {
                    Some(0) => {}
                    Some(code) => {
                        return Err(format!("a launch or the old window ended with exit code {code}"));
                    }
                    None => {
                        p.kill();
                        return Err("a launch or the old window did not end within 5 s".into());
                    }
                }
            }
        }
        "files" => {
            let dir = expand(arg.as_str().ok_or("files needs a folder")?, env);
            let (count, min) = (st["count"].as_u64(), st["min"].as_u64());
            let deadline = Instant::now() + Duration::from_millis(st["timeout"].as_u64().unwrap_or(0));
            loop {
                let files = std::fs::read_dir(&dir).into_iter().flatten().flatten();
                let n = files.filter(|e| e.path().is_file()).count() as u64;
                if count.is_none_or(|c| n == c) && min.is_none_or(|m| n >= m) {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err(format!("{n} files in {dir}"));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        "pixel" => {
            // A pixel of the composed window at a client point: `near` [r,g,b] with `tol`, or `max_luma`.
            std::thread::sleep(Duration::from_millis(st["settle"].as_u64().unwrap_or(250)));
            let d = s.dump(env)?;
            let (x, y) = point(st, arg, &d)?;
            let img = crate::shot::capture(s.hwnd).ok_or("the window could not be captured")?;
            let mut wr = RECT::default();
            // SAFETY: plain query.
            let _ = unsafe { GetWindowRect(s.hwnd, &mut wr) };
            let (ox, oy) = s.client_origin();
            let (r, g, b) = img.pixel((x + ox - wr.left).max(0) as u32, (y + oy - wr.top).max(0) as u32);
            if let Some(n) = st["near"].as_array() {
                let tol = st["tol"].as_i64().unwrap_or(24);
                let want: Vec<i64> = n.iter().map(|v| v.as_i64().unwrap_or(0)).collect();
                if [r, g, b]
                    .iter()
                    .zip(&want)
                    .any(|(a, w)| (*a as i64 - w).abs() > tol)
                {
                    return Err(format!(
                        "pixel ({x},{y}) is ({r},{g},{b}), expected {want:?} ±{tol}"
                    ));
                }
            }
            if let Some(m) = st["max_luma"].as_f64() {
                let luma = 0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64;
                if luma > m {
                    return Err(format!(
                        "pixel ({x},{y}) is ({r},{g},{b}), luma {luma:.0} above {m}"
                    ));
                }
            }
        }
        "independent" => {
            // A launch that must become its own instance: it shows a window of its own, then is closed.
            let mut cmd = Command::new(&env.exe);
            cmd.args(
                arg.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|a| expand(a, env)),
            )
            .env("MEDIAFORM_DEV", &env.instance)
            .env("MEDIAFORM_DEV_OFFSCREEN", "1")
            .env("MEDIAFORM_ENGINE_DIR", &env.engine);
            let mut c = cmd.spawn().map_err(|e| e.to_string())?;
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut found = None;
            while Instant::now() < deadline && found.is_none() {
                found = crate::firstframe::process_windows(c.id())
                    .into_iter()
                    .find(|h| class_is_main(*h));
                if let Ok(Some(st)) = c.try_wait() {
                    return Err(format!(
                        "the launch exited ({st}) instead of opening its own window"
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let Some(h) = found else {
                let _ = c.kill();
                return Err("no window of its own within 10 s".into());
            };
            post(h, WM_CLOSE, 0, LPARAM(0));
            let deadline = Instant::now() + Duration::from_secs(5);
            while !matches!(c.try_wait(), Ok(Some(_))) {
                if Instant::now() >= deadline {
                    let _ = c.kill();
                    return Err("the independent instance did not close".into());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        "second-launch" | "burst" => {
            // second-launch: one process with these arguments; burst: one process per file, all at once.
            let args: Vec<String> = arg
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|a| expand(a, env))
                .collect();
            let sets: Vec<Vec<String>> = if op == "burst" {
                let lead: Vec<String> = if st["append"] == true {
                    vec!["--append".into()]
                } else {
                    vec![]
                };
                args.iter()
                    .map(|f| lead.iter().cloned().chain([f.clone()]).collect())
                    .collect()
            } else {
                vec![args]
            };
            // `late`: {"index": i, "ms": n} holds launch i up for n ms before it hands over (DEC-043).
            let late = (
                st["late"]["index"].as_u64().map(|i| i as usize),
                st["late"]["ms"].as_u64().unwrap_or(0),
            );
            // `stall`: {"index": i, "ms": n} waits n ms before creating launch i, as a stalled process creation
            // delays every launch after it (DEC-043).
            let stall = (
                st["stall"]["index"].as_u64().map(|i| i as usize),
                st["stall"]["ms"].as_u64().unwrap_or(0),
            );
            // `every_ms`: n starts the launches one after another, n ms apart, as quick double-clicks on different
            // files do. `selection`: n tells each launch it came from an n-item Explorer selection (1: a
            // double-click), standing in for Explorer (MEDIAFORM_DEV_SELECTION, DEC-054).
            let every = st["every_ms"].as_u64().unwrap_or(0);
            let selection = st["selection"].as_u64();
            let mut children = Vec::new();
            for (i, set) in sets.into_iter().enumerate() {
                if stall.0 == Some(i) {
                    std::thread::sleep(Duration::from_millis(stall.1));
                }
                if i > 0 && every > 0 {
                    std::thread::sleep(Duration::from_millis(every));
                }
                let mut cmd = Command::new(&env.exe);
                cmd.args(&set)
                    .env("MEDIAFORM_DEV", &env.instance)
                    .env("MEDIAFORM_DEV_OFFSCREEN", "1")
                    .env("MEDIAFORM_ENGINE_DIR", &env.engine)
                    .env_remove("MEDIAFORM_DEV_HANDOVER_DELAY_MS")
                    .env_remove("MEDIAFORM_DEV_SELECTION");
                if late.0 == Some(i) {
                    cmd.env("MEDIAFORM_DEV_HANDOVER_DELAY_MS", late.1.to_string());
                }
                if let Some(n) = selection {
                    cmd.env("MEDIAFORM_DEV_SELECTION", n.to_string());
                }
                children.push(cmd.spawn().map_err(|e| e.to_string())?);
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut lifetimes = Vec::new();
            for c in children.iter_mut() {
                loop {
                    if let Ok(Some(code)) = c.try_wait() {
                        if !code.success() {
                            return Err(format!("a later launch exited with {:?}", code.code()));
                        }
                        lifetimes.push(lifetime_ms(c));
                        break;
                    }
                    if Instant::now() >= deadline {
                        let _ = c.kill();
                        return Err("a later launch did not hand over and exit within 5 s".into());
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            lifetimes.sort_by(f64::total_cmp);
            env.say(format!(
                "  hand-over process lifetime: median {:.1} ms, max {:.1} ms (n={})",
                lifetimes[lifetimes.len() / 2],
                lifetimes[lifetimes.len() - 1],
                lifetimes.len()
            ));
        }
        _ => return Err(format!("unknown step {op}")),
    }
    Ok(())
}

/// Creation to exit of a finished child, from the process's own times.
fn lifetime_ms(c: &Child) -> f64 {
    use windows::Win32::Foundation::{FILETIME, HANDLE};
    use windows::Win32::System::Threading::GetProcessTimes;
    let (mut cr, mut ex, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: the child's handle is open while `c` lives.
    let ok = unsafe { GetProcessTimes(HANDLE(c.as_raw_handle()), &mut cr, &mut ex, &mut k, &mut u) }.is_ok();
    let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 10_000.0;
    if ok { t(ex) - t(cr) } else { f64::NAN }
}

fn run_case(env: &Env, file: &Path) -> (String, Result<(), String>, f64) {
    let t0 = Instant::now();
    let name = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let case: Value = match std::fs::read_to_string(file)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(v) => v,
        Err(e) => return (name, Err(format!("unreadable case: {e}")), 0.0),
    };
    if case["launch"]["keep_data"] != true {
        clear_data(env);
    }
    if let Some(settings) = case["launch"].get("settings") {
        let _ = std::fs::create_dir_all(&env.roaming);
        let _ = std::fs::write(env.roaming.join("settings.json"), settings.to_string());
    }
    if let Some(raw) = case["launch"]["settings_raw"].as_str() {
        let _ = std::fs::create_dir_all(&env.roaming);
        let _ = std::fs::write(env.roaming.join("settings.json"), raw);
    }
    // The app keeps its logs with its settings, in the roaming folder (mf-core paths.rs).
    let error_log = env.roaming.join("logs").join("error.log");
    let error_before = std::fs::metadata(&error_log).and_then(|m| m.modified()).ok();
    let mut s = match Session::launch(env, &case, None) {
        Ok(s) => s,
        Err(e) => return (name, Err(e), t0.elapsed().as_secs_f64()),
    };
    let mut result = Ok(());
    for (i, st) in case["steps"].as_array().into_iter().flatten().enumerate() {
        if let Err(e) = step(env, &name, &case, &mut s, st) {
            result = Err(format!("step {} {}: {e}", i + 1, st));
            break;
        }
    }
    if s.running() {
        let closed = s.close();
        if result.is_ok() {
            result = closed;
        }
    }
    let error_after = std::fs::metadata(&error_log).and_then(|m| m.modified()).ok();
    if result.is_ok() && error_after.is_some() && error_after != error_before {
        result = Err("error.log was written".into());
    }
    (name, result, t0.elapsed().as_secs_f64())
}

fn collect(paths: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        let p = PathBuf::from(p);
        if p.is_dir() {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|f| f.extension().map(|e| e == "json").unwrap_or(false))
                .collect();
            v.sort();
            out.extend(v);
        } else {
            out.push(p);
        }
    }
    out
}

/// What may run beside a case.
#[derive(Clone, PartialEq)]
enum Beside {
    Anything,
    /// It measures time, memory or load (`"alone": true`).
    Nothing,
    /// The cases that name the same group (`"alone": "<group>"`).
    Group(String),
}

fn beside(file: &Path) -> Beside {
    let case = std::fs::read_to_string(file).ok();
    let case = case.and_then(|t| serde_json::from_str::<Value>(&t).ok());
    match case.map(|c| c["alone"].clone()) {
        Some(Value::Bool(true)) => Beside::Nothing,
        Some(Value::String(group)) => Beside::Group(group),
        _ => Beside::Anything,
    }
}

pub fn run(args: &[String], json_out: Option<&Path>) -> i32 {
    let root = repo_root();
    let mut files = Vec::new();
    let mut jobs = 1usize;
    let mut exe = crate::util::built_app();
    let mut shots = root.join("scoreboard").join("local").join("shots").join("ui");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "run" => {}
            "--exe" if i + 1 < args.len() => {
                exe = PathBuf::from(&args[i + 1]);
                i += 1;
            }
            "--instance" => i += 1,
            "--jobs" if i + 1 < args.len() => {
                jobs = args[i + 1].parse().unwrap_or(1).max(1);
                i += 1;
            }
            "--shots" if i + 1 < args.len() => {
                shots = PathBuf::from(&args[i + 1]);
                i += 1;
            }
            other => files.push(other.to_string()),
        }
        i += 1;
    }
    let cases = collect(&files);
    if cases.is_empty() {
        eprintln!(
            "usage: mfcheck ui run <case.json | folder>... [--jobs N] [--exe <MediaForm.exe>] [--shots <folder>] [--instance <name>]"
        );
        return 2;
    }
    let engine = match crate::util::engine_beside(&root) {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("ui: the engine could not be put beside mfcheck: {e}");
            return 1;
        }
    };
    let program = exe.parent().unwrap_or(Path::new("")).to_path_buf();
    if jobs > 1
        && [&program, &engine]
            .iter()
            .any(|d| crate::util::on_a_drive_pool(d))
    {
        println!(
            "ui: one job only: the program is on a StableBit pool (set CARGO_TARGET_DIR to another drive)"
        );
        jobs = 1;
    }
    let started = SystemTime::now();
    let results: Vec<Mutex<Value>> = cases.iter().map(|_| Mutex::default()).collect();
    let one = |env: &Env, i: usize| {
        let (name, r, secs) = run_case(env, &cases[i]);
        let verdict = match &r {
            Ok(()) => format!("PASS {name} ({secs:.1} s)"),
            Err(e) => format!("FAIL {name}: {e}"),
        };
        println!("{}{verdict}", env.said.take());
        *results[i].lock().unwrap_or_else(|e| e.into_inner()) =
            json!({"case": name, "pass": r.is_ok(), "error": r.err(), "seconds": secs});
    };
    let worker = |n: usize| {
        let name = instance(args);
        let name = if n == 1 {
            name.to_string()
        } else {
            format!("{name}{n}")
        };
        Env::new(&root, &exe, &engine, &shots, &name)
    };
    let (mut alone, mut together, mut groups) = (Vec::new(), Vec::new(), Vec::<(String, Vec<usize>)>::new());
    for (i, case) in cases.iter().enumerate() {
        match beside(case) {
            Beside::Anything if jobs > 1 => together.push(i),
            Beside::Group(name) if jobs > 1 => match groups.iter_mut().find(|g| g.0 == name) {
                Some(g) => g.1.push(i),
                None => groups.push((name, vec![i])),
            },
            _ => alone.push(i),
        }
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for n in 1..=jobs.min(together.len()) {
            let (one, worker, together, next) = (&one, &worker, &together, &next);
            s.spawn(move || {
                let env = worker(n);
                while let Some(i) = together.get(next.fetch_add(1, Ordering::Relaxed)) {
                    one(&env, *i);
                }
            });
        }
    });
    // The cases of a group measure beside each other, which is harder on them than being alone. One that fails there is run
    // again by itself, and only that counts.
    for (_, group) in groups {
        let failed = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for (n, i) in group.iter().enumerate() {
                let (worker, failed, cases, results) = (&worker, &failed, &cases, &results);
                s.spawn(move || {
                    let env = worker(n + 1);
                    let (name, r, secs) = run_case(&env, &cases[*i]);
                    match r {
                        Ok(()) => {
                            println!("{}PASS {name} ({secs:.1} s)", env.said.take());
                            *results[*i].lock().unwrap_or_else(|e| e.into_inner()) =
                                json!({"case": name, "pass": true, "error": null, "seconds": secs});
                        }
                        Err(e) => {
                            println!("{}{name} beside its group: {e}; now by itself", env.said.take());
                            failed.lock().unwrap_or_else(|e| e.into_inner()).push(*i);
                        }
                    }
                });
            }
        });
        alone.extend(failed.into_inner().unwrap_or_else(|e| e.into_inner()));
    }
    let env = worker(1);
    for i in alone {
        one(&env, i);
    }
    let results: Vec<Value> = results
        .into_iter()
        .map(|r| r.into_inner().unwrap_or_else(|e| e.into_inner()))
        .collect();
    let passed = results.iter().filter(|r| r["pass"] == true).count();
    println!("ui: {passed}/{} cases passed", cases.len());
    if let Some(p) = json_out {
        let body = json!({
            "started": started.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
            "passed": passed,
            "total": cases.len(),
            "cases": results,
        });
        let _ = std::fs::write(p, serde_json::to_string_pretty(&body).unwrap_or_default());
    }
    if passed == cases.len() { 0 } else { 1 }
}

/// GDI and USER objects of a process.
fn gui_objects(c: &Proc) -> (u32, u32) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetGuiResources};
    let h = HANDLE(c.as_raw_handle());
    // SAFETY: the child's handle is open while `c` lives.
    unsafe {
        (
            GetGuiResources(h, GR_GDIOBJECTS),
            GetGuiResources(h, GR_USEROBJECTS),
        )
    }
}

/// A diagnosis of private bytes: the child's committed private memory summed per allocation, in three classes by the
/// allocation's committed size (under 1 MB: heap segments and small blocks; 1–16 MB; 16 MB and over), as
/// (MB, allocations) each.
fn private_classes(c: &Proc) -> [(f64, u32); 3] {
    use std::collections::HashMap;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Memory::{MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, VirtualQueryEx};
    let h = HANDLE(c.as_raw_handle());
    let mut per_base: HashMap<usize, usize> = HashMap::new();
    let mut at = 0usize;
    loop {
        let mut mbi = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: a query of the child's address space into a local struct; the handle is open while `c` lives.
        let n = unsafe {
            VirtualQueryEx(
                h,
                Some(at as *const _),
                &mut mbi,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if n == 0 || mbi.RegionSize == 0 {
            break;
        }
        if mbi.State == MEM_COMMIT && mbi.Type == MEM_PRIVATE {
            *per_base.entry(mbi.AllocationBase as usize).or_default() += mbi.RegionSize;
        }
        at = mbi.BaseAddress as usize + mbi.RegionSize;
    }
    if std::env::var_os("MFCHECK_SIZES").is_some() {
        let mut mid: Vec<f64> = per_base
            .values()
            .map(|b| *b as f64 / (1024.0 * 1024.0))
            .filter(|mb| *mb >= 1.0)
            .collect();
        mid.sort_by(|a, b| b.total_cmp(a));
        println!(
            "    sizes: {}",
            mid.iter()
                .map(|v| format!("{v:.2}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    let mut out = [(0.0, 0u32); 3];
    for bytes in per_base.values() {
        let mb = *bytes as f64 / (1024.0 * 1024.0);
        let i = if mb < 1.0 {
            0
        } else if mb < 16.0 {
            1
        } else {
            2
        };
        out[i].0 += mb;
        out[i].1 += 1;
    }
    out
}

fn handle_count(c: &Proc) -> u32 {
    use windows::Win32::Foundation::HANDLE;
    let mut n = 0u32;
    // SAFETY: the child's handle is open while `c` lives.
    let _ = unsafe {
        windows::Win32::System::Threading::GetProcessHandleCount(HANDLE(c.as_raw_handle()), &mut n)
    };
    n
}

/// `mfcheck ui soak --minutes N` (G2.5, G5.4): random opens, seeks, keys, fullscreen and resizes against an off-screen
/// instance; samples private bytes, handles, GDI and USER objects. After the warm-up (200 opens of the set, DEC-040)
/// private bytes may grow by at most 5 MB, the lowest of several reference readings at each end (DEC-041, DEC-047), and
/// the object counts stay within ±8; error.log stays empty. `--report`: no warm-up, one reading at each end, and only
/// a clean finish is judged (the mixed-use soak, DEC-042).
/// `--opens N` instead opens N files one after another, each waited for, and applies the same limits.
/// `--only window` (full screen and resizes) and `--only thumbs` (the seek bar's thumbnails) run one activity of mixed
/// use alone: each settles to a level of its own, and B12 for mixed use is measured on them (DEC-042).
/// Diagnoses: `--checkpoint N` (a reading every N opens, or N actions with `--only`, with private memory by
/// allocation size; `MFCHECK_SIZES=1` lists the sizes), `--hold N` (each reading held N seconds), `--warmup-opens N`.
pub fn soak(args: &[String]) -> i32 {
    let root = repo_root();
    let minutes: f64 = args
        .iter()
        .position(|a| a == "--minutes")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(10.0);
    let opens: Option<usize> = args
        .iter()
        .position(|a| a == "--opens")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok());
    // `--exe`: another build, such as the debug build for G1.4.
    let exe = args
        .iter()
        .position(|a| a == "--exe")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(crate::util::built_app);
    let shots = root.join("scoreboard").join("local").join("shots").join("ui");
    let engine = root.join("engine").join("bin");
    let env = Env::new(&root, &exe, &engine, &shots, instance(args));
    clear_data(&env);
    let error_log = env.roaming.join("logs").join("error.log");
    let _ = std::fs::remove_file(&error_log);
    let corpus = env.root.join("tools").join("corpus").join("out");
    // `--every`: every corpus file once, in order, and nothing else (G1.4 with `--exe` naming the debug build).
    let every = args.iter().any(|a| a == "--every");
    let mut files: Vec<String> = Vec::new();
    if every {
        fn walk(dir: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if !matches!(p.extension().and_then(|x| x.to_str()), Some("srt" | "ass")) {
                    out.push(p.to_string_lossy().into_owned());
                }
            }
        }
        for d in [
            "video", "audio", "tracks", "sidecar", "paths", "partial", "fail", "ext",
        ] {
            walk(&corpus.join(d), &mut files);
        }
    } else if args.iter().any(|a| a == "typical") {
        // `--set typical`: a dozen everyday files, met again and again, as a person's own library would be. The
        // engine keeps memory for every format and size it has met (DEC-032), so the whole corpus never settles.
        for f in [
            "perf/perf-1080p30-h264.mp4",
            "ui/ten-minutes.mp4",
            "video/h264.mp4",
            "video/h264.mkv",
            "video/hevc-10bit.mkv",
            "video/av1.mkv",
            "video/vp9.webm",
            "tracks/subs-srt.mkv",
            "tracks/two-audio.mkv",
            "audio/stereo.flac",
            "audio/stereo.mp3",
            "tracks/cover.mp3",
        ] {
            files.push(corpus.join(f).to_string_lossy().into_owned());
        }
    } else {
        for d in ["video", "audio", "tracks", "perf", "ui"] {
            for e in std::fs::read_dir(corpus.join(d)).into_iter().flatten().flatten() {
                let p = e.path();
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if p.is_file() && !name.ends_with(".log") && !name.contains("2160p") {
                    files.push(p.to_string_lossy().into_owned());
                }
            }
        }
    }
    files.sort();
    // `--rounds N` (with --every, a diagnosis): the whole list N times, sampled in the reference state after each
    // round. Costs paid once per format then stop after the first round; a leak per open keeps adding.
    let rounds: usize = args
        .iter()
        .position(|a| a == "--rounds")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .max(1);
    let opens = if every { Some(files.len() * rounds) } else { opens };
    let checkpoint: Option<usize> = args
        .iter()
        .position(|a| a == "--checkpoint")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .filter(|n| *n > 0);
    let only_window = args.windows(2).any(|w| w[0] == "--only" && w[1] == "window");
    let only_thumbs = args.windows(2).any(|w| w[0] == "--only" && w[1] == "thumbs");
    const AWAY: usize = 200;
    let hold: u64 = args
        .iter()
        .position(|a| a == "--hold")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    // The everyday set stays that set: no folder queue leading Next and Previous to the corpus's other formats.
    let typical = args.iter().any(|a| a == "typical");
    let case = json!({ "launch": { "args": [files[0].clone()], "settings": { "resume": false, "queue_folder": !typical } } });
    // `Session::launch` starts the app only; the settings file is written here, as `run_case` does for a case. Until
    // DEC-041 it was not, and every soak ran with the defaults (the folder queue on, resume on).
    let _ = std::fs::create_dir_all(&env.roaming);
    if let Err(e) = std::fs::write(
        env.roaming.join("settings.json"),
        case["launch"]["settings"].to_string(),
    ) {
        println!("FAIL soak: could not write the settings: {e}");
        return 1;
    }
    let mut s = match Session::launch(&env, &case, None) {
        Ok(s) => s,
        Err(e) => {
            println!("FAIL soak: {e}");
            return 1;
        }
    };
    // Fail closed if the app is not running with those settings.
    if let Err(e) = step(
        &env,
        "soak",
        &case,
        &mut s,
        &json!({ "wait": { "settings.queue_folder": !typical, "settings.resume": false }, "timeout": 5000 }),
    ) {
        println!("FAIL soak: the app is not running with the soak's settings: {e}");
        let _ = s.close();
        return 1;
    }
    let mut rng = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move |n: usize| -> usize {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % n.max(1) as u64) as usize
    };
    let total = if opens.is_some() {
        f64::INFINITY
    } else {
        minutes * 60.0
    };
    // `--report` (the mixed-use soak, DEC-042, DEC-044): no warm-up and one reading at each end; the verdict is
    // that the run finished without a failed step, an exit or an error logged, and private bytes and objects are
    // reported, not judged.
    let report = args.iter().any(|a| a == "--report");
    // `--warmup-opens N` (default 200; none with --every or --report, which have no memory verdict).
    let warm_opens: usize = if every || (report && !args.iter().any(|a| a == "--warmup-opens")) {
        0
    } else {
        args.iter()
            .position(|a| a == "--warmup-opens")
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(200)
    };
    let mut baseline: Option<(f64, u32, u32, u32)> = None;
    let mut last = (0.0, 0u32, 0u32, 0u32);
    let (mut actions, mut opened) = (0u64, 0usize);
    let sample = |s: &mut Session, env: &Env| -> Result<(f64, u32, u32, u32), String> {
        let d = s.dump(env)?;
        let (gdi, user) = gui_objects(&s.child);
        Ok((
            d["private_kb"].as_f64().unwrap_or(0.0) / 1024.0,
            handle_count(&s.child),
            gdi,
            user,
        ))
    };
    // The start and end values are read in the same state: a normal window (not full screen, not the mini player)
    // with a 1280×720 client area, one small file open and paused, the pointer away from the seek bar. The value is
    // then the settled one of G1.2 (DEC-029): one sample a second until five in a row lie within 1 MB, from 10 s
    // (the thumbnail engine goes 5 s after the pointer leaves) to 60 s. Swap chains and surfaces follow the window's
    // size, so a run that ended full screen on a large monitor read as growth (DEC-040).
    let reference = corpus
        .join("video")
        .join("h264.mp4")
        .to_string_lossy()
        .into_owned();
    let settle = |s: &mut Session, env: &Env| -> Result<(f64, u32, u32, u32), String> {
        let mode = s.dump(env)?["mode"].as_str().unwrap_or("Normal").to_string();
        if mode != "Normal" {
            send_key(s, if mode == "Mini" { "Esc" } else { "F" })?;
            step(
                env,
                "soak",
                &case,
                s,
                &json!({ "wait": { "mode": "Normal" }, "timeout": 3000 }),
            )?;
        }
        s.set_client_size(1280, 720);
        // Twice: what the file before the reference left is then the reference file's own (DEC-040).
        for _ in 0..2 {
            step(env, "soak", &case, s, &json!({ "drop": [reference] }))?;
            step(
                env,
                "soak",
                &case,
                s,
                &json!({ "wait": { "phase": "Playing", "title": "h264" }, "timeout": 8000 }),
            )?;
            std::thread::sleep(Duration::from_millis(500));
        }
        step(env, "soak", &case, s, &json!({ "move": [200, 150] }))?;
        send_key(s, "Space")?;
        step(
            env,
            "soak",
            &case,
            s,
            &json!({ "wait": { "paused": true }, "timeout": 3000 }),
        )?;
        let t0 = Instant::now();
        let mut curve: Vec<f64> = Vec::new();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let v = sample(s, env)?;
            curve.push(v.0);
            let last5 = &curve[curve.len().saturating_sub(5)..];
            let (lo, hi) = last5
                .iter()
                .fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
            let t = t0.elapsed().as_secs();
            if hold > 0 {
                // `--hold N` (a diagnosis): N seconds in the reference state, the curve printed.
                if t >= hold {
                    println!(
                        "  held {hold} s: {}",
                        curve
                            .iter()
                            .map(|v| format!("{v:.0}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    );
                    return Ok(v);
                }
                continue;
            }
            if (t >= 10 && last5.len() == 5 && hi - lo < 1.0) || t >= 60 {
                return Ok(v);
            }
        }
    };
    // Every 20 actions a sample goes to the trail, with what was open: a climb can then be told from noise.
    let trail_path = crate::util::scratch("soak-trail").join("soak.log");
    let mut trail = std::fs::File::create(&trail_path).ok();
    let mut points: Vec<(f64, f64)> = Vec::new();
    // The warm-up: `warm_opens` files of the set opened one after another, each waited for. The engine's and the
    // driver's pools grow to their working size over the first one to two hundred opens and then stay there (2000
    // opens measured, DEC-040); the baseline is read after it, and the run measured is what follows.
    for i in 0..warm_opens {
        let f = files[next(files.len())].clone();
        let r = step(&env, "soak", &case, &mut s, &json!({ "drop": [f] })).and_then(|_| {
            step(
                &env,
                "soak",
                &case,
                &mut s,
                &json!({ "wait": { "phase": { "not": "Loading" } }, "timeout": 8000 }),
            )
        });
        // A soak of one activity then warms up on that activity (below), which also covers what the window's
        // sizes and full screen cost once (DEC-040, DEC-042).
        if let Err(e) = r {
            println!("FAIL soak: warm-up open {i}: {e}");
            return 1;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // A set of reference readings (DEC-041): what the engine and the driver keep depends on the history of opens,
    // within about ±8 MB and with no climb over 2000 opens, so one reading cannot tell +5 MB. Several readings, five
    // random opens of the set apart, and the lowest is taken: a leak raises that floor, the history moves readings
    // above it. A `--report` soak takes one.
    // The 200-open soak takes seven: its readings fall into three levels about 5 MB apart and the lowest turns up in
    // about four readings of ten, so five missed it about one time in twelve (+5.7 MB once, DEC-047); five opens
    // apart keep it within 5 minutes. The window's readings lie within about 1 MB: five.
    let readings: usize = if report {
        1
    } else if opens.is_some() {
        7
    } else {
        5
    };
    let reading_set = |s: &mut Session,
                       next: &mut dyn FnMut(usize) -> usize,
                       label: &str|
     -> Result<(f64, u32, u32, u32), String> {
        let mut values = Vec::new();
        for j in 0..readings {
            if j > 0 {
                for _ in 0..5 {
                    let f = files[next(files.len())].clone();
                    step(&env, "soak", &case, s, &json!({ "drop": [f] }))?;
                    step(
                        &env,
                        "soak",
                        &case,
                        s,
                        &json!({ "wait": { "phase": { "not": "Loading" } }, "timeout": 8000 }),
                    )?;
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            values.push(settle(s, &env)?);
        }
        let lowest = values.iter().map(|v| v.0).fold(f64::MAX, f64::min);
        println!(
            "  reference readings {label}: {} (lowest {lowest:.1} MB)",
            values
                .iter()
                .map(|v| format!("{:.1}", v.0))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let last = values[values.len() - 1];
        Ok((lowest, last.1, last.2, last.3))
    };
    // A soak of one activity warms up on it too: each activity holds a level of its own above the one the opens
    // leave (DEC-042). The thumbnails reach theirs within 24 actions (547 MB from the first reading on); the window's
    // sizes and full screen within about 120 (366, 420, 425, 431, 430, 431 MB every 40), so 160.
    let activity_warm: u64 = if only_window {
        160
    } else if only_thumbs {
        40
    } else {
        0
    };
    // The activity warms up on the file the run uses (the reference video), not on whatever the opens left: the
    // window's one-time cost is paid at full screen with a picture, which an audio file has not.
    if activity_warm > 0 {
        // The thumbnails decode in software, and each format's first use costs once: a thumbnail of every file of
        // the set first (a step of +20 MB otherwise, 252 → 275 MB).
        if only_thumbs {
            for f in &files {
                let r = step(&env, "soak", &case, &mut s, &json!({ "drop": [f] }))
                    .and_then(|_| {
                        step(
                            &env,
                            "soak",
                            &case,
                            &mut s,
                            &json!({ "wait": { "phase": { "not": "Loading" } }, "timeout": 8000 }),
                        )
                    })
                    .and_then(|_| {
                        step(
                            &env,
                            "soak",
                            &case,
                            &mut s,
                            &json!({ "move": "seek", "at": [0.5, 0.5] }),
                        )
                        .or(Ok(()))
                    });
                if let Err(e) = r {
                    println!("FAIL soak: {e}");
                    return 1;
                }
                std::thread::sleep(Duration::from_millis(800));
                let _ = step(&env, "soak", &case, &mut s, &json!({ "move": [200, 150] }));
            }
        }
        if let Err(e) = settle(&mut s, &env) {
            println!("FAIL soak: {e}");
            return 1;
        }
    }
    if !every && activity_warm == 0 {
        match reading_set(&mut s, &mut next, "after the warm-up") {
            Ok(v) => baseline = Some(v),
            Err(e) => {
                println!("FAIL soak: {e}");
                return 1;
            }
        }
    }
    let mut t0 = Instant::now();
    loop {
        if !every && baseline.is_none() && actions >= activity_warm {
            match reading_set(&mut s, &mut next, "after the warm-up") {
                Ok(v) => baseline = Some(v),
                Err(e) => {
                    println!("FAIL soak: {e}");
                    return 1;
                }
            }
            t0 = Instant::now();
        }
        let elapsed = t0.elapsed().as_secs_f64();
        if (every || baseline.is_some()) && opens.map(|n| opened >= n).unwrap_or(elapsed >= total) {
            break;
        }
        // `--only window`: full screen and resizes only. `--only thumbs`: the pointer over the seek bar (the
        // thumbnail engine), away from it for 6 s every twelfth action (the engine goes after 5 s and is made
        // again), and another file of the set every twelfth (thumbnails of each format). One activity at a time
        // settles to a level of its own; B12 for mixed use is measured on each (DEC-042).
        let r = if opens.is_some() {
            0
        } else if only_window {
            45 + next(16)
        } else if only_thumbs {
            match actions % 12 {
                11 => 0,
                5 => AWAY,
                _ => 81,
            }
        } else {
            next(100)
        };
        let result = match r {
            0..=14 => {
                // Open a file (as a drop) and wait until it plays or fails.
                let f = if every {
                    files[opened % files.len()].clone()
                } else {
                    files[next(files.len())].clone()
                };
                opened += 1;
                let st = json!({ "drop": [f] });
                step(&env, "soak", &case, &mut s, &st).and_then(|_| {
                    step(
                        &env,
                        "soak",
                        &case,
                        &mut s,
                        &json!({ "wait": { "phase": { "not": "Loading" } }, "timeout": 8000 }),
                    )
                })
            }
            15..=44 => {
                let keys = [
                    "Space",
                    "Right",
                    "Left",
                    "L",
                    "J",
                    "Up",
                    "Down",
                    "M",
                    "N",
                    "P",
                    "5",
                    "Home",
                    "]",
                    "[",
                    "Backspace",
                ];
                send_key(&s, keys[next(keys.len())])
            }
            45..=52 => send_key(&s, "F"),
            53..=60 => {
                let sizes = [(1280, 720), (960, 540), (640, 400), (1600, 900)];
                let (w, h) = sizes[next(sizes.len())];
                s.set_client_size(w, h);
                Ok(())
            }
            61..=80 => {
                let d = s.dump(&env);
                if let Ok(d) = d {
                    let (w, h) = (
                        d["client"][0].as_i64().unwrap_or(800) as i32,
                        d["client"][1].as_i64().unwrap_or(600) as i32,
                    );
                    post(
                        s.hwnd,
                        0x0200,
                        0,
                        lparam_xy(next(w.max(1) as usize) as i32, next(h.max(1) as usize) as i32),
                    );
                }
                Ok(())
            }
            81..=90 => step(
                &env,
                "soak",
                &case,
                &mut s,
                &json!({ "move": "seek", "at": [((next(100)) as f64) / 100.0, 0.5] }),
            )
            .or(Ok(())),
            AWAY => step(&env, "soak", &case, &mut s, &json!({ "move": [200, 150] })).map(|_| {
                std::thread::sleep(Duration::from_secs(6));
            }),
            _ => send_key(&s, "Esc"),
        };
        let tail = || {
            let t = std::fs::read_to_string(&error_log).unwrap_or_default();
            t.lines().rev().take(5).collect::<Vec<_>>().join(" | ")
        };
        if let Err(e) = result {
            println!(
                "FAIL soak after {actions} actions ({opened} opens): {e}; error.log: {}",
                tail()
            );
            return 1;
        }
        actions += 1;
        // `--checkpoint N` (a diagnosis): the reference state read every N opens (every N actions with
        // `--only window`), to tell a plateau from a climb.
        let at_checkpoint = checkpoint
            .map(|n| {
                if only_window || only_thumbs {
                    actions % n as u64 == 0
                } else {
                    r <= 14 && opened % n == 0
                }
            })
            .unwrap_or(false);
        if at_checkpoint {
            match settle(&mut s, &env) {
                Ok(v) => {
                    let k = private_classes(&s.child);
                    println!(
                        "  after {opened} opens ({:.0} s): {:.1} MB, handles {}, GDI {}, USER {}; private by allocation: <1 MB {:.1} MB ({}), 1-16 MB {:.1} MB ({}), >=16 MB {:.1} MB ({})",
                        t0.elapsed().as_secs_f64(),
                        v.0,
                        v.1,
                        v.2,
                        v.3,
                        k[0].0,
                        k[0].1,
                        k[1].0,
                        k[1].1,
                        k[2].0,
                        k[2].1
                    )
                }
                Err(e) => println!("  after {opened} opens: {e}"),
            }
        }
        if every && rounds > 1 && r <= 14 && opened % files.len() == 0 {
            match settle(&mut s, &env) {
                Ok(v) => println!(
                    "  round {}: {:.1} MB, handles {}, GDI {}, USER {}",
                    opened / files.len(),
                    v.0,
                    v.1,
                    v.2,
                    v.3
                ),
                Err(e) => println!("  round {}: {e}", opened / files.len()),
            }
        }
        if !s.running() {
            println!(
                "FAIL soak: MediaForm exited after {actions} actions ({opened} opens); error.log: {}",
                tail()
            );
            return 1;
        }
        std::thread::sleep(Duration::from_millis(if opens.is_some() {
            50
        } else {
            150 + next(400) as u64
        }));
        if actions % 20 == 0 {
            if let Ok(d) = s.dump(&env) {
                let (gdi, user) = gui_objects(&s.child);
                let v = (
                    d["private_kb"].as_f64().unwrap_or(0.0) / 1024.0,
                    handle_count(&s.child),
                    gdi,
                    user,
                );
                last = v;
                let at = t0.elapsed().as_secs_f64();
                if baseline.is_some() {
                    points.push((at, v.0));
                }
                if let Some(t) = trail.as_mut() {
                    use std::io::Write;
                    let _ = writeln!(
                        t,
                        "{at:.1} s {:.1} MB handles {} gdi {} user {} | {} {} thumbs {} | {} {} | queue {} folder {}",
                        v.0,
                        v.1,
                        v.2,
                        v.3,
                        d["phase"],
                        d["title"],
                        d["thumbs_active"],
                        d["mode"],
                        d["client"],
                        d["queue"],
                        d["settings"]["queue_folder"]
                    );
                }
            }
        }
    }
    let end = if every {
        settle(&mut s, &env).unwrap_or(last)
    } else {
        match reading_set(&mut s, &mut next, "at the end") {
            Ok(v) => v,
            Err(e) => {
                println!("FAIL soak: {e}");
                let _ = s.close();
                return 1;
            }
        }
    };
    println!(
        "  samples during the run, after warm-up: {}",
        crate::fuzz::trend(&points)
    );
    let _ = s.close();
    let base = baseline.unwrap_or(end);
    println!(
        "  reference state (normal window 1280×720, h264.mp4 paused, settled; lowest of {readings}): after warm-up {:.1} MB, at the end {:.1} MB",
        base.0, end.0
    );
    let grew = end.0 - base.0;
    let (dh, dg, du) = (
        end.1 as i64 - base.1 as i64,
        end.2 as i64 - base.2 as i64,
        end.3 as i64 - base.3 as i64,
    );
    let errors = std::fs::metadata(&error_log).map(|m| m.len()).unwrap_or(0);
    if every {
        // G1.4: the debug assertion of plans/01-engine.md §6.4 never fires and the app survives every file.
        // Failed files are expected to be logged; the log is shown, not held against the run.
        let text = std::fs::read_to_string(&error_log).unwrap_or_default();
        let fired = text.contains("blocking engine call");
        println!(
            "{} every file: {opened} opens of {} files in {:.0} s, MediaForm still running; D8 assertion {}; error.log {} lines",
            if fired { "FAIL" } else { "PASS" },
            files.len(),
            t0.elapsed().as_secs_f64(),
            if fired { "FIRED" } else { "never fired" },
            text.lines().count()
        );
        for l in text.lines().take(12) {
            println!("  {l}");
        }
        return if fired { 1 } else { 0 };
    }
    if report {
        let ok = errors == 0;
        println!(
            "{} soak: {actions} actions, {opened} opens in {:.0} s, finished; reported, not judged (DEC-044): private bytes {grew:+.1} MB, handles {dh:+}, GDI {dg:+}, USER {du:+}; error.log {} bytes",
            if ok { "PASS" } else { "FAIL" },
            t0.elapsed().as_secs_f64(),
            errors
        );
        return if ok { 0 } else { 1 };
    }
    let ok = grew <= 5.0 && dh.abs() <= 8 && dg.abs() <= 8 && du.abs() <= 8 && errors == 0;
    let own = if activity_warm > 0 {
        format!(" and {activity_warm} of its own actions")
    } else {
        String::new()
    };
    println!(
        "{} soak: {actions} actions, {opened} opens in {:.0} s after a warm-up of {warm_opens} opens{own}: private bytes {grew:+.1} MB, handles {dh:+}, GDI {dg:+}, USER {du:+}; error.log {} bytes",
        if ok { "PASS" } else { "FAIL" },
        t0.elapsed().as_secs_f64(),
        errors
    );
    if ok { 0 } else { 1 }
}
