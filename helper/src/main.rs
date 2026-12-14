//! dms-capture: screenshots on top of `dms screenshot`, plus fixed-size captures,
//! a delay timer and a recent-captures list. No dependencies, no daemon.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Default, PartialEq)]
struct Opts {
    mode: String,
    size: Option<(u32, u32)>,
    output: Option<String>,
    delay: u64,
    cursor: bool,
    format: String,
    quality: u32,
    dir: Option<PathBuf>,
    clipboard: bool,
    file: bool,
    notify: bool,
}

/// The settings field takes "~/Pictures": no shell expands it for us.
fn expand_home(path: &str) -> PathBuf {
    let home = env::var("HOME").unwrap_or_default();
    match path.strip_prefix('~') {
        Some("") => PathBuf::from(home),
        Some(rest) if rest.starts_with('/') => PathBuf::from(format!("{home}{rest}")),
        _ => PathBuf::from(path),
    }
}

fn parse_size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.to_lowercase().split_once('x').map(|(a, b)| (a.to_string(), b.to_string()))?;
    let (w, h): (u32, u32) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w >= 16 && h >= 16 && w <= 16384 && h <= 16384).then_some((w, h))
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { mode: "region".into(), format: "png".into(), quality: 90, clipboard: true, file: true, notify: true, ..Default::default() };
    let mut i = 0;
    let next = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).cloned().ok_or(format!("{name} needs a value"))
    };
    if let Some(first) = args.first() {
        if !first.starts_with("--") {
            o.mode = first.clone();
            i = 1;
        }
    }
    while i < args.len() {
        match args[i].as_str() {
            "--size" => {
                let v = next(&mut i, "--size")?;
                o.size = Some(parse_size(&v).ok_or(format!("bad size '{v}', use WIDTHxHEIGHT"))?);
            }
            "--output" => o.output = Some(next(&mut i, "--output")?),
            "--delay" => o.delay = next(&mut i, "--delay")?.parse().map_err(|_| "bad --delay")?,
            "--cursor" => o.cursor = true,
            "--format" => o.format = next(&mut i, "--format")?,
            "--quality" => o.quality = next(&mut i, "--quality")?.parse().map_err(|_| "bad --quality")?,
            "--dir" => o.dir = Some(expand_home(&next(&mut i, "--dir")?)),
            "--no-clipboard" => o.clipboard = false,
            "--no-file" => o.file = false,
            "--no-notify" => o.notify = false,
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }
    if !["region", "full", "window", "all", "output", "last", "scroll", "size"].contains(&o.mode.as_str()) {
        return Err(format!("unknown mode '{}'", o.mode));
    }
    if o.mode == "size" && o.size.is_none() {
        return Err("mode 'size' needs --size WIDTHxHEIGHT".into());
    }
    if o.mode == "output" && o.output.is_none() {
        return Err("mode 'output' needs --output NAME".into());
    }
    if !["png", "jpg", "jpeg"].contains(&o.format.as_str()) {
        return Err("format must be png or jpg".into());
    }
    Ok(o)
}

/// Arguments for the built-in `dms screenshot` command.
fn dms_args(o: &Opts) -> Vec<String> {
    let mut a = vec!["screenshot".to_string(), o.mode.clone(), "--json".into()];
    if o.mode == "output" {
        a.push("-o".into());
        a.push(o.output.clone().unwrap_or_default());
    }
    a.push(format!("--cursor={}", if o.cursor { "on" } else { "off" }));
    a.push("-f".into());
    a.push(o.format.clone());
    a.push("-q".into());
    a.push(o.quality.to_string());
    if let Some(d) = &o.dir {
        a.push("-d".into());
        a.push(d.display().to_string());
    }
    if !o.clipboard {
        a.push("--no-clipboard".into());
    }
    if !o.file {
        a.push("--no-file".into());
    }
    if !o.notify {
        a.push("--no-notify".into());
    }
    a
}

/// Where a w×h rectangle centred on (cx, cy) lands, kept inside an output of ow×oh at (ox, oy).
fn centred_rect(cx: i32, cy: i32, w: u32, h: u32, out: (i32, i32, u32, u32)) -> (i32, i32, u32, u32) {
    let (ox, oy, ow, oh) = out;
    let w = w.min(ow);
    let h = h.min(oh);
    let x = (cx - w as i32 / 2).clamp(ox, ox + ow as i32 - w as i32);
    let y = (cy - h as i32 / 2).clamp(oy, oy + oh as i32 - h as i32);
    (x, y, w, h)
}

/// "eDP-1: 1920x1080+0+0 scale=2 ..." -> (x, y, w, h)
fn parse_outputs(text: &str) -> Vec<(i32, i32, u32, u32)> {
    text.lines()
        .filter_map(|l| {
            let geo = l.split_whitespace().nth(1)?;
            let (dim, pos) = geo.split_once('+')?;
            let (w, h) = dim.split_once('x')?;
            let (x, y) = pos.split_once('+')?;
            Some((x.parse().ok()?, y.parse().ok()?, w.parse().ok()?, h.parse().ok()?))
        })
        .collect()
}

fn run_text(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).stderr(Stdio::inherit()).output().map_err(|e| format!("{cmd}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{cmd} exited with {}", out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The reason out of `{"status":"error","error":"..."}`, which `dms screenshot` prints when it fails.
fn error_reason(json: &str) -> Option<String> {
    let rest = json.split_once("\"error\":\"")?.1;
    rest.split_once('"').map(|(reason, _)| reason.to_string()).filter(|r| !r.is_empty())
}

fn dms_shot(o: &Opts) -> Result<String, String> {
    let out = Command::new("dms").args(dms_args(o)).stderr(Stdio::inherit()).output().map_err(|e| format!("dms: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() {
        return Err(error_reason(&text).unwrap_or_else(|| format!("dms screenshot exited with {}", out.status)));
    }
    Ok(text)
}

fn capture_dir(o: &Opts) -> PathBuf {
    o.dir.clone().unwrap_or_else(|| {
        let home = env::var("HOME").unwrap_or_default();
        Path::new(&home).join("Pictures").join("Screenshots")
    })
}

/// A readable local time for file names, to the millisecond so quick shots do not overwrite each other.
fn timestamp() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    run_text("date", &["+%Y-%m-%d_%H-%M-%S"]).map(|t| format!("{t}.{:03}", since.subsec_millis())).unwrap_or_else(|_| since.as_millis().to_string())
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn fixed_size(o: &Opts) -> Result<String, String> {
    let (w, h) = o.size.unwrap();
    let outs = parse_outputs(&run_text("dms", &["screenshot", "list"])?);
    if outs.is_empty() {
        return Err("no outputs found".into());
    }
    let pt = run_text("slurp", &["-p", "-f", "%x %y"])?;
    let mut it = pt.split_whitespace().map(|v| v.parse::<i32>());
    let (cx, cy) = match (it.next(), it.next()) {
        (Some(Ok(x)), Some(Ok(y))) => (x, y),
        _ => return Err("selection cancelled".into()),
    };
    let out = outs.iter().find(|(x, y, ow, oh)| cx >= *x && cy >= *y && cx < x + *ow as i32 && cy < y + *oh as i32).copied().unwrap_or(outs[0]);
    let (x, y, w, h) = centred_rect(cx, cy, w, h, out);
    let dir = capture_dir(o);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ext = if o.format == "png" { "png" } else { "jpg" };
    let path = dir.join(format!("screenshot_{}x{}_{}.{ext}", w, h, timestamp()));
    let geo = format!("{x},{y} {w}x{h}");
    let mut grim = Command::new("grim");
    grim.args(["-g", &geo, "-t", if ext == "png" { "png" } else { "jpeg" }]);
    if ext == "jpg" {
        grim.args(["-q", &o.quality.to_string()]);
    }
    if o.cursor {
        grim.arg("-c");
    }
    let st = grim.arg(&path).status().map_err(|e| format!("grim: {e}"))?;
    if !st.success() {
        return Err("grim failed".into());
    }
    if o.clipboard {
        if let Ok(f) = fs::File::open(&path) {
            let _ = Command::new("dms").args(["cl", "copy", "-t", if ext == "png" { "image/png" } else { "image/jpeg" }]).stdin(f).status();
        }
    }
    let p = path.display().to_string();
    if o.notify {
        let _ = Command::new("dms").args(["notify", "-a", "Capture", "Screenshot saved", &format!("{w}x{h}"), "--file", &p]).status();
    }
    Ok(format!("{{\"status\":\"success\",\"path\":{},\"width\":{w},\"height\":{h}}}", json_str(&p)))
}

fn shot(args: &[String]) -> Result<(), String> {
    let o = parse(args)?;
    if o.delay > 0 {
        sleep(Duration::from_secs(o.delay.min(60)));
    }
    let json = if o.mode == "size" {
        fixed_size(&o)?
    } else {
        // `dms screenshot` does not create a missing folder.
        if let Some(d) = &o.dir {
            fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        dms_shot(&o)?
    };
    println!("{json}");
    Ok(())
}

/// Newest image files first: JSON array of {path, name, bytes, modified}.
fn list(args: &[String]) -> Result<(), String> {
    let mut dir = capture_dir(&Opts::default());
    let mut limit = 12usize;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" => { i += 1; dir = expand_home(args.get(i).ok_or("--dir needs a value")?); }
            "--limit" => { i += 1; limit = args.get(i).and_then(|v| v.parse().ok()).ok_or("bad --limit")?; }
            o => return Err(format!("unknown option '{o}'")),
        }
        i += 1;
    }
    let mut items: Vec<(u64, PathBuf, u64)> = fs::read_dir(&dir)
        .map(|rd| rd.filter_map(|e| e.ok()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| matches!(e.path().extension().and_then(|x| x.to_str()), Some("png" | "jpg" | "jpeg")))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
            Some((t, e.path(), m.len()))
        })
        .collect();
    items.sort_by_key(|a| std::cmp::Reverse(a.0));
    let rows: Vec<String> = items
        .into_iter()
        .take(limit)
        .map(|(t, p, n)| format!("{{\"path\":{},\"name\":{},\"bytes\":{n},\"modified\":{t}}}", json_str(&p.display().to_string()), json_str(&p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())))
        .collect();
    println!("[{}]", rows.join(","));
    Ok(())
}

fn usage() {
    eprintln!("usage:
  dms-capture shot [region|full|window|all|output|last|scroll|size] [--size WxH] [--output NAME]
                   [--delay S] [--cursor] [--format png|jpg] [--quality N] [--dir D]
                   [--no-clipboard] [--no-file] [--no-notify]
  dms-capture list [--dir D] [--limit N]");
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        Some("shot") => shot(&args[1..]),
        Some("list") => list(&args[1..]),
        _ => { usage(); std::process::exit(2) }
    };
    if let Err(e) = res {
        println!("{{\"status\":\"error\",\"error\":{}}}", json_str(&e));
        eprintln!("dms-capture: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn parses_modes_and_flags() {
        let o = parse(&v(&["full", "--delay", "3", "--cursor", "--format", "jpg", "--quality", "80"])).unwrap();
        assert_eq!((o.mode.as_str(), o.delay, o.cursor, o.format.as_str(), o.quality), ("full", 3, true, "jpg", 80));
        assert!(o.clipboard && o.file && o.notify);
    }
    #[test]
    fn default_mode_is_region() { assert_eq!(parse(&v(&[])).unwrap().mode, "region"); }
    #[test]
    fn size_mode_needs_size() {
        assert!(parse(&v(&["size"])).is_err());
        assert_eq!(parse(&v(&["size", "--size", "1280x720"])).unwrap().size, Some((1280, 720)));
    }
    #[test]
    fn rejects_bad_input() {
        assert!(parse(&v(&["size", "--size", "10x10"])).is_err());
        assert!(parse(&v(&["size", "--size", "abc"])).is_err());
        assert!(parse(&v(&["nonsense"])).is_err());
        assert!(parse(&v(&["full", "--format", "gif"])).is_err());
        assert!(parse(&v(&["output"])).is_err());
        assert!(parse(&v(&["full", "--bogus"])).is_err());
    }
    #[test]
    fn builds_dms_command() {
        let o = parse(&v(&["output", "--output", "DP-1", "--no-clipboard", "--cursor"])).unwrap();
        let a = dms_args(&o);
        assert_eq!(&a[..3], ["screenshot", "output", "--json"]);
        assert!(a.contains(&"--no-clipboard".to_string()) && a.contains(&"--cursor=on".to_string()));
        assert!(a.windows(2).any(|w| w == ["-o", "DP-1"]));
    }
    #[test]
    fn centres_and_clamps_rectangles() {
        let out = (0, 0, 1920, 1080);
        assert_eq!(centred_rect(960, 540, 1280, 720, out), (320, 180, 1280, 720));
        assert_eq!(centred_rect(10, 10, 1280, 720, out), (0, 0, 1280, 720));
        assert_eq!(centred_rect(1900, 1070, 1280, 720, out), (640, 360, 1280, 720));
        assert_eq!(centred_rect(100, 100, 4000, 3000, out), (0, 0, 1920, 1080));
    }
    #[test]
    fn parses_output_list() {
        let o = parse_outputs("eDP-1: 1920x1080+0+0 scale=2 transform=normal\nDP-1: 2560x1440+1920+0 scale=1");
        assert_eq!(o, vec![(0, 0, 1920, 1080), (1920, 0, 2560, 1440)]);
    }
    #[test]
    fn tilde_in_dir_is_expanded() {
        let home = env::var("HOME").unwrap_or_default();
        assert_eq!(parse(&v(&["full", "--dir", "~/Shots"])).unwrap().dir.unwrap(), PathBuf::from(format!("{home}/Shots")));
        assert_eq!(expand_home("/a/~b"), PathBuf::from("/a/~b"));
    }
    #[test]
    fn file_names_are_readable_and_distinct() {
        let a = timestamp();
        sleep(Duration::from_millis(5));
        assert!(a.len() == "2026-12-13_10-00-00.000".len() && a != timestamp());
    }
    #[test]
    fn reads_the_reason_of_a_failed_capture() {
        assert_eq!(error_reason(r#"{"status":"error","error":"no outputs"}"#).as_deref(), Some("no outputs"));
        assert_eq!(error_reason("garbage"), None);
    }
    #[test]
    fn escapes_json() { assert_eq!(json_str("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\""); }
}
