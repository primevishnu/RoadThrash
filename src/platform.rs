//! Platform integration, rotating logger, crash reporting, atomic persistence,
//! PII redaction, and runtime window icon generation.
//!
//! Zero external dependencies: uses only `std` and Win32 FFI under `#[cfg(windows)]`.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP_NAME: &str = "ROAD THRASH: WGSL";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_DATA_FOLDER: &str = "RoadThrashWGSL";
pub const SCHEMA_VERSION: u32 = 1;

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_JSON_DEPTH: usize = 32;
const MAX_DATA_BYTES: u64 = 64 * 1024;
static NEXT_TEMP_FILE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static LOGGER: OnceLock<Logger> = OnceLock::new();
static HEADLESS: AtomicBool = AtomicBool::new(false);

struct Logger {
    file: Mutex<Option<File>>,
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;

    pub const MB_OK: u32 = 0x0000_0000;
    pub const MB_ICONERROR: u32 = 0x0000_0010;
    pub const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    pub const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    pub const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    #[link(name = "user32")]
    extern "system" {
        pub fn MessageBoxW(
            hwnd: *mut c_void,
            lp_text: *const u16,
            lp_caption: *const u16,
            u_type: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn AttachConsole(dw_process_id: u32) -> i32;
        pub fn MoveFileExW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            dw_flags: u32,
        ) -> i32;
    }

    pub fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_headless() -> bool {
    HEADLESS.load(Ordering::Relaxed)
        || env::var("ROAD_THRASH_HEADLESS")
            .map(|v| v == "1")
            .unwrap_or(false)
}

/// Enable or disable headless mode (suppresses native error dialogs).
pub fn set_headless(v: bool) {
    HEADLESS.store(v, Ordering::Relaxed);
}

/// Returns `%LOCALAPPDATA%\RoadThrashWGSL`, falling back to
/// `%USERPROFILE%\.road_thrash_wgsl` or `.`.
pub fn app_data_dir() -> PathBuf {
    if let Some(local) = env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local).join(APP_DATA_FOLDER);
    }
    if let Some(home) = env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(home).join(".road_thrash_wgsl");
    }
    PathBuf::from(".")
}

/// Returns the logs directory inside `app_data_dir()`.
pub fn logs_dir() -> PathBuf {
    app_data_dir().join("logs")
}

/// Replaces `%USERPROFILE%` path prefixes (case-insensitive on Windows) and
/// `\Users\<name>\` path segments with `%USERPROFILE%\` so logs and crash
/// reports do not leak local usernames.
pub fn redact_pii(s: &str) -> String {
    let profile = env::var("USERPROFILE").ok();
    redact_pii_with_profile(s, profile.as_deref())
}

fn redact_pii_with_profile(s: &str, user_profile: Option<&str>) -> String {
    let step1 = match user_profile.map(|p| p.trim_end_matches(['\\', '/'])) {
        Some(prefix) if !prefix.is_empty() => replace_profile_prefix(s, prefix),
        _ => s.to_string(),
    };
    replace_users_segments(&step1)
}

fn is_path_sep(b: u8) -> bool {
    b == b'\\' || b == b'/'
}

fn is_boundary_after_profile(b: u8) -> bool {
    !(b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
}

fn starts_with_eq(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.len() >= needle.len() && haystack[..needle.len()].eq_ignore_ascii_case(needle)
}

fn replace_profile_prefix(s: &str, prefix: &str) -> String {
    let bytes = s.as_bytes();
    let pbytes = prefix.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if starts_with_eq(&bytes[i..], pbytes) {
            let after = i + pbytes.len();
            if after < bytes.len() && is_path_sep(bytes[after]) {
                out.push_str("%USERPROFILE%\\");
                i = after + 1;
                continue;
            } else if after == bytes.len() || is_boundary_after_profile(bytes[after]) {
                out.push_str("%USERPROFILE%");
                i = after;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn replace_users_segments(s: &str) -> String {
    let bytes = s.as_bytes();
    let marker = b"\\Users\\";
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + marker.len() <= bytes.len() && bytes[i..i + marker.len()].eq_ignore_ascii_case(marker)
        {
            let has_drive = i >= 2 && bytes[i - 1] == b':' && bytes[i - 2].is_ascii_alphabetic();
            let valid_before =
                has_drive || i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            if valid_before {
                let name_start = i + marker.len();
                let mut name_end = name_start;
                while name_end < bytes.len() {
                    let b = bytes[name_end];
                    if is_path_sep(b)
                        || b.is_ascii_whitespace()
                        || matches!(b, b'"' | b'\'' | b':' | b')' | b']' | b',' | b';' | b'>' | b'<')
                    {
                        break;
                    }
                    name_end += 1;
                }
                let name = &bytes[name_start..name_end];
                let valid_name = !name.is_empty()
                    && name != b"."
                    && name != b".."
                    && !name.contains(&b'%');
                if valid_name {
                    if has_drive && out.len() >= 2 {
                        let ob = out.as_bytes();
                        if ob[ob.len() - 1] == b':' && ob[ob.len() - 2].is_ascii_alphabetic() {
                            out.pop();
                            out.pop();
                        }
                    }
                    if name_end < bytes.len() && is_path_sep(bytes[name_end]) {
                        out.push_str("%USERPROFILE%\\");
                        i = name_end + 1;
                    } else {
                        out.push_str("%USERPROFILE%");
                        i = name_end;
                    }
                    continue;
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Initializes the global rotating file logger under `logs_dir()`.
/// Rotates `road_thrash.log` to `road_thrash.log.1` if it exceeds 2 MB.
pub fn init_logging() {
    let _ = LOGGER.get_or_init(|| {
        let dir = logs_dir();
        let _ = fs::create_dir_all(&dir);
        let log_path = dir.join("road_thrash.log");
        if let Ok(meta) = fs::metadata(&log_path) {
            if meta.len() > MAX_LOG_BYTES {
                let backup = dir.join("road_thrash.log.1");
                let _ = fs::remove_file(&backup);
                let _ = fs::rename(&log_path, &backup);
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .ok();
        Logger {
            file: Mutex::new(file),
        }
    });
}

fn log_write(level: &str, msg: &str) {
    let Some(logger) = LOGGER.get() else {
        return;
    };
    let redacted = redact_pii(msg);
    let line = format!("[{}] [{}] {}\n", unix_secs(), level, redacted);
    let mut guard = logger.file.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ref mut file) = *guard {
        let _ = file.write_all(line.as_bytes());
        let _ = file.flush();
    }
}

pub fn log_info(msg: &str) {
    log_write("INFO", msg);
}

pub fn log_warn(msg: &str) {
    log_write("WARN", msg);
}

pub fn log_error(msg: &str) {
    log_write("ERROR", msg);
}

/// Attaches to the parent process console on Windows so CLI flags such as
/// `--help`, `--version`, `--diag`, and `--snapshot` print cleanly when built
/// with `#![windows_subsystem = "windows"]`.
pub fn attach_parent_console() {
    #[cfg(windows)]
    unsafe {
        let _ = win32::AttachConsole(win32::ATTACH_PARENT_PROCESS);
    }
}

/// Displays a native Win32 error dialog (`MB_OK | MB_ICONERROR`).
/// Falls back to writing to stderr in headless mode or on non-Windows targets.
pub fn show_error_dialog(title: &str, body: &str) {
    let redacted_body = redact_pii(body);
    if is_headless() {
        let _ = writeln!(io::stderr(), "{}: {}", title, redacted_body);
        return;
    }
    #[cfg(windows)]
    unsafe {
        let wide_title = win32::to_wide_null(title);
        let wide_body = win32::to_wide_null(&redacted_body);
        let _ = win32::MessageBoxW(
            std::ptr::null_mut(),
            wide_body.as_ptr(),
            wide_title.as_ptr(),
            win32::MB_OK | win32::MB_ICONERROR,
        );
    }
    #[cfg(not(windows))]
    {
        let _ = writeln!(io::stderr(), "{}: {}", title, redacted_body);
    }
}

/// Installs a global panic hook that writes a PII-redacted crash report to
/// `logs\crash-<unix_secs>.txt`, logs an error, and displays an error dialog
/// (unless headless mode is active).
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let ts = unix_secs();
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("<unnamed>");
        let location = match info.location() {
            Some(loc) => format!("{}:{}:{}", loc.file(), loc.line(), loc.column()),
            None => "<unknown>".to_string(),
        };
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            info.to_string()
        };

        let raw_report = format!(
            "APP: {APP_NAME}\nVERSION: {APP_VERSION}\nTIMESTAMP_UNIX: {ts}\nTHREAD: {thread_name}\nLOCATION: {location}\nMESSAGE: {payload}\n"
        );
        let redacted = redact_pii(&raw_report);

        let dir = logs_dir();
        let _ = fs::create_dir_all(&dir);
        let crash_path = dir.join(format!("crash-{ts}.txt"));
        let _ = fs::write(&crash_path, redacted.as_bytes());

        log_error(&format!(
            "PANIC on thread '{thread_name}' at {location}: {payload} (report: {})",
            crash_path.display()
        ));

        let dialog_body = format!(
            "The application encountered a fatal error and must close.\n\nLocation: {location}\nMessage: {payload}\n\nCrash report:\n{}",
            crash_path.display()
        );
        show_error_dialog(&format!("{APP_NAME} - Fatal Error"), &dialog_body);
    }));
}

// ============================================================================
// Atomic file write & backup helpers
// ============================================================================

fn tmp_path_for(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    let sequence = NEXT_TEMP_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    os.push(format!(".{}.{}.tmp", std::process::id(), sequence));
    PathBuf::from(os)
}

fn read_data(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(MAX_DATA_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_DATA_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "data file exceeds 64 KiB"));
    }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn bak_path_for(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

fn atomic_write_file(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }
    }
    let tmp = tmp_path_for(path);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("failed to create temp file '{}': {e}", tmp.display()))?;
    let write_result = file.write_all(contents.as_bytes()).and_then(|()| file.sync_all());
    drop(file);
    let result = write_result
        .map_err(|e| format!("failed to write temp file '{}': {e}", tmp.display()))
        .and_then(|()| replace_file_atomic(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn replace_file_atomic(tmp: &Path, dest: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let src_w = win32::to_wide_null(&tmp.to_string_lossy());
        let dst_w = win32::to_wide_null(&dest.to_string_lossy());
        let ok = unsafe {
            win32::MoveFileExW(
                src_w.as_ptr(),
                dst_w.as_ptr(),
                win32::MOVEFILE_REPLACE_EXISTING | win32::MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        let os_err = io::Error::last_os_error();
        Err(format!(
            "failed to replace '{}' with '{}': {os_err}",
            dest.display(),
            tmp.display()
        ))
    }
    #[cfg(not(windows))]
    {
        fs::rename(tmp, dest).map_err(|e| {
            format!(
                "failed to replace '{}' with '{}': {e}",
                dest.display(),
                tmp.display()
            )
        })
    }
}

// ============================================================================
// Persistent data structs
// ============================================================================

#[derive(Clone, Debug, PartialEq)]
pub struct SaveData {
    pub schema_version: u32,
    pub cash: u32,
    pub wins: u32,
    pub total_kos: u32,
    pub total_races: u32,
    pub owned_mask: u8,
    pub selected_bike: usize,
    pub upgrades: [u8; 4],
    pub best_times_ms: [u32; 6],
    pub best_places: [u8; 6],
}

impl Default for SaveData {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            cash: 1500,
            wins: 0,
            total_kos: 0,
            total_races: 0,
            owned_mask: 1,
            selected_bike: 0,
            upgrades: [0; 4],
            best_times_ms: [0; 6],
            best_places: [0; 6],
        }
    }
}

impl SaveData {
    fn sanitize(&mut self) {
        self.schema_version = SCHEMA_VERSION;
        // Only bikes 0..=5 exist, and bike 0 is always owned.
        self.owned_mask = (self.owned_mask & 0b0011_1111) | 1;
        self.selected_bike = self.selected_bike.min(5);
        if (self.owned_mask & (1u8 << self.selected_bike)) == 0 {
            self.selected_bike = 0;
        }
        for u in &mut self.upgrades {
            *u = (*u).min(4);
        }
        for p in &mut self.best_places {
            if *p != 0 {
                *p = (*p).clamp(1, 121);
            }
        }
    }

    fn to_json(&self) -> String {
        let mut s = self.clone();
        s.sanitize();
        format!(
            "{{\n  \"schema_version\": {},\n  \"cash\": {},\n  \"wins\": {},\n  \"total_kos\": {},\n  \"total_races\": {},\n  \"owned_mask\": {},\n  \"selected_bike\": {},\n  \"upgrades\": [{}, {}, {}, {}],\n  \"best_times_ms\": [{}, {}, {}, {}, {}, {}],\n  \"best_places\": [{}, {}, {}, {}, {}, {}]\n}}\n",
            s.schema_version,
            s.cash,
            s.wins,
            s.total_kos,
            s.total_races,
            s.owned_mask,
            s.selected_bike,
            s.upgrades[0],
            s.upgrades[1],
            s.upgrades[2],
            s.upgrades[3],
            s.best_times_ms[0],
            s.best_times_ms[1],
            s.best_times_ms[2],
            s.best_times_ms[3],
            s.best_times_ms[4],
            s.best_times_ms[5],
            s.best_places[0],
            s.best_places[1],
            s.best_places[2],
            s.best_places[3],
            s.best_places[4],
            s.best_places[5],
        )
    }

    fn from_json(input: &str) -> Result<Self, String> {
        let root = parse_json_object(input)?;
        let mut out = Self::default();
        for (k, v) in root {
            match k.as_str() {
                "schema_version" => out.schema_version = v.as_u32_clamped("schema_version")?,
                "cash" => out.cash = v.as_u32_clamped("cash")?,
                "wins" => out.wins = v.as_u32_clamped("wins")?,
                "total_kos" => out.total_kos = v.as_u32_clamped("total_kos")?,
                "total_races" => out.total_races = v.as_u32_clamped("total_races")?,
                "owned_mask" => out.owned_mask = v.as_u8_clamped("owned_mask")?,
                "selected_bike" => {
                    out.selected_bike = v.as_u32_clamped("selected_bike")? as usize;
                }
                "upgrades" => {
                    let arr = v.as_array("upgrades")?;
                    for (i, item) in arr.iter().take(4).enumerate() {
                        out.upgrades[i] = item.as_u8_clamped("upgrades[]")?;
                    }
                }
                "best_times_ms" => {
                    let arr = v.as_array("best_times_ms")?;
                    for (i, item) in arr.iter().take(6).enumerate() {
                        out.best_times_ms[i] = item.as_u32_clamped("best_times_ms[]")?;
                    }
                }
                "best_places" => {
                    let arr = v.as_array("best_places")?;
                    for (i, item) in arr.iter().take(6).enumerate() {
                        out.best_places[i] = item.as_u8_clamped("best_places[]")?;
                    }
                }
                _ => {}
            }
        }
        out.sanitize();
        Ok(out)
    }

    fn load_from_path(path: &Path) -> (Self, &'static str) {
        let raw = match read_data(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::default(), "NEW"),
            Err(e) => {
                let bak = bak_path_for(path);
                let _ = fs::copy(path, &bak);
                log_warn(&format!(
                    "Failed to read save file '{}': {e}; backed up to '{}'",
                    path.display(),
                    bak.display()
                ));
                return (Self::default(), "RECOVERED");
            }
        };
        match Self::from_json(&raw) {
            Ok(data) => (data, "OK"),
            Err(e) => {
                let bak = bak_path_for(path);
                let _ = fs::copy(path, &bak);
                log_warn(&format!(
                    "Corrupt save file '{}': {e}; backed up to '{}'",
                    path.display(),
                    bak.display()
                ));
                (Self::default(), "RECOVERED")
            }
        }
    }

    fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self.to_json();
        atomic_write_file(path, &json)
    }

    /// Loads `save.json` from `app_data_dir()`.
    /// Returns `(data, status)` where `status` is `"OK"`, `"NEW"`, or `"RECOVERED"`.
    pub fn load() -> (Self, &'static str) {
        Self::load_from_path(&app_data_dir().join("save.json"))
    }

    /// Atomically writes `save.json` to `app_data_dir()`.
    pub fn save(&self) -> Result<(), String> {
        self.save_to_path(&app_data_dir().join("save.json"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsData {
    pub schema_version: u32,
    pub fullscreen: bool,
    pub frame_pacing: u8,
    pub backend_pref: u8,
    pub render_scale_pct: u8,
    pub master_volume: f32,
    pub music_enabled: bool,
    pub auto_gas: bool,
    pub steer_sens: f32,
    pub show_telemetry: bool,
    pub reduce_motion: bool,
}

impl Default for SettingsData {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            fullscreen: false,
            frame_pacing: 0,
            backend_pref: 0,
            render_scale_pct: 100,
            master_volume: 0.85,
            music_enabled: true,
            auto_gas: false,
            steer_sens: 1.0,
            show_telemetry: false,
            reduce_motion: false,
        }
    }
}

impl SettingsData {
    fn snap_render_scale(pct: u8) -> u8 {
        if pct <= 87 {
            75
        } else if pct <= 112 {
            100
        } else {
            125
        }
    }

    fn sanitize(&mut self) {
        self.schema_version = SCHEMA_VERSION;
        self.frame_pacing = self.frame_pacing.min(4);
        self.backend_pref = self.backend_pref.min(2);
        self.render_scale_pct = Self::snap_render_scale(self.render_scale_pct);
        self.master_volume = if self.master_volume.is_finite() {
            self.master_volume.clamp(0.0, 1.0)
        } else {
            0.85
        };
        self.steer_sens = if self.steer_sens.is_finite() {
            self.steer_sens.clamp(0.6, 1.5)
        } else {
            1.0
        };
    }

    fn to_json(&self) -> String {
        let mut s = self.clone();
        s.sanitize();
        format!(
            "{{\n  \"schema_version\": {},\n  \"fullscreen\": {},\n  \"frame_pacing\": {},\n  \"backend_pref\": {},\n  \"render_scale_pct\": {},\n  \"master_volume\": {},\n  \"music_enabled\": {},\n  \"auto_gas\": {},\n  \"steer_sens\": {},\n  \"show_telemetry\": {},\n  \"reduce_motion\": {}\n}}\n",
            s.schema_version,
            s.fullscreen,
            s.frame_pacing,
            s.backend_pref,
            s.render_scale_pct,
            format_f32(s.master_volume),
            s.music_enabled,
            s.auto_gas,
            format_f32(s.steer_sens),
            s.show_telemetry,
            s.reduce_motion,
        )
    }

    fn from_json(input: &str) -> Result<Self, String> {
        let root = parse_json_object(input)?;
        let mut out = Self::default();
        for (k, v) in root {
            match k.as_str() {
                "schema_version" => out.schema_version = v.as_u32_clamped("schema_version")?,
                "fullscreen" => out.fullscreen = v.as_bool("fullscreen")?,
                "frame_pacing" => out.frame_pacing = v.as_u8_clamped("frame_pacing")?,
                "backend_pref" => out.backend_pref = v.as_u8_clamped("backend_pref")?,
                "render_scale_pct" => {
                    out.render_scale_pct = v.as_u8_clamped("render_scale_pct")?;
                }
                "master_volume" => out.master_volume = v.as_f32("master_volume")?,
                "music_enabled" => out.music_enabled = v.as_bool("music_enabled")?,
                "auto_gas" => out.auto_gas = v.as_bool("auto_gas")?,
                "steer_sens" => out.steer_sens = v.as_f32("steer_sens")?,
                "show_telemetry" => out.show_telemetry = v.as_bool("show_telemetry")?,
                "reduce_motion" => out.reduce_motion = v.as_bool("reduce_motion")?,
                _ => {}
            }
        }
        out.sanitize();
        Ok(out)
    }

    fn load_from_path(path: &Path) -> Self {
        let raw = match read_data(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                let bak = bak_path_for(path);
                let _ = fs::copy(path, &bak);
                log_warn(&format!(
                    "Failed to read settings file '{}': {e}; backed up to '{}'",
                    path.display(),
                    bak.display()
                ));
                return Self::default();
            }
        };
        match Self::from_json(&raw) {
            Ok(data) => data,
            Err(e) => {
                let bak = bak_path_for(path);
                let _ = fs::copy(path, &bak);
                log_warn(&format!(
                    "Corrupt settings file '{}': {e}; backed up to '{}'",
                    path.display(),
                    bak.display()
                ));
                Self::default()
            }
        }
    }

    fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self.to_json();
        atomic_write_file(path, &json)
    }

    /// Loads `settings.json` from `app_data_dir()`.
    pub fn load() -> Self {
        Self::load_from_path(&app_data_dir().join("settings.json"))
    }

    /// Atomically writes `settings.json` to `app_data_dir()`.
    pub fn save(&self) -> Result<(), String> {
        self.save_to_path(&app_data_dir().join("settings.json"))
    }
}

fn format_f32(v: f32) -> String {
    let s = format!("{v:.4}");
    let trimmed = s.trim_end_matches('0');
    if trimmed.ends_with('.') {
        format!("{trimmed}0")
    } else {
        trimmed.to_string()
    }
}

// ============================================================================
// Minimal hand-rolled JSON parser
// ============================================================================

enum JsonValue {
    Bool(bool),
    Number(String),
    Array(Vec<JsonValue>),
    Other,
}

impl JsonValue {
    fn as_bool(&self, field: &str) -> Result<bool, String> {
        match self {
            JsonValue::Bool(b) => Ok(*b),
            _ => Err(format!("expected bool for field '{field}'")),
        }
    }

    fn as_u32_clamped(&self, field: &str) -> Result<u32, String> {
        match self {
            JsonValue::Number(s) => {
                if let Ok(v) = s.parse::<u32>() {
                    Ok(v)
                } else if let Ok(v) = s.parse::<i64>() {
                    if v < 0 {
                        Ok(0)
                    } else {
                        Ok(v.min(u32::MAX as i64) as u32)
                    }
                } else if let Ok(v) = s.parse::<f64>() {
                    if !v.is_finite() {
                        Err(format!("non-finite number for field '{field}'"))
                    } else {
                        Ok(v.clamp(0.0, u32::MAX as f64).round() as u32)
                    }
                } else {
                    Err(format!("invalid number '{s}' for field '{field}'"))
                }
            }
            _ => Err(format!("expected number for field '{field}'")),
        }
    }

    fn as_u8_clamped(&self, field: &str) -> Result<u8, String> {
        Ok(self.as_u32_clamped(field)?.min(u8::MAX as u32) as u8)
    }

    fn as_f32(&self, field: &str) -> Result<f32, String> {
        match self {
            JsonValue::Number(s) => s
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("invalid float '{s}' for field '{field}'")),
            _ => Err(format!("expected number for field '{field}'")),
        }
    }

    fn as_array(&self, field: &str) -> Result<&[JsonValue], String> {
        match self {
            JsonValue::Array(items) => Ok(items.as_slice()),
            _ => Err(format!("expected array for field '{field}'")),
        }
    }
}

struct JsonParser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            src: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len()
            && matches!(self.src[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn consume_literal(&mut self, lit: &[u8]) -> bool {
        if self.src.len() - self.pos >= lit.len()
            && &self.src[self.pos..self.pos + lit.len()] == lit
        {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, String> {
        if depth > MAX_JSON_DEPTH {
            return Err("JSON nesting too deep".to_string());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => {
                let _ = self.parse_object(depth + 1)?;
                Ok(JsonValue::Other)
            }
            Some(b'[') => self.parse_array(depth + 1).map(JsonValue::Array),
            Some(b'"') => {
                let _ = self.parse_string()?;
                Ok(JsonValue::Other)
            }
            Some(b't') => {
                if self.consume_literal(b"true") {
                    Ok(JsonValue::Bool(true))
                } else {
                    Err("invalid literal".to_string())
                }
            }
            Some(b'f') => {
                if self.consume_literal(b"false") {
                    Ok(JsonValue::Bool(false))
                } else {
                    Err("invalid literal".to_string())
                }
            }
            Some(b'n') => {
                if self.consume_literal(b"null") {
                    Ok(JsonValue::Other)
                } else {
                    Err("invalid literal".to_string())
                }
            }
            Some(b'-' | b'0'..=b'9') => self.parse_number().map(JsonValue::Number),
            Some(c) => Err(format!("unexpected byte 0x{c:02x}")),
            None => Err("unexpected end of JSON input".to_string()),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Vec<(String, JsonValue)>, String> {
        if self.peek() != Some(b'{') {
            return Err("expected '{'".to_string());
        }
        self.pos += 1;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(entries);
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err("expected ':' after object key".to_string());
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(entries);
                }
                _ => return Err("expected ',' or '}' in object".to_string()),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<Vec<JsonValue>, String> {
        if self.peek() != Some(b'[') {
            return Err("expected '['".to_string());
        }
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(items);
        }
        loop {
            let val = self.parse_value(depth)?;
            items.push(val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(items);
                }
                _ => return Err("expected ',' or ']' in array".to_string()),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err("expected '\"'".to_string());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            match b {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    let esc = self.peek().ok_or("unterminated escape sequence")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            } else {
                                out.push('\u{FFFD}');
                            }
                        }
                        _ => return Err(format!("invalid escape '\\{}'", esc as char)),
                    }
                }
                0x00..=0x1F => return Err("unescaped control character in string".to_string()),
                _ => {
                    let s = std::str::from_utf8(&self.src[self.pos..])
                        .map_err(|_| "invalid UTF-8 in JSON string".to_string())?;
                    let ch = s.chars().next().ok_or("unterminated string")?;
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
        Err("unterminated JSON string".to_string())
    }

    fn parse_hex4(&mut self) -> Result<u32, String> {
        if self.src.len() - self.pos < 4 {
            return Err("truncated \\u escape".to_string());
        }
        let hex = std::str::from_utf8(&self.src[self.pos..self.pos + 4])
            .map_err(|_| "invalid \\u escape".to_string())?;
        self.pos += 4;
        u32::from_str_radix(hex, 16).map_err(|_| "invalid hex in \\u escape".to_string())
    }

    fn parse_number(&mut self) -> Result<String, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err("invalid number".to_string()),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return Err("invalid fractional number".to_string());
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err("invalid exponent in number".to_string());
            }
        }
        let s = std::str::from_utf8(&self.src[start..self.pos])
            .map_err(|_| "invalid UTF-8 in number".to_string())?;
        Ok(s.to_string())
    }
}

fn parse_json_object(input: &str) -> Result<Vec<(String, JsonValue)>, String> {
    let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut parser = JsonParser::new(input);
    parser.skip_ws();
    let entries = parser.parse_object(1)?;
    parser.skip_ws();
    if parser.pos != parser.src.len() {
        return Err("trailing characters after JSON root".to_string());
    }
    Ok(entries)
}

// ============================================================================
// Runtime app icon generator (RGBA8)
// ============================================================================

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smoothstep_aa(dist: f32, px: f32) -> f32 {
    clamp01(0.5 - dist / px.max(1e-5))
}

fn blend_over(dst: &mut [f32; 4], src: [f32; 4]) {
    let sa = clamp01(src[3]);
    let da = clamp01(dst[3]);
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        *dst = [0.0; 4];
        return;
    }
    for c in 0..3 {
        dst[c] = (src[c] * sa + dst[c] * da * (1.0 - sa)) / out_a;
    }
    dst[3] = out_a;
}

fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let out_x = qx.max(0.0);
    let out_y = qy.max(0.0);
    (out_x * out_x + out_y * out_y).sqrt() + qx.max(qy).min(0.0) - r
}

fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = clamp01((pax * bax + pay * bay) / denom);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

/// Generates a stylized `ROAD THRASH: WGSL` emblem as tightly packed RGBA8 pixels
/// (`size * size * 4` bytes) suitable for `winit::window::Icon::from_rgba`.
///
/// Features a rounded carbon-fiber dark square, metallic outer border, angled
/// cyan/orange racing chevron, and crisp white speed stripe.
pub fn generate_app_icon_rgba(size: u32) -> Vec<u8> {
    if size == 0 {
        return Vec::new();
    }
    let w = size as usize;
    let mut out = vec![0u8; w * w * 4];
    let inv = 1.0 / size as f32;
    let aa = 2.0 * inv; // normalized units per pixel in [-1, 1]

    for y in 0..w {
        let ny = ((y as f32 + 0.5) * inv) * 2.0 - 1.0;
        for x in 0..w {
            let nx = ((x as f32 + 0.5) * inv) * 2.0 - 1.0;

            let box_d = sd_rounded_box(nx, ny, 0.90, 0.90, 0.24);
            let outer_a = smoothstep_aa(box_d, aa);
            if outer_a <= 0.0 {
                continue;
            }

            // Carbon-fiber diagonal weave base.
            let u = (x as f32 + y as f32) * (16.0 * inv);
            let v = (x as f32 - y as f32) * (16.0 * inv);
            let cell = ((u.floor() as i32) + (v.floor() as i32)) & 1;
            let weave = if cell == 0 { 0.032 } else { -0.022 };
            let grad_y = clamp01(0.5 - ny * 0.55);
            let mut base_r = 0.055 + 0.035 * grad_y + weave;
            let mut base_g = 0.072 + 0.052 * grad_y + weave;
            let mut base_b = 0.105 + 0.080 * grad_y + weave;

            // Subtle radial glow behind chevron.
            let rad2 = (nx * 0.9) * (nx * 0.9) + (ny * 1.1) * (ny * 1.1);
            let glow = (-rad2 * 3.0).exp() * 0.14;
            base_r += glow * 0.45;
            base_g += glow * 0.85;
            base_b += glow * 1.15;

            let mut acc = [clamp01(base_r), clamp01(base_g), clamp01(base_b), 1.0];

            // Metallic cyan upper racing chevron arm.
            let d_cyan = sd_segment(nx, ny, -0.52, -0.46, 0.34, 0.02) - 0.145;
            let a_cyan = smoothstep_aa(d_cyan, aa);
            if a_cyan > 0.0 {
                let t = clamp01((nx + 0.55) / 0.95);
                let shade = clamp01(0.75 + 0.35 * (0.5 - (ny + 0.2)));
                let col = [
                    clamp01(lerp(0.05, 0.20, t) * shade),
                    clamp01(lerp(0.68, 0.96, t) * shade),
                    clamp01(lerp(0.88, 1.00, t) * shade),
                    a_cyan,
                ];
                blend_over(&mut acc, col);
            }

            // Fiery metallic orange lower racing chevron arm.
            let d_orange = sd_segment(nx, ny, -0.52, 0.46, 0.34, -0.02) - 0.145;
            let a_orange = smoothstep_aa(d_orange, aa);
            if a_orange > 0.0 {
                let t = clamp01((nx + 0.55) / 0.95);
                let col = [
                    clamp01(lerp(0.92, 1.00, t)),
                    clamp01(lerp(0.28, 0.58, t)),
                    clamp01(lerp(0.05, 0.14, t)),
                    a_orange,
                ];
                blend_over(&mut acc, col);
            }

            // Crisp white diagonal speed stripe cutting across the chevron tip.
            let d_stripe = sd_segment(nx, ny, -0.18, 0.52, 0.56, -0.44) - 0.068;
            let a_stripe = smoothstep_aa(d_stripe, aa);
            if a_stripe > 0.0 {
                blend_over(&mut acc, [0.97, 0.98, 1.0, a_stripe]);
            }

            // Subtle cyan/silver outer rim border.
            let border_dist = (box_d + 0.048).abs() - 0.036;
            let a_border = smoothstep_aa(border_dist, aa);
            if a_border > 0.0 {
                let rim_t = clamp01(0.5 - (nx * 0.4 + ny * 0.6));
                let rim_col = [
                    lerp(0.22, 0.72, rim_t),
                    lerp(0.32, 0.88, rim_t),
                    lerp(0.42, 0.98, rim_t),
                    a_border * 0.92,
                ];
                blend_over(&mut acc, rim_col);
            }

            // Inner dark bevel line separating carbon body from metallic rim.
            let inner_dist = (box_d + 0.095).abs() - 0.012;
            let a_inner = smoothstep_aa(inner_dist, aa);
            if a_inner > 0.0 {
                blend_over(&mut acc, [0.02, 0.03, 0.05, a_inner * 0.65]);
            }

            let idx = (y * w + x) * 4;
            out[idx] = (clamp01(acc[0]) * 255.0 + 0.5) as u8;
            out[idx + 1] = (clamp01(acc[1]) * 255.0 + 0.5) as u8;
            out[idx + 2] = (clamp01(acc[2]) * 255.0 + 0.5) as u8;
            out[idx + 3] = (clamp01(outer_a) * 255.0 + 0.5) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_test_dir(name: &str) -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "road_thrash_platform_test_{}_{}_{}",
            name,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn save_data_round_trip_and_overwrite() {
        let dir = temp_test_dir("save_rt");
        let path = dir.join("save.json");

        let save = SaveData {
            schema_version: SCHEMA_VERSION,
            cash: 42_500,
            wins: 12,
            total_kos: 37,
            total_races: 19,
            owned_mask: 0b0001_0111,
            selected_bike: 4,
            upgrades: [3, 2, 4, 1],
            best_times_ms: [101_000, 95_400, 0, 120_333, 88_120, 0],
            best_places: [1, 2, 0, 15, 121, 0],
        };

        save.save_to_path(&path).unwrap();
        let (loaded, status) = SaveData::load_from_path(&path);
        assert_eq!(status, "OK");
        assert_eq!(loaded, save);

        // Overwrite existing file cleanly via atomic replace.
        let mut updated = save.clone();
        updated.cash = 99_999;
        updated.wins = 13;
        updated.save_to_path(&path).unwrap();
        let (loaded2, status2) = SaveData::load_from_path(&path);
        assert_eq!(status2, "OK");
        assert_eq!(loaded2, updated);
        assert!(fs::read_dir(&dir).unwrap().flatten().all(|entry| entry.path().extension().is_none_or(|ext| ext != "tmp")));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_data_round_trip() {
        let dir = temp_test_dir("settings_rt");
        let path = dir.join("settings.json");

        let settings = SettingsData {
            schema_version: SCHEMA_VERSION,
            fullscreen: true,
            frame_pacing: 3,
            backend_pref: 2,
            render_scale_pct: 125,
            master_volume: 0.625,
            music_enabled: false,
            auto_gas: true,
            steer_sens: 1.35,
            show_telemetry: true,
            reduce_motion: true,
        };

        settings.save_to_path(&path).unwrap();
        let loaded = SettingsData::load_from_path(&path);
        assert_eq!(loaded, settings);
        assert!(fs::read_dir(&dir).unwrap().flatten().all(|entry| entry.path().extension().is_none_or(|ext| ext != "tmp")));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_data_missing_returns_new_default() {
        let dir = temp_test_dir("save_new");
        let path = dir.join("save.json");
        let (loaded, status) = SaveData::load_from_path(&path);
        assert_eq!(status, "NEW");
        assert_eq!(loaded, SaveData::default());
        assert_eq!(loaded.cash, 1500);
        assert_eq!(loaded.owned_mask, 1);
        assert_eq!(loaded.selected_bike, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_save_and_settings_backup_and_recover() {
        let dir = temp_test_dir("corrupt");

        let save_path = dir.join("save.json");
        let bad_save = "{ \"cash\": 123, BROKEN JSON !!!";
        fs::write(&save_path, bad_save).unwrap();
        let (loaded_save, status) = SaveData::load_from_path(&save_path);
        assert_eq!(status, "RECOVERED");
        assert_eq!(loaded_save, SaveData::default());
        let bak_save = fs::read_to_string(bak_path_for(&save_path)).unwrap();
        assert_eq!(bak_save, bad_save);

        let settings_path = dir.join("settings.json");
        let bad_settings = "not valid json";
        fs::write(&settings_path, bad_settings).unwrap();
        let loaded_settings = SettingsData::load_from_path(&settings_path);
        assert_eq!(loaded_settings, SettingsData::default());
        let bak_settings = fs::read_to_string(bak_path_for(&settings_path)).unwrap();
        assert_eq!(bak_settings, bad_settings);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_data_clamping_and_owned_bike_invariant() {
        let raw = r#"{
            "schema_version": 99,
            "cash": -50,
            "owned_mask": 0,
            "selected_bike": 5,
            "upgrades": [9, 4, 0, 255],
            "best_times_ms": [1000, 0, 2000, 3000, 4000, 5000],
            "best_places": [0, 1, 200, 121, 50, 999]
        }"#;
        let parsed = SaveData::from_json(raw).unwrap();
        assert_eq!(parsed.schema_version, SCHEMA_VERSION);
        assert_eq!(parsed.cash, 0);
        // Bit 0 forced on even when saved as 0.
        assert_eq!(parsed.owned_mask, 1);
        // Bike 5 not owned -> reset to 0.
        assert_eq!(parsed.selected_bike, 0);
        assert_eq!(parsed.upgrades, [4, 4, 0, 4]);
        assert_eq!(parsed.best_places, [0, 1, 121, 121, 50, 121]);

        let raw2 = r#"{
            "owned_mask": 255,
            "selected_bike": 9
        }"#;
        let parsed2 = SaveData::from_json(raw2).unwrap();
        assert_eq!(parsed2.owned_mask, 0b0011_1111);
        assert_eq!(parsed2.selected_bike, 5);
    }

    #[test]
    fn settings_data_clamping_and_scale_snap() {
        let raw = r#"{
            "schema_version": 42,
            "frame_pacing": 99,
            "backend_pref": 7,
            "render_scale_pct": 140,
            "master_volume": 2.5,
            "steer_sens": 0.1
        }"#;
        let parsed = SettingsData::from_json(raw).unwrap();
        assert_eq!(parsed.schema_version, SCHEMA_VERSION);
        assert_eq!(parsed.frame_pacing, 4);
        assert_eq!(parsed.backend_pref, 2);
        assert_eq!(parsed.render_scale_pct, 125);
        assert!((parsed.master_volume - 1.0).abs() < 1e-6);
        assert!((parsed.steer_sens - 0.6).abs() < 1e-6);

        let mut s = SettingsData {
            render_scale_pct: 50,
            master_volume: -1.0,
            steer_sens: 9.0,
            ..SettingsData::default()
        };
        s.sanitize();
        assert_eq!(s.render_scale_pct, 75);
        assert_eq!(s.master_volume, 0.0);
        assert_eq!(s.steer_sens, 1.5);

        s.render_scale_pct = 90;
        s.sanitize();
        assert_eq!(s.render_scale_pct, 100);
    }

    #[test]
    fn pii_redaction_strips_profile_and_users_segments() {
        let input = r"Error in c:\users\Alice\AppData\Local\RoadThrashWGSL\save.json and C:\Users\Bob\foo.rs plus \Users\Charlie\bar.txt";
        let out = redact_pii_with_profile(input, Some(r"C:\Users\Alice\"));
        assert!(!out.contains("Alice"));
        assert!(!out.contains("Bob"));
        assert!(!out.contains("Charlie"));
        assert_eq!(
            out,
            r"Error in %USERPROFILE%\AppData\Local\RoadThrashWGSL\save.json and %USERPROFILE%\foo.rs plus %USERPROFILE%\bar.txt"
        );

        let already = r"Already %USERPROFILE%\logs\road_thrash.log";
        assert_eq!(
            redact_pii_with_profile(already, Some(r"C:\Users\Alice")),
            already
        );

        let no_trailing = r"Home=C:\Users\Alice";
        assert_eq!(
            redact_pii_with_profile(no_trailing, Some(r"C:\Users\Alice")),
            "Home=%USERPROFILE%"
        );

        // Partial username prefix must not be mangled before \Users\ pass handles it.
        let partial = r"Path=C:\Users\AliceSmith\file.txt";
        assert_eq!(
            redact_pii_with_profile(partial, Some(r"C:\Users\Alice")),
            r"Path=%USERPROFILE%\file.txt"
        );
    }

    #[test]
    fn app_icon_rgba_dimensions_and_alpha() {
        assert!(generate_app_icon_rgba(0).is_empty());
        for size in [16u32, 32, 64] {
            let rgba = generate_app_icon_rgba(size);
            assert_eq!(rgba.len(), (size * size * 4) as usize);

            // Outer rounded corner should be transparent.
            assert_eq!(rgba[3], 0, "top-left corner should be transparent for {size}x{size}");

            // Center pixel should be opaque.
            let c = (size / 2) as usize;
            let c_idx = (c * size as usize + c) * 4;
            assert_eq!(rgba[c_idx + 3], 255, "center should be opaque for {size}x{size}");

            // Verify image has visual variety (multiple distinct RGB colors).
            let mut distinct = std::collections::HashSet::new();
            for px in rgba.chunks_exact(4) {
                if px[3] > 0 {
                    distinct.insert((px[0], px[1], px[2]));
                }
            }
            assert!(distinct.len() > 10, "icon should contain rich shading/colors");
        }
    }
}
