//! `mfcheck ui run <case files or folders>` (plans/04-quality.md §5.3): drives a development instance of
//! MediaForm through JSON cases and checks its state dump. Everything stays off-screen: the instance runs
//! with `MEDIAFORM_DEV_OFFSCREEN=1`, input is posted to its window (never `SendInput`), nothing is
//! activated, and pictures are read with `PrintWindow`.
//!
//! A case: `{ "name", "launch": { "args", "dpi", "size", "keep_data", "settings" }, "steps": [...] }`.
//! Steps (one operation each): `wait` / `expect` {path: expected} (with `timeout` ms), `sleep` ms,
//! `move` / `click` / `dblclick` / `rclick` control-or-[x,y] (optional `at` [fx,fy] inside the control),
//! `drag` control with `from` and `to` fractions, `key` "Ctrl+Shift+O", `wheel` control-or-[x,y] with
//! `delta`, `shift`, `horizontal`, `drop` [files] with `append`, `size` [w,h] (client), `nc` "min" |
//! "max" | "close", `shot` name, `close`, `restart`, `second-launch` [args].
//! Paths: `phase`, `counters.time-pos`, `queue_items.0`, `controls.<name>.<field>`. Expected: a value, or
//! `{"min","max"}`, `{"not": v}`, `{"contains": s}`, `{"len": n}`, `{"eq_path": p}`, `{"ne_path": p}`.
//! Strings may use `{root}` and `{corpus}`.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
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

const INSTANCE: &str = "uitest";
const COPY_DEV_DROP: usize = 0x4D46_0100;

struct Env {
    root: PathBuf,
    exe: PathBuf,
    shots: PathBuf,
    roaming: PathBuf,
    local: PathBuf,
}

struct Session {
    child: Child,
    hwnd: HWND,
    seq: usize,
    saved: serde_json::Map<String, Value>,
    dpi: Option<u32>,
    exit_code: Option<i32>,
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
    s.replace("{root}", &env.root.to_string_lossy()).replace(
        "{corpus}",
        &env.root
            .join("tools")
            .join("corpus")
            .join("out")
            .to_string_lossy(),
    )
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

impl Session {
    fn launch(env: &Env, case: &Value) -> Result<Session, String> {
        let launch = &case["launch"];
        let dpi = launch["dpi"].as_u64().map(|d| d as u32);
        let mut cmd = Command::new(&env.exe);
        for a in launch["args"].as_array().into_iter().flatten() {
            if let Some(s) = a.as_str() {
                cmd.arg(expand(s, env));
            }
        }
        cmd.env("MEDIAFORM_DEV", INSTANCE)
            .env("MEDIAFORM_DEV_OFFSCREEN", "1")
            .env("MEDIAFORM_ENGINE_DIR", env.root.join("engine").join("bin"))
            .env_remove("MEDIAFORM_DEV_HC");
        for (k, v) in launch["env"].as_object().into_iter().flatten() {
            cmd.env(k, v.as_str().unwrap_or(""));
        }
        match dpi {
            Some(d) => cmd.env("MEDIAFORM_DEV_DPI", d.to_string()),
            None => cmd.env_remove("MEDIAFORM_DEV_DPI"),
        };
        let child = cmd
            .spawn()
            .map_err(|e| format!("could not start MediaForm: {e}"))?;
        let mut s = Session {
            child,
            hwnd: HWND::default(),
            seq: 0,
            saved: serde_json::Map::new(),
            dpi,
            exit_code: None,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(h) = crate::firstframe::process_windows(s.child.id())
                .into_iter()
                .find(|h| class_is_main(*h))
            {
                s.hwnd = h;
                break;
            }
            if let Ok(Some(st)) = s.child.try_wait() {
                return Err(format!("MediaForm exited at start ({st})"));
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
            if let Ok(Some(st)) = self.child.try_wait() {
                return Err(format!("MediaForm exited ({st})"));
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        Err("no state dump within 5 s".into())
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn close(&mut self) -> Result<(), String> {
        post(self.hwnd, WM_CLOSE, 0, LPARAM(0));
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(Some(st)) = self.child.try_wait() {
                self.exit_code = st.code();
                return if st.success() {
                    Ok(())
                } else {
                    Err(format!("exit code {:?}", st.code()))
                };
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.kill();
        Err("did not exit within 5 s of WM_CLOSE".into())
    }

    fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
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
        "comma" | "," => 0xBC,
        "period" | "." => 0xBE,
        "[" => 0xDB,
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

fn send_key(s: &Session, spec: &str) -> Result<(), String> {
    let parts: Vec<&str> = spec.split('+').collect();
    let (mods, key) = parts.split_at(parts.len() - 1);
    let vk = vk_of(key[0]).ok_or(format!("unknown key {spec:?}"))?;
    let ctrl = mods.iter().any(|m| m.eq_ignore_ascii_case("ctrl"));
    let shift = mods.iter().any(|m| m.eq_ignore_ascii_case("shift"));
    if ctrl || shift {
        let bits = ctrl as isize | (shift as isize) << 1;
        post(s.hwnd, registered(w!("MediaForm.Key")), vk as usize, LPARAM(bits));
    } else {
        post(s.hwnd, 0x0100, vk as usize, LPARAM(1));
        post(
            s.hwnd,
            0x0101,
            vk as usize,
            LPARAM(0xC000_0001u32 as i32 as isize),
        );
    }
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
    for p in [env.roaming.join("settings.json"), env.roaming.join("state.json")] {
        let _ = std::fs::remove_file(p);
    }
    for d in [env.roaming.join("watch_later"), env.local.join("watch_later")] {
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
];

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
        "key" => send_key(s, arg.as_str().ok_or("key needs a string")?)?,
        "wheel" => {
            let d = s.dump(env)?;
            let (x, y) = point(st, arg, &d)?;
            post(s.hwnd, 0x0200, 0, lparam_xy(x, y));
            let (ox, oy) = s.client_origin();
            let delta = st["delta"].as_i64().unwrap_or(120) as i16 as u16 as usize;
            let keys = if st["shift"] == true { 0x0004 } else { 0 };
            let msg = if st["horizontal"] == true { 0x020E } else { 0x020A };
            post(s.hwnd, msg, (delta << 16) | keys, lparam_xy(ox + x, oy + y));
        }
        "drop" => {
            let mut lines = vec![if st["append"] == true { "append" } else { "replace" }.to_string()];
            lines.extend(
                arg.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|f| {
                        let p = expand(f, env);
                        std::path::absolute(&p)
                            .map(|a| a.to_string_lossy().into_owned())
                            .unwrap_or(p)
                    }),
            );
            copy_data(s, COPY_DEV_DROP, &lines);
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
                println!("  {p} = {}", lookup(&d, p).cloned().unwrap_or(Value::Null));
            }
        }
        "exited" => {
            let deadline = Instant::now() + Duration::from_millis(st["timeout"].as_u64().unwrap_or(5000));
            loop {
                if let Ok(Some(code)) = s.child.try_wait() {
                    if !code.success() {
                        return Err(format!("exit code {:?}", code.code()));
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
            *s = Session::launch(env, case)?;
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
            .env("MEDIAFORM_DEV", INSTANCE)
            .env("MEDIAFORM_DEV_OFFSCREEN", "1")
            .env("MEDIAFORM_ENGINE_DIR", env.root.join("engine").join("bin"));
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
            let mut children = Vec::new();
            for set in sets {
                let mut cmd = Command::new(&env.exe);
                cmd.args(&set)
                    .env("MEDIAFORM_DEV", INSTANCE)
                    .env("MEDIAFORM_DEV_OFFSCREEN", "1")
                    .env("MEDIAFORM_ENGINE_DIR", env.root.join("engine").join("bin"));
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
            println!(
                "  hand-over process lifetime: median {:.1} ms, max {:.1} ms (n={})",
                lifetimes[lifetimes.len() / 2],
                lifetimes[lifetimes.len() - 1],
                lifetimes.len()
            );
        }
        _ => return Err(format!("unknown step {op}")),
    }
    Ok(())
}

/// Creation to exit of a finished child, from the process's own times.
fn lifetime_ms(c: &Child) -> f64 {
    use std::os::windows::io::AsRawHandle;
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
    let error_log = env.local.join("logs").join("error.log");
    let error_before = std::fs::metadata(&error_log).and_then(|m| m.modified()).ok();
    let mut s = match Session::launch(env, &case) {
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

pub fn run(args: &[String], json_out: Option<&Path>) -> i32 {
    let root = repo_root();
    let mut files = Vec::new();
    let mut exe = root.join("target").join("release").join("MediaForm.exe");
    let mut shots = root.join("scoreboard").join("local").join("shots").join("ui");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "run" => {}
            "--exe" if i + 1 < args.len() => {
                exe = PathBuf::from(&args[i + 1]);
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
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    let localappdata = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();
    let env = Env {
        root,
        exe,
        shots,
        roaming: appdata.join(format!("MediaForm.{INSTANCE}")),
        local: localappdata.join(format!("MediaForm.{INSTANCE}")),
    };
    let cases = collect(&files);
    if cases.is_empty() {
        eprintln!("usage: mfcheck ui run <case.json | folder>... [--exe <MediaForm.exe>] [--shots <folder>]");
        return 2;
    }
    let started = SystemTime::now();
    let mut results = Vec::new();
    let mut passed = 0;
    for f in &cases {
        let (name, r, secs) = run_case(&env, f);
        match &r {
            Ok(()) => {
                passed += 1;
                println!("PASS {name} ({secs:.1} s)");
            }
            Err(e) => println!("FAIL {name}: {e}"),
        }
        results.push(json!({"case": name, "pass": r.is_ok(), "error": r.err(), "seconds": secs}));
    }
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
