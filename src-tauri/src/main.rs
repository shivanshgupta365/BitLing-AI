#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bitlings;
mod cli_adapter;
mod platform;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use futures_util::StreamExt;
#[cfg(target_os = "macos")]
use objc2::MainThreadMarker;
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSApplication, NSWindow};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    str::FromStr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewWindow,
};
#[cfg(target_os = "macos")]
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

const SYSTEM_PROMPT: &str = "You are the user's active Bitling, a concise desktop AI companion. Be warm, capable, and direct. Return only the natural-language answer without animation tags, expression labels, or hidden metadata.";
const KEYRING_SERVICE: &str = "bitling-ai";
const LEGACY_KEYRING_SERVICES: [&str; 2] = ["atlas-ai-pet", "optimus-prime-pet"];
const GLOBAL_SHORTCUTS: [(&str, &str); 5] = [
    ("CommandOrControl+Shift+Space", "toggle-active"),
    ("CommandOrControl+Shift+Z", "toggle-controls"),
    ("CommandOrControl+Shift+X", "toggle-chat"),
    ("CommandOrControl+Shift+T", "signature-action"),
    ("CommandOrControl+Shift+S", "toggle-movement-paused"),
];
const PET_HEIGHT: f32 = 350.0;
const CHAT_WIDTH: f32 = 360.0;
const CHAT_HEIGHT: f32 = 480.0;
const ROBOT_VISUAL_LEFT: f32 = 63.0;
const ROBOT_VISUAL_BOTTOM: f32 = 14.0;
const ROBOT_VISUAL_WIDTH: f32 = 192.0;
const ROBOT_VISUAL_HEIGHT: f32 = 208.0;
const TRUCK_VISUAL_LEFT: f32 = 56.0;
const TRUCK_VISUAL_BOTTOM: f32 = 35.0;
const TRUCK_VISUAL_WIDTH: f32 = 192.0;
const TRUCK_VISUAL_HEIGHT: f32 = 160.0;
const CHAT_GAP: f32 = 16.0;
const CHAT_SIDE_HYSTERESIS: f32 = 48.0;
const EL_DRAGO_BOUNDARY_HIT_LIMIT: u8 = 5;
const EL_DRAGO_BOUNDARY_HIT_COOLDOWN: Duration = Duration::from_millis(240);
const EL_DRAGO_BOUNDARY_RECOVERY_INSET: f32 = 28.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatRequest {
    request_id: String,
    provider: String,
    model: String,
    prompt: String,
    base_url: Option<String>,
    cli_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChatResponse {
    request_id: String,
    provider: String,
    text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SignatureActionResult {
    bitling_id: String,
    kind: String,
    message: String,
    animation_state: String,
    duration_ms: u64,
    timer: Option<bitlings::TimerSnapshot>,
    launcher: Option<String>,
    status: Option<String>,
    prompt: Option<String>,
    target_form: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SignatureActionEvent {
    phase: String,
    bitling_id: String,
    message: String,
    result: Option<SignatureActionResult>,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderChunk {
    request_id: String,
    provider: String,
    delta: String,
    done: bool,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderStatus {
    id: String,
    state: String,
    available: bool,
    authenticated: bool,
    detail: String,
}

const LOCAL_PROVIDER_ID: &str = "local-slm";
const LOCAL_MODEL_NAME: &str = "qwen2.5-coder-1.5b-instruct-q4_k_m";
const OPENAI_API_ROOT: &str = "https://api.openai.com";
const ANTHROPIC_API_ROOT: &str = "https://api.anthropic.com";
const GEMINI_API_ROOT: &str = "https://generativelanguage.googleapis.com";
// Exact size of the pinned Qwen2.5-Coder 1.5B Instruct Q4_K_M artifact. This
// catches partial downloads before llama-server tries to map a corrupt GGUF.
const LOCAL_MODEL_BYTES: u64 = 1_117_320_768;
const LOCAL_MODEL_SHA256: &str = "cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046";
const LOCAL_RUNTIME_LIBRARIES: [&str; 10] = [
    "libggml-base.0.dylib",
    "libggml-blas.0.dylib",
    "libggml-cpu.0.dylib",
    "libggml-metal.0.dylib",
    "libggml-rpc.0.dylib",
    "libggml.0.dylib",
    "libllama-common.0.dylib",
    "libllama-server-impl.dylib",
    "libllama.0.dylib",
    "libmtmd.0.dylib",
];

#[derive(Default)]
struct LocalBrainState {
    pid: Option<u32>,
    port: Option<u16>,
    api_key: Option<String>,
    model_valid: Option<bool>,
}

#[derive(Clone)]
struct LocalServerConnection {
    port: u16,
    api_key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderTestRequest {
    provider: String,
    base_url: Option<String>,
    cli_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredPoint {
    x: f32,
    y: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PositionStore {
    positions: HashMap<String, StoredPoint>,
}

#[derive(Debug, Clone, Copy)]
struct Bounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct MotionSnapshot {
    x: f32,
    y: f32,
    velocity_x: f32,
    velocity_y: f32,
    heading: f32,
    unlocked: bool,
    active: bool,
    form: String,
    monitor: String,
    phase: MotionPhase,
    target_display: Option<String>,
    boundary_hit_count: u8,
    boundary_stalled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum MotionPhase {
    Idle,
    Roaming,
    Chasing,
    Manual,
    DisplayHop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum ChatDockSide {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChatDockSnapshot {
    side: ChatDockSide,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    visible: bool,
    form: String,
    pet_bounds: VisualBounds,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct VisualBounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

struct ChatDockState {
    visible: bool,
    side: ChatDockSide,
    last_snapshot: Option<ChatDockSnapshot>,
}

impl Default for ChatDockState {
    fn default() -> Self {
        Self {
            visible: false,
            side: ChatDockSide::Right,
            last_snapshot: None,
        }
    }
}

struct MotionController {
    active: bool,
    unlocked: bool,
    form: String,
    position: StoredPoint,
    velocity: (f32, f32),
    speed_factor: f32,
    /// Native positions are physical pixels. The artwork geometry is authored
    /// in CSS pixels, so this is the current monitor's conversion factor.
    display_scale: f32,
    /// The pointer's grab point in logical window coordinates for the active
    /// drag. Keeping the original point prevents a drag from drifting.
    drag_grab_logical: Option<StoredPoint>,
    keys: HashSet<String>,
    bounds: Bounds,
    travel_target: Option<StoredPoint>,
    travel_bounds: Option<Bounds>,
    destination_bounds: Option<Bounds>,
    monitor: String,
    phase: MotionPhase,
    target_display: Option<String>,
    hop_destination: Option<(StoredPoint, Bounds, String, StoredPoint, f32)>,
    hop_at: Option<Instant>,
    last_tick: Instant,
    initialized: bool,
    paused: bool,
    boundary_brakes: bool,
    boundary_hit_count: u8,
    boundary_stalled: bool,
    last_boundary_hit: Option<Instant>,
}

impl Default for MotionController {
    fn default() -> Self {
        Self {
            active: true,
            unlocked: false,
            form: "robot".into(),
            position: StoredPoint { x: 160.0, y: 160.0 },
            velocity: (0.0, 0.0),
            speed_factor: 1.0,
            display_scale: 1.0,
            drag_grab_logical: None,
            keys: HashSet::new(),
            bounds: Bounds {
                x: 0.0,
                y: 0.0,
                width: 1440.0,
                height: 900.0,
            },
            travel_target: None,
            travel_bounds: None,
            destination_bounds: None,
            monitor: "default".into(),
            phase: MotionPhase::Idle,
            target_display: None,
            hop_destination: None,
            hop_at: None,
            last_tick: Instant::now(),
            initialized: false,
            paused: false,
            boundary_brakes: false,
            boundary_hit_count: 0,
            boundary_stalled: false,
            last_boundary_hit: None,
        }
    }
}

impl MotionController {
    fn clamp_position(&self, bounds: Bounds, position: StoredPoint) -> StoredPoint {
        clamp_pet(bounds, position, &self.form, self.display_scale)
    }

    fn visual_origin_limits(&self, bounds: Bounds) -> (f32, f32, f32, f32) {
        pet_visual_origin_limits(bounds, &self.form, self.display_scale)
    }

    fn refresh_display_scale(&mut self, scale: f32) {
        self.display_scale = scale.max(0.5);
        self.position = self.clamp_position(self.bounds, self.position);
    }

    fn snapshot(&self) -> MotionSnapshot {
        MotionSnapshot {
            x: self.position.x,
            y: self.position.y,
            velocity_x: self.velocity.0,
            velocity_y: self.velocity.1,
            heading: self.velocity.1.atan2(self.velocity.0).to_degrees(),
            unlocked: self.unlocked,
            active: self.active,
            form: self.form.clone(),
            monitor: self.monitor.clone(),
            phase: self.phase,
            target_display: self.target_display.clone(),
            boundary_hit_count: self.boundary_hit_count,
            boundary_stalled: self.boundary_stalled,
        }
    }

    fn clear_boundary_brake(&mut self) {
        self.boundary_hit_count = 0;
        self.boundary_stalled = false;
        self.last_boundary_hit = None;
    }

    fn is_clear_of_boundary(&self, position: StoredPoint) -> bool {
        let (min_x, max_x, min_y, max_y) = self.visual_origin_limits(self.bounds);
        let inset = EL_DRAGO_BOUNDARY_RECOVERY_INSET * self.display_scale;
        position.x > min_x + inset
            && position.x < max_x - inset
            && position.y > min_y + inset
            && position.y < max_y - inset
    }

    fn manual_key_moves_away_from_boundary(&self, key: &str) -> bool {
        let (min_x, max_x, min_y, max_y) = self.visual_origin_limits(self.bounds);
        let edge = self.display_scale;
        (key == "d" && self.position.x <= min_x + edge)
            || (key == "a" && self.position.x >= max_x - edge)
            || (key == "s" && self.position.y <= min_y + edge)
            || (key == "w" && self.position.y >= max_y - edge)
    }

    fn clear_routes(&mut self) {
        self.travel_target = None;
        self.travel_bounds = None;
        self.destination_bounds = None;
        self.target_display = None;
        self.hop_destination = None;
        self.hop_at = None;
    }

    fn note_boundary_impact(&mut self, hit_x: bool, hit_y: bool, now: Instant) -> bool {
        if !self.boundary_brakes {
            return false;
        }
        let fresh_impact = self
            .last_boundary_hit
            .is_none_or(|last| now.duration_since(last) >= EL_DRAGO_BOUNDARY_HIT_COOLDOWN);
        if fresh_impact {
            self.boundary_hit_count = self.boundary_hit_count.saturating_add(1);
            self.last_boundary_hit = Some(now);
        }
        if hit_x {
            self.velocity.0 = -self.velocity.0 * 0.58;
        }
        if hit_y {
            self.velocity.1 = -self.velocity.1 * 0.58;
        }
        if self.boundary_hit_count < EL_DRAGO_BOUNDARY_HIT_LIMIT {
            return false;
        }
        self.velocity = (0.0, 0.0);
        self.keys.clear();
        self.clear_routes();
        self.phase = MotionPhase::Idle;
        self.boundary_stalled = true;
        true
    }

    fn tick(&mut self) -> bool {
        if !self.initialized || !self.active || self.paused || self.boundary_stalled {
            return false;
        }
        let now = Instant::now();
        if self.phase == MotionPhase::DisplayHop {
            let Some(hop_at) = self.hop_at else {
                return false;
            };
            if now < hop_at {
                return false;
            }
            if let Some((entry, bounds, monitor, target, scale)) = self.hop_destination.take() {
                self.position = entry;
                self.bounds = bounds;
                self.monitor = monitor.clone();
                self.display_scale = scale.max(0.5);
                self.target_display = Some(monitor);
                self.travel_target = Some(target);
                self.travel_bounds = Some(bounds);
                self.destination_bounds = Some(bounds);
                self.phase = MotionPhase::Roaming;
            }
            if self.hop_destination.is_none() && self.travel_target.is_none() {
                self.phase = MotionPhase::Idle;
            }
            self.hop_at = None;
            self.last_tick = now;
            return true;
        }
        let manual_input = self.unlocked && !self.keys.is_empty();
        let moving = self.velocity.0.abs() > 0.8 || self.velocity.1.abs() > 0.8;
        if self.travel_target.is_none() && !manual_input && !moving {
            self.velocity = (0.0, 0.0);
            self.phase = MotionPhase::Idle;
            self.target_display = None;
            self.last_tick = now;
            return false;
        }
        let dt = now
            .duration_since(self.last_tick)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.last_tick = now;

        let (mut target_x, mut target_y) = (0.0, 0.0);
        let mut max_speed = 0.0;
        if let Some(target) = self.travel_target {
            let dx = target.x - self.position.x;
            let dy = target.y - self.position.y;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance < 4.0 {
                self.position = target;
                self.travel_target = None;
                self.travel_bounds = None;
                if self.hop_destination.is_some() && self.hop_at.is_none() {
                    self.velocity = (0.0, 0.0);
                    self.phase = MotionPhase::DisplayHop;
                    self.hop_at = Some(now + Duration::from_millis(180));
                    return true;
                }
                if let Some(bounds) = self.destination_bounds.take() {
                    self.bounds = bounds;
                }
                if let Some(display) = self.target_display.take() {
                    self.monitor = display;
                }
                self.velocity = (0.0, 0.0);
                self.phase = MotionPhase::Idle;
                return true;
            } else {
                max_speed = if self.form == "truck" { 620.0 } else { 520.0 };
                max_speed *= self.speed_factor;
                target_x = dx / distance * max_speed;
                target_y = dy / distance * max_speed;
            }
        } else if self.unlocked {
            let x = (self.keys.contains("d") as i32 - self.keys.contains("a") as i32) as f32;
            let y = (self.keys.contains("s") as i32 - self.keys.contains("w") as i32) as f32;
            if x != 0.0 || y != 0.0 {
                let length = (x * x + y * y).sqrt();
                max_speed = if self.form == "truck" { 880.0 } else { 640.0 };
                max_speed *= self.speed_factor;
                target_x = x / length * max_speed;
                target_y = y / length * max_speed;
                self.phase = MotionPhase::Manual;
            }
        }

        let response = if max_speed > 0.0 { 8.5 } else { 5.8 };
        let curvature = 0.18;
        let steer_x = target_x - self.velocity.0;
        let steer_y = target_y - self.velocity.1;
        self.velocity.0 += steer_x * response * dt + (-self.velocity.1) * curvature * dt;
        self.velocity.1 += steer_y * response * dt + self.velocity.0 * curvature * dt;
        if max_speed == 0.0 {
            self.velocity.0 *= (1.0 - 5.5 * dt).max(0.0);
            self.velocity.1 *= (1.0 - 5.5 * dt).max(0.0);
            if self.velocity.0.abs() < 0.8 && self.velocity.1.abs() < 0.8 {
                self.velocity = (0.0, 0.0);
                self.phase = MotionPhase::Idle;
            }
        }
        let next_position = StoredPoint {
            x: self.position.x + self.velocity.0 * dt,
            y: self.position.y + self.velocity.1 * dt,
        };
        let clamp_bounds = self.travel_bounds.unwrap_or(self.bounds);
        self.position = self.clamp_position(clamp_bounds, next_position);
        let hit_x = (self.position.x - next_position.x).abs() > 0.01;
        let hit_y = (self.position.y - next_position.y).abs() > 0.01;
        if (hit_x || hit_y) && self.note_boundary_impact(hit_x, hit_y, now) {
            return true;
        }
        self.velocity.0 = self
            .velocity
            .0
            .clamp(-max_speed.max(880.0), max_speed.max(880.0));
        self.velocity.1 = self
            .velocity
            .1
            .clamp(-max_speed.max(880.0), max_speed.max(880.0));
        true
    }
}

#[derive(Default)]
struct InputState {
    text_entry_active: bool,
}

struct NativeState {
    motion: Mutex<MotionController>,
    autonomy: Mutex<AutonomyController>,
    input: Mutex<InputState>,
    positions: Mutex<PositionStore>,
    requests: Mutex<HashMap<String, Arc<AtomicBool>>>,
    foreground: Mutex<ForegroundState>,
    chat: Mutex<ChatDockState>,
    signature_menu: Mutex<Option<MenuItem<tauri::Wry>>>,
    movement_menu: Mutex<Option<MenuItem<tauri::Wry>>>,
    follow_foreground: AtomicBool,
    shutting_down: AtomicBool,
    signature_active: AtomicBool,
    bitlings: Mutex<Option<bitlings::BitlingRuntime>>,
    local_brain: Mutex<LocalBrainState>,
}

struct AutonomyController {
    next_action: Instant,
    blocked_until: Instant,
    seed: u64,
    active_id: Option<String>,
    profile: bitlings::ActivityProfile,
    same_display_routes: u8,
}

impl Default for AutonomyController {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            next_action: now + Duration::from_millis(900),
            blocked_until: now,
            seed: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos() as u64)
                .unwrap_or(0x05ee_db17),
            active_id: None,
            profile: bitlings::ActivityProfile::HighlyActive,
            same_display_routes: 0,
        }
    }
}

impl AutonomyController {
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed as f64 / u64::MAX as f64) as f32
    }

    fn sync(&mut self, config: &bitlings::AutonomyConfig) {
        if self.active_id != config.active_id || self.profile != config.activity_profile {
            self.active_id = config.active_id.clone();
            self.profile = config.activity_profile;
            self.same_display_routes = 0;
            self.next_action = Instant::now() + Duration::from_millis(700);
        }
    }

    fn schedule_next(&mut self, profile: bitlings::ActivityProfile) {
        let (minimum, maximum) = match profile {
            bitlings::ActivityProfile::HighlyActive => (2_500_u64, 5_500_u64),
            bitlings::ActivityProfile::PlayfulPolite => (8_000_u64, 15_000_u64),
            bitlings::ActivityProfile::CalmProductivity => (60_000_u64, 90_000_u64),
        };
        let delay = minimum + ((maximum - minimum) as f32 * self.random()) as u64;
        self.next_action = Instant::now() + Duration::from_millis(delay);
    }

    fn block_for(&mut self, duration: Duration) {
        let until = Instant::now() + duration;
        self.blocked_until = until;
        self.next_action = until + Duration::from_millis(700);
    }
}

#[derive(Default)]
struct ForegroundState {
    pending_monitor: Option<String>,
    pending_hits: u8,
    last_external_monitor: Option<String>,
}

impl ForegroundState {
    fn observe(&mut self, monitor: &str) -> bool {
        if self.pending_monitor.as_deref() == Some(monitor) {
            self.pending_hits = self.pending_hits.saturating_add(1);
        } else {
            self.pending_monitor = Some(monitor.to_string());
            self.pending_hits = 1;
        }
        self.pending_hits >= 2
    }
}

impl Default for NativeState {
    fn default() -> Self {
        Self {
            motion: Mutex::new(MotionController::default()),
            autonomy: Mutex::new(AutonomyController::default()),
            input: Mutex::new(InputState::default()),
            positions: Mutex::new(PositionStore::default()),
            requests: Mutex::new(HashMap::new()),
            foreground: Mutex::new(ForegroundState::default()),
            chat: Mutex::new(ChatDockState::default()),
            signature_menu: Mutex::new(None),
            movement_menu: Mutex::new(None),
            follow_foreground: AtomicBool::new(true),
            shutting_down: AtomicBool::new(false),
            signature_active: AtomicBool::new(false),
            bitlings: Mutex::new(None),
            local_brain: Mutex::new(LocalBrainState::default()),
        }
    }
}

fn secret(name: &str) -> Result<String, String> {
    let current = keyring::Entry::new(KEYRING_SERVICE, name).map_err(|error| error.to_string())?;
    if let Ok(value) = current.get_password() {
        return Ok(value);
    }
    for service in LEGACY_KEYRING_SERVICES {
        let legacy = keyring::Entry::new(service, name).map_err(|error| error.to_string())?;
        if let Ok(value) = legacy.get_password() {
            let _ = current.set_password(&value);
            return Ok(value);
        }
    }
    Err(format!("No credential is saved for {name}"))
}

fn positions_path(app: &AppHandle) -> Result<PathBuf, String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    Ok(directory.join("pet-positions.json"))
}

fn load_positions(app: &AppHandle) -> PositionStore {
    if let Some(store) = positions_path(app)
        .ok()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|contents| serde_json::from_str(&contents).ok())
    {
        return store;
    }
    let legacy = app
        .path()
        .app_data_dir()
        .ok()
        .and_then(|directory| directory.parent().map(Path::to_path_buf))
        .map(|parent| {
            parent
                .join("com.ssg.optimusprimepet")
                .join("pet-positions.json")
        });
    legacy
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|contents| serde_json::from_str(&contents).ok())
        .unwrap_or_default()
}

fn save_positions(app: &AppHandle, positions: &PositionStore) -> Result<(), String> {
    let path = positions_path(app)?;
    let contents = serde_json::to_vec_pretty(positions).map_err(|error| error.to_string())?;
    fs::write(path, contents).map_err(|error| error.to_string())
}

fn copy_directory_if_missing(source: &Path, destination: &Path) -> std::io::Result<()> {
    if !source.is_dir() || destination.exists() {
        return Ok(());
    }
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        if source_path.is_dir() {
            copy_directory_if_missing(&source_path, &destination_path)?;
        } else if source_path.is_file() {
            fs::copy(source_path, destination_path)?;
        }
    }
    Ok(())
}

fn migrate_legacy_webview_data() {
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        let webkit = PathBuf::from(home).join("Library").join("WebKit");
        let _ = copy_directory_if_missing(
            &webkit.join("com.ssg.optimusprimepet"),
            &webkit.join("com.ssg.atlaspet"),
        );
    }
    #[cfg(target_os = "windows")]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        let _ = copy_directory_if_missing(
            &local.join("com.ssg.optimusprimepet"),
            &local.join("com.ssg.atlaspet"),
        );
    }
}

fn monitor_key(monitor: &tauri::Monitor) -> String {
    monitor.name().cloned().unwrap_or_else(|| {
        let point = monitor.position();
        format!("{}:{}", point.x, point.y)
    })
}

fn monitor_bounds(monitor: &tauri::Monitor) -> Bounds {
    let area = monitor.work_area();
    Bounds {
        x: area.position.x as f32,
        y: area.position.y as f32,
        width: area.size.width as f32,
        height: area.size.height as f32,
    }
}

fn monitor_rect(monitor: &tauri::Monitor) -> platform::NativeRect {
    let area = monitor.work_area();
    platform::NativeRect {
        x: area.position.x as f64,
        y: area.position.y as f64,
        width: area.size.width as f64,
        height: area.size.height as f64,
    }
}

fn monitor_for_rect(
    window: &WebviewWindow,
    foreground: platform::NativeRect,
) -> Option<tauri::Monitor> {
    let monitors = window.available_monitors().ok()?;
    monitors
        .into_iter()
        .max_by(|left, right| {
            let score = |monitor: &tauri::Monitor| {
                let physical = monitor_rect(monitor);
                let scale = monitor.scale_factor().max(1.0);
                let logical = platform::NativeRect {
                    x: physical.x / scale,
                    y: physical.y / scale,
                    width: physical.width / scale,
                    height: physical.height / scale,
                };
                foreground
                    .intersection_area(physical)
                    .max(foreground.intersection_area(logical))
            };
            score(left)
                .partial_cmp(&score(right))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .filter(|monitor| {
            let physical = monitor_rect(monitor);
            let scale = monitor.scale_factor().max(1.0);
            let logical = platform::NativeRect {
                x: physical.x / scale,
                y: physical.y / scale,
                width: physical.width / scale,
                height: physical.height / scale,
            };
            foreground.intersection_area(physical) > 0.0
                || foreground.intersection_area(logical) > 0.0
        })
}

fn union_bounds(first: Bounds, second: Bounds) -> Bounds {
    let x = first.x.min(second.x);
    let y = first.y.min(second.y);
    Bounds {
        x,
        y,
        width: (first.x + first.width).max(second.x + second.width) - x,
        height: (first.y + first.height).max(second.y + second.height) - y,
    }
}

fn bounds_touch_or_overlap(first: Bounds, second: Bounds) -> bool {
    let first_right = first.x + first.width;
    let second_right = second.x + second.width;
    let first_bottom = first.y + first.height;
    let second_bottom = second.y + second.height;
    let x_overlap = first_right.min(second_right) - first.x.max(second.x);
    let y_overlap = first_bottom.min(second_bottom) - first.y.max(second.y);
    let x_gap = (first.x - second_right)
        .max(second.x - first_right)
        .max(0.0);
    let y_gap = (first.y - second_bottom)
        .max(second.y - first_bottom)
        .max(0.0);
    (x_overlap > 40.0 && y_gap <= 2.0)
        || (y_overlap > 40.0 && x_gap <= 2.0)
        || (x_overlap > 0.0 && y_overlap > 0.0)
}

fn stop_travel_motion(app: &AppHandle, include_manual: bool) {
    let snapshot = app
        .state::<NativeState>()
        .motion
        .lock()
        .ok()
        .and_then(|mut motion| {
            if !include_manual && motion.phase == MotionPhase::Manual {
                return None;
            }
            let dirty = motion.travel_target.is_some()
                || motion.hop_destination.is_some()
                || motion.hop_at.is_some()
                || motion.velocity.0.abs() > 0.8
                || motion.velocity.1.abs() > 0.8
                || motion.phase != MotionPhase::Idle;
            if !dirty {
                return None;
            }
            motion.travel_target = None;
            motion.travel_bounds = None;
            motion.destination_bounds = None;
            motion.target_display = None;
            motion.hop_destination = None;
            motion.hop_at = None;
            motion.velocity = (0.0, 0.0);
            motion.phase = MotionPhase::Idle;
            Some(motion.snapshot())
        });
    if let Some(snapshot) = snapshot {
        let _ = app.emit("pet://motion", snapshot);
    }
}

fn random_point_in_bounds(
    bounds: Bounds,
    current: StoredPoint,
    form: &str,
    scale: f32,
    autonomy: &mut AutonomyController,
) -> StoredPoint {
    let mut candidate = current;
    let (min_x, max_x, min_y, max_y) = pet_visual_origin_limits(bounds, form, scale);
    let inset = 24.0 * scale.max(0.5);
    for _ in 0..12 {
        let width = (max_x - min_x - inset * 2.0).max(1.0);
        let height = (max_y - min_y - inset * 2.0).max(1.0);
        candidate = clamp_pet(
            bounds,
            StoredPoint {
                x: min_x + inset + width * autonomy.random(),
                y: min_y + inset + height * autonomy.random(),
            },
            form,
            scale,
        );
        if ((candidate.x - current.x).powi(2) + (candidate.y - current.y).powi(2)).sqrt() >= 160.0 {
            break;
        }
    }
    candidate
}

fn active_monitor(window: &WebviewWindow) -> Result<tauri::Monitor, String> {
    window
        .current_monitor()
        .map_err(|error| error.to_string())?
        .or_else(|| window.primary_monitor().ok().flatten())
        .ok_or_else(|| "No usable display was detected".to_string())
}

fn set_window_position(window: &WebviewWindow, snapshot: &MotionSnapshot) {
    let _ = window.set_position(PhysicalPosition::new(
        snapshot.x.round() as i32,
        snapshot.y.round() as i32,
    ));
}

fn refresh_motion_scale(app: &AppHandle, scale: f32) -> Option<MotionSnapshot> {
    let state = app.state::<NativeState>();
    let mut motion = state.motion.lock().ok()?;
    let previous = motion.position;
    motion.refresh_display_scale(scale);
    if previous.x != motion.position.x || previous.y != motion.position.y {
        Some(motion.snapshot())
    } else {
        None
    }
}

fn clamp_axis(value: f32, minimum: f32, maximum: f32) -> f32 {
    if maximum < minimum {
        minimum
    } else {
        value.clamp(minimum, maximum)
    }
}

fn pet_visual_origin_limits(bounds: Bounds, form: &str, scale: f32) -> (f32, f32, f32, f32) {
    let scale = scale.max(0.5);
    let (left, top, width, height) = form_visual_geometry(form);
    let min_x = bounds.x - left * scale;
    let max_x = bounds.x + bounds.width - (left + width) * scale;
    let min_y = bounds.y - top * scale;
    let max_y = bounds.y + bounds.height - (top + height) * scale;
    (min_x, max_x, min_y, max_y)
}

fn resting_pet_position(bounds: Bounds, form: &str, scale: f32) -> StoredPoint {
    let scale = scale.max(0.5);
    let (left, top, width, height) = form_visual_geometry(form);
    clamp_pet(
        bounds,
        StoredPoint {
            x: bounds.x + bounds.width - (left + width + 24.0) * scale,
            y: bounds.y + bounds.height - (top + height + 24.0) * scale,
        },
        form,
        scale,
    )
}

fn form_visual_geometry(form: &str) -> (f32, f32, f32, f32) {
    if form == "truck" {
        (
            TRUCK_VISUAL_LEFT,
            PET_HEIGHT - TRUCK_VISUAL_BOTTOM - TRUCK_VISUAL_HEIGHT,
            TRUCK_VISUAL_WIDTH,
            TRUCK_VISUAL_HEIGHT,
        )
    } else {
        (
            ROBOT_VISUAL_LEFT,
            PET_HEIGHT - ROBOT_VISUAL_BOTTOM - ROBOT_VISUAL_HEIGHT,
            ROBOT_VISUAL_WIDTH,
            ROBOT_VISUAL_HEIGHT,
        )
    }
}

fn pet_visual_bounds(position: StoredPoint, form: &str, scale: f32) -> VisualBounds {
    let (left, top, width, height) = form_visual_geometry(form);
    VisualBounds {
        x: position.x + left * scale,
        y: position.y + top * scale,
        width: width * scale,
        height: height * scale,
    }
}

fn clamp_pet(bounds: Bounds, position: StoredPoint, form: &str, scale: f32) -> StoredPoint {
    let (min_x, max_x, min_y, max_y) = pet_visual_origin_limits(bounds, form, scale);
    StoredPoint {
        x: clamp_axis(position.x, min_x, max_x),
        y: clamp_axis(position.y, min_y, max_y),
    }
}

fn calculate_chat_dock(
    bounds: Bounds,
    pet_position: StoredPoint,
    current_side: ChatDockSide,
    form: &str,
    scale: f32,
    visible: bool,
) -> (StoredPoint, ChatDockSnapshot) {
    let scale = scale.max(0.5);
    let mut pet = clamp_pet(bounds, pet_position, form, scale);
    let mut pet_bounds = pet_visual_bounds(pet, form, scale);
    let right_edge = bounds.x + bounds.width;
    let chat_width = CHAT_WIDTH * scale;
    let gap = CHAT_GAP * scale;
    let mut right_x = pet_bounds.x + pet_bounds.width + gap;
    let mut left_x = pet_bounds.x - gap - chat_width;
    let right_fits = right_x + chat_width <= right_edge;
    let left_fits = left_x >= bounds.x;

    let side = match current_side {
        ChatDockSide::Right if right_fits => ChatDockSide::Right,
        ChatDockSide::Right if left_fits => ChatDockSide::Left,
        ChatDockSide::Left if right_x + chat_width <= right_edge - CHAT_SIDE_HYSTERESIS * scale => {
            ChatDockSide::Right
        }
        ChatDockSide::Left if left_fits => ChatDockSide::Left,
        _ => {
            let left_space = pet_bounds.x - bounds.x;
            let right_space = right_edge - (pet_bounds.x + pet_bounds.width);
            if right_space >= left_space {
                ChatDockSide::Right
            } else {
                ChatDockSide::Left
            }
        }
    };

    if !right_fits && !left_fits {
        let (visual_left, _, visual_width, _) = form_visual_geometry(form);
        pet.x = match side {
            ChatDockSide::Right => clamp_axis(
                pet.x,
                bounds.x,
                right_edge - (visual_left + visual_width + CHAT_GAP + CHAT_WIDTH) * scale,
            ),
            ChatDockSide::Left => clamp_axis(
                pet.x,
                bounds.x + (CHAT_WIDTH + CHAT_GAP - visual_left) * scale,
                right_edge - (visual_left + visual_width) * scale,
            ),
        };
        pet = clamp_pet(bounds, pet, form, scale);
        pet_bounds = pet_visual_bounds(pet, form, scale);
        right_x = pet_bounds.x + pet_bounds.width + gap;
        left_x = pet_bounds.x - gap - chat_width;
    }

    let x = match side {
        ChatDockSide::Right => right_x,
        ChatDockSide::Left => left_x,
    };
    let chat_height = CHAT_HEIGHT * scale;
    let y = clamp_axis(
        pet_bounds.y + pet_bounds.height * 0.5 - chat_height * 0.5,
        bounds.y,
        bounds.y + bounds.height - chat_height,
    );
    (
        pet,
        ChatDockSnapshot {
            side,
            x,
            y,
            width: chat_width,
            height: chat_height,
            visible,
            form: form.to_string(),
            pet_bounds,
        },
    )
}

fn position_chat_window(app: &AppHandle) -> Result<Option<ChatDockSnapshot>, String> {
    let state = app.state::<NativeState>();
    let (visible, side) = {
        let chat = state
            .chat
            .lock()
            .map_err(|_| "chat dock lock unavailable".to_string())?;
        (chat.visible, chat.side)
    };
    if !visible {
        return Ok(None);
    }

    let main_window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window missing".to_string())?;
    let scale = main_window.scale_factor().unwrap_or(1.0) as f32;
    let (pet, snapshot, motion_changed) = {
        let mut motion = state
            .motion
            .lock()
            .map_err(|_| "motion lock unavailable".to_string())?;
        let previous = motion.position;
        let (pet, snapshot) = calculate_chat_dock(
            motion.bounds,
            motion.position,
            side,
            &motion.form,
            scale,
            true,
        );
        motion.position = pet;
        (pet, snapshot, previous.x != pet.x || previous.y != pet.y)
    };

    if motion_changed {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.set_position(PhysicalPosition::new(
                pet.x.round() as i32,
                pet.y.round() as i32,
            ));
        }
    }
    let chat_window = app
        .get_webview_window("chat")
        .ok_or_else(|| "chat window missing".to_string())?;
    let logical_height = snapshot.height / scale.max(0.5);
    chat_window
        .set_size(LogicalSize::new(CHAT_WIDTH as f64, logical_height as f64))
        .map_err(|error| error.to_string())?;
    chat_window
        .set_position(PhysicalPosition::new(
            snapshot.x.round() as i32,
            snapshot.y.round() as i32,
        ))
        .map_err(|error| error.to_string())?;

    let should_emit = {
        let mut chat = state
            .chat
            .lock()
            .map_err(|_| "chat dock lock unavailable".to_string())?;
        let changed = chat.last_snapshot.as_ref() != Some(&snapshot);
        chat.side = snapshot.side;
        chat.last_snapshot = Some(snapshot.clone());
        changed
    };
    if should_emit {
        let _ = app.emit("pet://chat-dock", snapshot.clone());
    }
    Ok(Some(snapshot))
}

fn refresh_visible_overlays(app: &AppHandle) {
    let state = app.state::<NativeState>();
    let main_active = state
        .motion
        .lock()
        .map(|motion| motion.active)
        .unwrap_or(false);
    let chat_visible = state.chat.lock().map(|chat| chat.visible).unwrap_or(false);
    let windows = [("main", main_active), ("chat", chat_visible)]
        .into_iter()
        .filter(|(_, visible)| *visible)
        .filter_map(|(label, _)| app.get_webview_window(label))
        .collect::<Vec<_>>();
    if windows.is_empty() {
        return;
    }
    let _ = app.run_on_main_thread(move || {
        for window in windows {
            let _ = window.set_visible_on_all_workspaces(true);
            let _ = window.set_shadow(false);
            let _ = platform::apply_overlay_policy(&window);
        }
    });
}

fn emit_command(app: &AppHandle, command: &str) {
    let _ = app.emit("pet://command", command);
}

fn shortcut_id(input: &str) -> Option<u32> {
    Shortcut::from_str(input).ok().map(|shortcut| shortcut.id())
}

fn command_for_shortcut(shortcut: &Shortcut) -> Option<&'static str> {
    GLOBAL_SHORTCUTS.iter().find_map(|(binding, command)| {
        (shortcut_id(binding) == Some(shortcut.id())).then_some(*command)
    })
}

fn command_allowed_while_typing(command: &str, text_entry_active: bool) -> bool {
    matches!(command, "toggle-active" | "toggle-movement-paused") || !text_entry_active
}

fn handle_shortcut(
    app: &AppHandle,
    shortcut: &Shortcut,
    event: tauri_plugin_global_shortcut::ShortcutEvent,
) {
    if event.state() != ShortcutState::Pressed {
        return;
    }
    let Some(command) = command_for_shortcut(shortcut) else {
        return;
    };
    let input = app.state::<NativeState>();
    let text_entry_active = input
        .input
        .lock()
        .map(|state| state.text_entry_active)
        .unwrap_or(false);
    if command_allowed_while_typing(command, text_entry_active) {
        match command {
            "toggle-active" => {
                let visible = app
                    .get_webview_window("main")
                    .and_then(|window| window.is_visible().ok())
                    .unwrap_or(false);
                let _ = set_pet_active(app.clone(), !visible);
            }
            "signature-action" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = execute_signature_action(app, None).await;
                });
            }
            "toggle-movement-paused" => {
                let _ = toggle_runtime_movement_paused(app.clone());
            }
            _ => emit_command(app, command),
        }
    }
}

fn persist_motion(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<NativeState>();
    let (monitor, position) = {
        let motion = state
            .motion
            .lock()
            .map_err(|_| "motion lock unavailable".to_string())?;
        (motion.monitor.clone(), motion.position)
    };
    let mut stored = state
        .positions
        .lock()
        .map_err(|_| "position lock unavailable".to_string())?;
    stored.positions.insert(monitor, position);
    save_positions(app, &stored)
}

fn initialize_motion(app: &AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window missing".to_string())?;
    let monitor = active_monitor(&window)?;
    let bounds = monitor_bounds(&monitor);
    let scale = window.scale_factor().unwrap_or(monitor.scale_factor()) as f32;
    let key = monitor_key(&monitor);
    let saved = app
        .state::<NativeState>()
        .positions
        .lock()
        .ok()
        .and_then(|positions| positions.positions.get(&key).copied());
    let boundary_brakes = app
        .state::<NativeState>()
        .bitlings
        .lock()
        .ok()
        .and_then(|runtime| runtime.as_ref()?.active_definition())
        .is_some_and(|definition| definition.manifest.id == "el-drago");
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    motion.bounds = bounds;
    motion.monitor = key;
    motion.display_scale = scale.max(0.5);
    motion.position = saved
        .map(|position| motion.clamp_position(bounds, position))
        .unwrap_or_else(|| resting_pet_position(bounds, &motion.form, motion.display_scale));
    motion.boundary_brakes = boundary_brakes;
    motion.clear_boundary_brake();
    motion.initialized = true;
    motion.last_tick = Instant::now();
    let snapshot = motion.snapshot();
    drop(motion);
    set_window_position(&window, &snapshot);
    Ok(())
}

fn foreground_target_monitor(
    app: &AppHandle,
    window: &WebviewWindow,
) -> Result<tauri::Monitor, String> {
    let state = app.state::<NativeState>();
    if let Some(rect) = platform::foreground_window_rect() {
        if let Some(monitor) = monitor_for_rect(window, rect) {
            if let Ok(mut foreground) = state.foreground.lock() {
                foreground.last_external_monitor = Some(monitor_key(&monitor));
            }
            return Ok(monitor);
        }
    }

    let last = state
        .foreground
        .lock()
        .ok()
        .and_then(|foreground| foreground.last_external_monitor.clone());
    if let Some(last) = last {
        if let Some(monitor) = window.available_monitors().ok().and_then(|monitors| {
            monitors
                .into_iter()
                .find(|monitor| monitor_key(monitor) == last)
        }) {
            return Ok(monitor);
        }
    }

    if let Ok(pointer) = window.cursor_position() {
        if let Some(monitor) = window
            .monitor_from_point(pointer.x, pointer.y)
            .map_err(|error| error.to_string())?
        {
            return Ok(monitor);
        }
    }
    window
        .primary_monitor()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "No usable foreground display was detected".to_string())
}

fn update_target_monitor(app: &AppHandle, immediate: bool) -> Result<(), String> {
    if !immediate {
        let highly_active = app
            .state::<NativeState>()
            .bitlings
            .lock()
            .ok()
            .and_then(|runtime| {
                runtime
                    .as_ref()
                    .map(bitlings::BitlingRuntime::autonomy_config)
            })
            .is_some_and(|config| {
                config.activity_profile == bitlings::ActivityProfile::HighlyActive
            });
        if highly_active {
            return Ok(());
        }
    }
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window missing".to_string())?;
    let target = foreground_target_monitor(app, &window)?;
    let target_bounds = monitor_bounds(&target);
    let target_key = monitor_key(&target);
    let target_scale = target.scale_factor() as f32;
    let state = app.state::<NativeState>();

    if !immediate {
        let mut foreground = state
            .foreground
            .lock()
            .map_err(|_| "foreground lock unavailable".to_string())?;
        if !foreground.observe(&target_key) {
            return Ok(());
        }
    }

    let saved = state
        .positions
        .lock()
        .ok()
        .and_then(|positions| positions.positions.get(&target_key).copied());
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    if !motion.active || motion.unlocked || target_key == motion.monitor {
        return Ok(());
    }
    let current = motion.bounds;
    let destination = saved
        .map(|position| clamp_pet(target_bounds, position, &motion.form, target_scale))
        .unwrap_or_else(|| resting_pet_position(target_bounds, &motion.form, target_scale));
    if immediate {
        motion.position = destination;
        motion.velocity = (0.0, 0.0);
        motion.travel_bounds = None;
        motion.travel_target = None;
        motion.destination_bounds = None;
        motion.target_display = None;
        motion.hop_destination = None;
        motion.hop_at = None;
        motion.phase = MotionPhase::Idle;
    } else {
        motion.travel_bounds = Some(union_bounds(current, target_bounds));
        motion.travel_target = Some(destination);
        motion.destination_bounds = Some(target_bounds);
        motion.target_display = Some(target_key.clone());
        motion.phase = MotionPhase::Roaming;
    }
    motion.bounds = target_bounds;
    motion.monitor = target_key;
    motion.display_scale = target_scale.max(0.5);
    let snapshot = motion.snapshot();
    drop(motion);
    if immediate {
        set_window_position(&window, &snapshot);
        let _ = app.emit("pet://motion", snapshot);
        let _ = position_chat_window(app);
    }
    Ok(())
}

fn autonomy_tick(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<NativeState>();
    if state.shutting_down.load(Ordering::Relaxed) {
        return Ok(());
    }
    let config = state
        .bitlings
        .lock()
        .map_err(|_| "Bitling runtime lock unavailable".to_string())?
        .as_ref()
        .map(bitlings::BitlingRuntime::autonomy_config)
        .ok_or_else(|| "Bitling runtime is not initialized".to_string())?;
    let typing = state
        .input
        .lock()
        .map(|input| input.text_entry_active)
        .unwrap_or(false);
    let chat_open = state.chat.lock().map(|chat| chat.visible).unwrap_or(false);
    let provider_active = state
        .requests
        .lock()
        .map(|requests| !requests.is_empty())
        .unwrap_or(true);
    let mut autonomy = state
        .autonomy
        .lock()
        .map_err(|_| "autonomy lock unavailable".to_string())?;
    autonomy.sync(&config);
    let now = Instant::now();
    if config.active_id.is_none()
        || config.reduced_motion
        || config.movement_paused
        || config.timer_running
        || config.switch_in_progress
        || typing
        || chat_open
        || provider_active
        || config.activity_profile == bitlings::ActivityProfile::CalmProductivity
        || now < autonomy.blocked_until
    {
        autonomy.next_action = now + Duration::from_millis(900);
        drop(autonomy);
        stop_travel_motion(app, false);
        return Ok(());
    }
    if now < autonomy.next_action {
        return Ok(());
    }

    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window missing".to_string())?;
    let displays = window
        .available_monitors()
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|monitor| {
            (
                monitor_key(&monitor),
                monitor_bounds(&monitor),
                monitor.scale_factor() as f32,
            )
        })
        .collect::<Vec<_>>();
    if displays.is_empty() {
        autonomy.schedule_next(config.activity_profile);
        return Ok(());
    }

    let (current_position, current_bounds, current_monitor, current_form, current_scale, available) = {
        let motion = state
            .motion
            .lock()
            .map_err(|_| "motion lock unavailable".to_string())?;
        (
            motion.position,
            motion.bounds,
            motion.monitor.clone(),
            motion.form.clone(),
            motion.display_scale,
            motion.active
                && !motion.paused
                && !motion.unlocked
                && !motion.boundary_stalled
                && motion.travel_target.is_none()
                && motion.hop_destination.is_none()
                && motion.velocity.0.abs() <= 0.8
                && motion.velocity.1.abs() <= 0.8,
        )
    };
    if !available {
        autonomy.next_action = now + Duration::from_millis(700);
        return Ok(());
    }

    let chase_chance = if config.activity_profile == bitlings::ActivityProfile::HighlyActive {
        0.22
    } else {
        0.07
    };
    let chase = autonomy.random() < chase_chance;
    let pointer = chase.then(|| window.cursor_position().ok()).flatten();
    let pointer_display = pointer.as_ref().and_then(|point| {
        displays.iter().find(|(_, bounds, _)| {
            point.x as f32 >= bounds.x
                && point.x as f32 <= bounds.x + bounds.width
                && point.y as f32 >= bounds.y
                && point.y as f32 <= bounds.y + bounds.height
        })
    });

    let target_index = if let Some((pointer_monitor, _, _)) = pointer_display {
        displays
            .iter()
            .position(|(key, _, _)| key == pointer_monitor)
            .unwrap_or(0)
    } else if config.activity_profile == bitlings::ActivityProfile::HighlyActive {
        let mut index = (autonomy.random() * displays.len() as f32) as usize % displays.len();
        if displays.len() > 1 && autonomy.same_display_routes >= 2 {
            let alternatives = displays
                .iter()
                .enumerate()
                .filter(|(_, (key, _, _))| key != &current_monitor)
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            index = alternatives
                [(autonomy.random() * alternatives.len() as f32) as usize % alternatives.len()];
        }
        index
    } else {
        displays
            .iter()
            .position(|(key, _, _)| key == &current_monitor)
            .unwrap_or(0)
    };
    let (target_monitor, target_bounds, target_scale) = displays[target_index].clone();
    if target_monitor == current_monitor {
        autonomy.same_display_routes = autonomy.same_display_routes.saturating_add(1);
    } else {
        autonomy.same_display_routes = 0;
    }
    let target = if let Some(point) = pointer {
        let (_, _, visual_width, visual_height) = form_visual_geometry(&current_form);
        clamp_pet(
            target_bounds,
            StoredPoint {
                x: point.x as f32 - visual_width * target_scale * 0.5,
                y: point.y as f32 - visual_height * target_scale * 0.5,
            },
            &current_form,
            target_scale,
        )
    } else {
        random_point_in_bounds(
            target_bounds,
            current_position,
            &current_form,
            target_scale,
            &mut autonomy,
        )
    };
    let phase = if chase {
        MotionPhase::Chasing
    } else {
        MotionPhase::Roaming
    };
    let speed_multiplier = if config.activity_profile == bitlings::ActivityProfile::HighlyActive {
        1.15
    } else {
        0.9
    };

    let snapshot = {
        let mut motion = state
            .motion
            .lock()
            .map_err(|_| "motion lock unavailable".to_string())?;
        motion.speed_factor = (config.movement_speed * speed_multiplier / 360.0).clamp(0.44, 1.72);
        motion.target_display = Some(target_monitor.clone());
        if target_monitor != current_monitor
            && !bounds_touch_or_overlap(current_bounds, target_bounds)
        {
            let current_center = current_bounds.x + current_bounds.width * 0.5;
            let target_center = target_bounds.x + target_bounds.width * 0.5;
            let current_middle_y = current_bounds.y + current_bounds.height * 0.5;
            let target_middle_y = target_bounds.y + target_bounds.height * 0.5;
            let delta_x = target_center - current_center;
            let delta_y = target_middle_y - current_middle_y;
            let (exit, entry) = if delta_x.abs() >= delta_y.abs() {
                let (_, current_max_x, _, _) = motion.visual_origin_limits(current_bounds);
                let (target_min_x, target_max_x, _, _) =
                    pet_visual_origin_limits(target_bounds, &motion.form, target_scale);
                let exit_x = if delta_x >= 0.0 {
                    current_max_x - 8.0 * current_scale
                } else {
                    motion.visual_origin_limits(current_bounds).0 + 8.0 * current_scale
                };
                let entry_x = if delta_x >= 0.0 {
                    target_min_x + 8.0 * target_scale
                } else {
                    target_max_x - 8.0 * target_scale
                };
                (
                    motion.clamp_position(
                        current_bounds,
                        StoredPoint {
                            x: exit_x,
                            y: target.y,
                        },
                    ),
                    clamp_pet(
                        target_bounds,
                        StoredPoint {
                            x: entry_x,
                            y: target.y,
                        },
                        &motion.form,
                        target_scale,
                    ),
                )
            } else {
                let (_, _, current_min_y, current_max_y) =
                    motion.visual_origin_limits(current_bounds);
                let (_, _, target_min_y, target_max_y) =
                    pet_visual_origin_limits(target_bounds, &motion.form, target_scale);
                let exit_y = if delta_y >= 0.0 {
                    current_max_y - 8.0 * current_scale
                } else {
                    current_min_y + 8.0 * current_scale
                };
                let entry_y = if delta_y >= 0.0 {
                    target_min_y + 8.0 * target_scale
                } else {
                    target_max_y - 8.0 * target_scale
                };
                (
                    motion.clamp_position(
                        current_bounds,
                        StoredPoint {
                            x: target.x,
                            y: exit_y,
                        },
                    ),
                    clamp_pet(
                        target_bounds,
                        StoredPoint {
                            x: target.x,
                            y: entry_y,
                        },
                        &motion.form,
                        target_scale,
                    ),
                )
            };
            motion.phase = phase;
            motion.travel_target = Some(exit);
            motion.travel_bounds = Some(current_bounds);
            motion.hop_destination =
                Some((entry, target_bounds, target_monitor, target, target_scale));
            motion.hop_at = None;
            motion.destination_bounds = None;
        } else {
            motion.display_scale = target_scale.max(0.5);
            motion.phase = phase;
            motion.travel_target = Some(target);
            motion.travel_bounds = Some(if target_monitor == current_monitor {
                target_bounds
            } else {
                union_bounds(current_bounds, target_bounds)
            });
            motion.destination_bounds = Some(target_bounds);
        }
        motion.snapshot()
    };
    autonomy.schedule_next(config.activity_profile);
    drop(autonomy);
    let _ = app.emit("pet://motion", snapshot);
    Ok(())
}

fn bitling_data_root(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        let root = PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("Bitling AI");
        fs::create_dir_all(&root).map_err(|error| error.to_string())?;
        return Ok(root);
    }
    let root = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    Ok(root)
}

fn current_display_name(app: &AppHandle) -> String {
    app.state::<NativeState>()
        .motion
        .lock()
        .ok()
        .map(|motion| motion.monitor.clone())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "Current display".into())
}

fn emit_bitling_snapshots(app: &AppHandle) -> Result<(), String> {
    let display = current_display_name(app);
    let (registry, runtime) = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        let manager = slot
            .as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?;
        (
            manager.registry_snapshot(),
            manager.runtime_snapshot(display),
        )
    };
    let _ = app.emit("bitling://registry", registry);
    let _ = app.emit("bitling://runtime", runtime);
    Ok(())
}

#[tauri::command]
fn registry_snapshot(app: AppHandle) -> Result<bitlings::RegistrySnapshot, String> {
    let state = app.state::<NativeState>();
    let slot = state
        .bitlings
        .lock()
        .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
    slot.as_ref()
        .map(bitlings::BitlingRuntime::registry_snapshot)
        .ok_or_else(|| "Bitling runtime is not initialized".into())
}

#[tauri::command]
fn runtime_snapshot(app: AppHandle) -> Result<bitlings::RuntimeSnapshot, String> {
    let display = current_display_name(&app);
    let state = app.state::<NativeState>();
    let mut slot = state
        .bitlings
        .lock()
        .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
    slot.as_mut()
        .map(|runtime| runtime.runtime_snapshot(display))
        .ok_or_else(|| "Bitling runtime is not initialized".into())
}

#[tauri::command]
fn select_bitling(app: AppHandle, id: String) -> Result<bitlings::RegistrySnapshot, String> {
    let snapshot = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        let runtime = slot
            .as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?;
        runtime.select(&id)?;
        runtime.registry_snapshot()
    };
    emit_bitling_snapshots(&app)?;
    Ok(snapshot)
}

fn prepare_switch(app: &AppHandle) {
    let _ = set_chat_visible(app.clone(), false, false);
    if let Ok(mut motion) = app.state::<NativeState>().motion.lock() {
        motion.keys.clear();
        motion.velocity = (0.0, 0.0);
        motion.travel_target = None;
        motion.travel_bounds = None;
        motion.destination_bounds = None;
        motion.target_display = None;
        motion.hop_destination = None;
        motion.hop_at = None;
        motion.phase = MotionPhase::Idle;
        motion.form = "robot".into();
        motion.paused = false;
        motion.boundary_brakes = false;
        motion.clear_boundary_brake();
    }
}

#[tauri::command]
fn switch_bitling(app: AppHandle, id: String) -> Result<bitlings::SwitchTicket, String> {
    prepare_switch(&app);
    let ticket = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .switch_to(&id)?
    };
    let _ = set_pet_active(app.clone(), true)?;
    emit_bitling_snapshots(&app)?;
    refresh_signature_menu(&app);
    if let Ok(mut autonomy) = app.state::<NativeState>().autonomy.lock() {
        autonomy.next_action = Instant::now() + Duration::from_millis(700);
        autonomy.same_display_routes = 0;
    }
    let _ = app.emit("bitling://switched", ticket.clone());
    Ok(ticket)
}

#[tauri::command]
fn launch_selected_bitling(app: AppHandle) -> Result<bitlings::SwitchTicket, String> {
    prepare_switch(&app);
    let ticket = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .launch_selected()?
    };
    let _ = set_pet_active(app.clone(), true)?;
    emit_bitling_snapshots(&app)?;
    refresh_signature_menu(&app);
    if let Ok(mut autonomy) = app.state::<NativeState>().autonomy.lock() {
        autonomy.next_action = Instant::now() + Duration::from_millis(700);
        autonomy.same_display_routes = 0;
    }
    let _ = app.emit("bitling://switched", ticket.clone());
    Ok(ticket)
}

#[tauri::command]
fn deactivate_bitling(app: AppHandle) -> Result<bitlings::RuntimeSnapshot, String> {
    {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .deactivate()?;
    }
    let _ = set_pet_active(app.clone(), false)?;
    emit_bitling_snapshots(&app)?;
    refresh_signature_menu(&app);
    runtime_snapshot(app)
}

#[tauri::command]
fn set_activity_profile(
    app: AppHandle,
    profile: bitlings::ActivityProfile,
) -> Result<bitlings::RuntimeSnapshot, String> {
    let stop_now = profile == bitlings::ActivityProfile::CalmProductivity;
    {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .set_activity_profile(profile)?;
    }
    if let Ok(mut autonomy) = app.state::<NativeState>().autonomy.lock() {
        autonomy.profile = profile;
        autonomy.same_display_routes = 0;
        autonomy.next_action = Instant::now() + Duration::from_millis(250);
    }
    if stop_now {
        stop_travel_motion(&app, true);
    }
    emit_bitling_snapshots(&app)?;
    runtime_snapshot(app)
}

#[tauri::command]
fn update_runtime_preferences(
    app: AppHandle,
    preferences: bitlings::RuntimePreferences,
) -> Result<bitlings::RuntimeSnapshot, String> {
    let follow = preferences.follow_foreground_display;
    let reduced_motion = preferences.reduced_motion;
    {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .update_preferences(preferences)?;
    }
    if let Some(enabled) = follow {
        app.state::<NativeState>()
            .follow_foreground
            .store(enabled, Ordering::Relaxed);
        if enabled {
            let _ = update_target_monitor(&app, true);
        }
    }
    if reduced_motion == Some(true) {
        stop_travel_motion(&app, true);
    }
    if let Ok(mut autonomy) = app.state::<NativeState>().autonomy.lock() {
        autonomy.next_action = Instant::now() + Duration::from_millis(250);
    }
    emit_bitling_snapshots(&app)?;
    runtime_snapshot(app)
}

#[tauri::command]
fn set_runtime_movement_paused(
    app: AppHandle,
    paused: bool,
) -> Result<bitlings::RuntimeSnapshot, String> {
    apply_movement_paused(&app, paused)
}

fn apply_movement_paused(
    app: &AppHandle,
    paused: bool,
) -> Result<bitlings::RuntimeSnapshot, String> {
    let motion_snapshot = {
        let state = app.state::<NativeState>();
        let snapshot = if let Ok(mut motion) = state.motion.lock() {
            motion.paused = paused;
            motion.velocity = (0.0, 0.0);
            motion.keys.clear();
            motion.travel_target = None;
            motion.travel_bounds = None;
            motion.destination_bounds = None;
            motion.target_display = None;
            motion.hop_destination = None;
            motion.hop_at = None;
            motion.phase = MotionPhase::Idle;
            Some(motion.snapshot())
        } else {
            None
        };
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .set_movement_paused(paused)?;
        snapshot
    };
    if let Some(snapshot) = motion_snapshot {
        let _ = app.emit("pet://motion", snapshot);
    }
    let _ = persist_motion(app);
    if let Ok(mut autonomy) = app.state::<NativeState>().autonomy.lock() {
        autonomy.next_action = Instant::now() + Duration::from_millis(700);
    }
    emit_bitling_snapshots(app)?;
    refresh_movement_menu(app);
    runtime_snapshot(app.clone())
}

#[tauri::command]
fn toggle_runtime_movement_paused(app: AppHandle) -> Result<bitlings::RuntimeSnapshot, String> {
    let paused = runtime_snapshot(app.clone())?.movement_paused;
    apply_movement_paused(&app, !paused)
}

#[tauri::command]
fn move_pet_to_point(app: AppHandle, x: f32, y: f32) -> Result<MotionSnapshot, String> {
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    if motion.paused {
        return Err("Movement is paused. Press Command+Shift+S to resume.".into());
    }
    let target = motion.clamp_position(motion.bounds, StoredPoint { x, y });
    if motion.is_clear_of_boundary(target) {
        motion.clear_boundary_brake();
    }
    motion.travel_bounds = Some(motion.bounds);
    motion.travel_target = Some(target);
    motion.destination_bounds = Some(motion.bounds);
    motion.target_display = Some(motion.monitor.clone());
    motion.phase = MotionPhase::Manual;
    Ok(motion.snapshot())
}

#[tauri::command]
fn update_bitling_nickname(
    app: AppHandle,
    id: String,
    nickname: String,
) -> Result<bitlings::RegistrySnapshot, String> {
    let snapshot = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        let runtime = slot
            .as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?;
        runtime.update_nickname(&id, nickname)?;
        runtime.registry_snapshot()
    };
    emit_bitling_snapshots(&app)?;
    Ok(snapshot)
}

#[tauri::command]
fn install_bitling(
    app: AppHandle,
    draft: bitlings::BitlingDraft,
    create_and_launch: bool,
) -> Result<bitlings::BitlingDefinition, String> {
    let definition = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .install(draft)?
    };
    if create_and_launch {
        let _ = switch_bitling(app.clone(), definition.manifest.id.clone())?;
    } else {
        emit_bitling_snapshots(&app)?;
    }
    Ok(definition)
}

#[tauri::command]
fn duplicate_bitling(app: AppHandle, id: String) -> Result<bitlings::BitlingDefinition, String> {
    let definition = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .duplicate(&id)?
    };
    emit_bitling_snapshots(&app)?;
    Ok(definition)
}

#[tauri::command]
fn delete_bitling(app: AppHandle, id: String) -> Result<bitlings::RegistrySnapshot, String> {
    let snapshot = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        let runtime = slot
            .as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?;
        runtime.delete(&id)?;
        runtime.registry_snapshot()
    };
    emit_bitling_snapshots(&app)?;
    Ok(snapshot)
}

#[tauri::command]
fn start_bitling_timer(
    app: AppHandle,
    minutes: u32,
    label: String,
) -> Result<bitlings::TimerSnapshot, String> {
    let timer = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .start_timer(minutes, label)?
    };
    stop_travel_motion(&app, true);
    emit_bitling_snapshots(&app)?;
    Ok(timer)
}

#[tauri::command]
fn clear_bitling_timer(app: AppHandle) -> Result<(), String> {
    {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        slot.as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?
            .clear_timer()?;
    }
    emit_bitling_snapshots(&app)
}

#[tauri::command]
async fn run_signature_action(
    app: AppHandle,
    minutes: Option<u32>,
) -> Result<SignatureActionResult, String> {
    execute_signature_action(app, minutes).await
}

async fn execute_signature_action(
    app: AppHandle,
    minutes: Option<u32>,
) -> Result<SignatureActionResult, String> {
    let bitling_id = app
        .state::<NativeState>()
        .bitlings
        .lock()
        .ok()
        .and_then(|runtime| runtime.as_ref()?.active_definition())
        .map(|definition| definition.manifest.id)
        .unwrap_or_else(|| "none".into());
    let state = app.state::<NativeState>();
    if !begin_signature_action(&state.signature_active) {
        let message = "A signature action is already active".to_string();
        let _ = app.emit(
            "bitling://signature-event",
            SignatureActionEvent {
                phase: "failed".into(),
                bitling_id,
                message: message.clone(),
                result: None,
                error: Some(message.clone()),
            },
        );
        return Err(message);
    }
    let _ = app.emit(
        "bitling://signature-event",
        SignatureActionEvent {
            phase: "started".into(),
            bitling_id: bitling_id.clone(),
            message: "Signature action started".into(),
            result: None,
            error: None,
        },
    );
    let outcome = tokio::time::timeout(
        Duration::from_secs(8),
        perform_signature_action(app.clone(), minutes),
    )
    .await
    .map_err(|_| "Signature action timed out".to_string())
    .and_then(|result| result);
    state.signature_active.store(false, Ordering::SeqCst);
    match outcome {
        Ok(result) => {
            let _ = app.emit(
                "bitling://signature-event",
                SignatureActionEvent {
                    phase: "completed".into(),
                    bitling_id: result.bitling_id.clone(),
                    message: result.message.clone(),
                    result: Some(result.clone()),
                    error: None,
                },
            );
            Ok(result)
        }
        Err(error) => {
            if let Ok(mut motion) = app.state::<NativeState>().motion.lock() {
                motion.velocity = (0.0, 0.0);
                motion.phase = MotionPhase::Idle;
            }
            let _ = app.emit(
                "bitling://signature-event",
                SignatureActionEvent {
                    phase: "failed".into(),
                    bitling_id,
                    message: error.clone(),
                    result: None,
                    error: Some(error.clone()),
                },
            );
            Err(error)
        }
    }
}

fn begin_signature_action(active: &AtomicBool) -> bool {
    !active.swap(true, Ordering::SeqCst)
}

async fn perform_signature_action(
    app: AppHandle,
    minutes: Option<u32>,
) -> Result<SignatureActionResult, String> {
    let started_at = Instant::now();
    let (definition, base_message, timer, reduced_motion) = {
        let state = app.state::<NativeState>();
        let mut slot = state
            .bitlings
            .lock()
            .map_err(|_| "Bitling runtime lock unavailable".to_string())?;
        let runtime = slot
            .as_mut()
            .ok_or_else(|| "Bitling runtime is not initialized".to_string())?;
        let definition = runtime
            .active_definition()
            .ok_or_else(|| "No active Bitling".to_string())?;
        let message = if definition.manifest.origin == "user"
            && definition.manifest.signature_action.kind == "timer"
        {
            let duration = minutes
                .or(definition.manifest.signature_action.default_minutes)
                .unwrap_or(25)
                .clamp(1, 180);
            runtime.start_timer(duration, definition.manifest.signature_action.label.clone())?;
            format!("{} started for {duration} minutes", definition.nickname)
        } else {
            runtime.signature(minutes)?
        };
        let snapshot = runtime.runtime_snapshot(current_display_name(&app));
        (definition, message, snapshot.timer, snapshot.reduced_motion)
    };

    let id = definition.manifest.id.clone();
    let kind = definition.manifest.signature_action.kind.clone();
    let signature_label = definition.manifest.signature_action.label.clone();
    let mut message = base_message;
    let mut launcher = None;
    let mut status = None;
    let mut prompt = None;
    let mut target_form = None;
    let (animation_state, duration_ms) = match id.as_str() {
        "atlas" if reduced_motion => {
            message = "Atlas transformation is disabled while Reduced Motion is on".into();
            signature_visual_mode("atlas", true).expect("Atlas signature mode")
        }
        "atlas" => {
            let current = app
                .state::<NativeState>()
                .motion
                .lock()
                .map(|motion| motion.form.clone())
                .unwrap_or_else(|_| "robot".into());
            target_form = Some(if current == "truck" { "robot" } else { "truck" }.into());
            message = if target_form.as_deref() == Some("truck") {
                "Atlas transformation engaged"
            } else {
                "Atlas returning to robot form"
            }
            .into();
            signature_visual_mode("atlas", false).expect("Atlas signature mode")
        }
        "el-drago" => {
            message = if reduced_motion {
                "Dragon Emperor crest revealed"
            } else {
                "Dragon Emperor, awaken"
            }
            .into();
            signature_visual_mode("el-drago", reduced_motion).expect("El Drago signature mode")
        }
        "miso" => ("waiting".to_string(), 2_600),
        "byte" => {
            launcher = Some("recent".into());
            message = "Byte found your latest safe recent file".into();
            ("running".to_string(), 1_800)
        }
        "orbit" => {
            let providers = tauri::async_runtime::spawn_blocking({
                let app = app.clone();
                move || provider_statuses(app, None)
            })
            .await
            .map_err(|error| format!("Orbit status scan failed: {error}"))?;
            let ready = providers
                .iter()
                .filter(|provider| provider.state == "ready")
                .count();
            let report = format!("Runtime steady · {ready} provider connections ready");
            status = Some(report.clone());
            message = format!("Orbit scan: {report}");
            ("review".to_string(), 2_400)
        }
        "ember" => {
            const PROMPTS: [&str; 6] = [
                "Sketch a tool that removes one tiny daily annoyance.",
                "Write a scene that begins with an impossible notification.",
                "Combine two ordinary objects into one playful invention.",
                "Describe a room designed for a creature no one has seen.",
                "Make a three-color poster for a future local festival.",
                "Turn today’s smallest observation into a one-minute story.",
            ];
            let index = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_secs() as usize % PROMPTS.len())
                .unwrap_or(0);
            prompt = Some(PROMPTS[index].into());
            message = format!("Ember’s spark: {}", PROMPTS[index]);
            ("jumping".to_string(), 2_200)
        }
        _ => match kind.as_str() {
            "status" => ("review".to_string(), 1_800),
            "prompt" => ("jumping".to_string(), 1_800),
            "launcher" => {
                launcher = Some("applications".into());
                let _ = open_launcher_target("applications".into());
                ("running".to_string(), 1_500)
            }
            "timer" => ("waiting".to_string(), 1_800),
            "custom" => {
                message = format!("{} used {}", definition.nickname, signature_label);
                custom_signature_visual_mode(reduced_motion)
            }
            _ => ("waving".to_string(), 1_600),
        },
    };
    if let Ok(mut autonomy) = app.state::<NativeState>().autonomy.lock() {
        autonomy.block_for(Duration::from_millis(duration_ms));
    }
    if let Ok(mut motion) = app.state::<NativeState>().motion.lock() {
        motion.keys.clear();
        motion.travel_target = None;
        motion.travel_bounds = None;
        motion.destination_bounds = None;
        motion.target_display = None;
        motion.hop_destination = None;
        motion.hop_at = None;
        motion.velocity = (0.0, 0.0);
        motion.phase = MotionPhase::Idle;
    }
    let result = SignatureActionResult {
        bitling_id: id.clone(),
        kind,
        message,
        animation_state,
        duration_ms,
        timer,
        launcher,
        status,
        prompt,
        target_form: target_form.clone(),
    };
    if id == "byte" {
        tokio::time::sleep(Duration::from_millis(900)).await;
        tauri::async_runtime::spawn_blocking(|| open_launcher_target("recent".into()))
            .await
            .map_err(|error| format!("Byte finder failed: {error}"))??;
    }
    if let Some(form) = target_form {
        tokio::time::sleep(Duration::from_millis(duration_ms)).await;
        let snapshot = set_pet_form(app.clone(), form)?;
        let _ = app.emit("pet://motion", snapshot);
    }
    let elapsed = started_at.elapsed();
    let duration = Duration::from_millis(duration_ms);
    if elapsed < duration {
        tokio::time::sleep(duration - elapsed).await;
    }
    emit_bitling_snapshots(&app)?;
    Ok(result)
}

fn signature_visual_mode(id: &str, reduced_motion: bool) -> Option<(String, u64)> {
    match (id, reduced_motion) {
        ("atlas", true) => Some(("review".into(), 900)),
        ("atlas", false) => Some(("transforming".into(), 840)),
        ("el-drago", true) => Some(("spirit-summon".into(), 650)),
        ("el-drago", false) => Some(("spirit-summon".into(), 1_180)),
        _ => None,
    }
}

fn custom_signature_visual_mode(reduced_motion: bool) -> (String, u64) {
    (
        "custom-special".into(),
        if reduced_motion { 900 } else { 1_800 },
    )
}

#[tauri::command]
fn open_launcher_target(target: String) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        match target.as_str() {
            "applications" => std::process::Command::new("open")
                .arg("/Applications")
                .spawn()
                .map_err(|error| error.to_string())?,
            "recent" => {
                let home =
                    std::env::var("HOME").map_err(|_| "Home folder unavailable".to_string())?;
                let search = std::process::Command::new("/usr/bin/mdfind")
                    .args([
                        "-onlyin",
                        &home,
                        "kMDItemFSContentChangeDate >= $time.today(-30)",
                    ])
                    .output()
                    .map_err(|error| format!("Spotlight search unavailable: {error}"))?;
                let path = String::from_utf8_lossy(&search.stdout)
                    .lines()
                    .filter_map(|path| {
                        let candidate = Path::new(path);
                        let eligible = candidate.is_file()
                            && !path.contains("/Library/")
                            && !path.contains("/.Trash/");
                        eligible.then(|| {
                            let modified = candidate
                                .metadata()
                                .and_then(|metadata| metadata.modified())
                                .unwrap_or(UNIX_EPOCH);
                            (modified, path.to_owned())
                        })
                    })
                    .max_by_key(|(modified, _)| *modified)
                    .map(|(_, path)| path)
                    .ok_or_else(|| "Spotlight found no recent files".to_string())?;
                std::process::Command::new("open")
                    .args(["-R", &path])
                    .spawn()
                    .map_err(|error| error.to_string())?
            }
            _ => return Err("Unsupported launcher target".into()),
        };
        Ok("Launcher opened".into())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = target;
        Err("The starter launcher is available on macOS".into())
    }
}

#[tauri::command]
fn open_bitling_platform(app: AppHandle, destination: Option<String>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let visible_companion = app
        .get_webview_window("main")
        .filter(|window| window.is_visible().unwrap_or(false));
    #[cfg(target_os = "macos")]
    {
        app.set_activation_policy(tauri::ActivationPolicy::Regular)
            .map_err(|error| error.to_string())?;
        let _ = app.show();
    }
    let window = app
        .get_webview_window("platform")
        .ok_or_else(|| "platform window missing".to_string())?;
    window.show().map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    {
        let native_companion = visible_companion
            .as_ref()
            .and_then(|window| window.ns_window().ok())
            .map(|window| window as usize);
        let native_window = window.ns_window().map_err(|error| error.to_string())? as usize;
        app.run_on_main_thread(move || {
            let marker = unsafe { MainThreadMarker::new_unchecked() };
            let native_app = NSApplication::sharedApplication(marker);
            #[allow(deprecated)]
            native_app.activateIgnoringOtherApps(true);
            if let Some(native_companion) = native_companion {
                let native_companion = unsafe { &*(native_companion as *const NSWindow) };
                native_companion.orderFrontRegardless();
            }
            let native_window = unsafe { &*(native_window as *const NSWindow) };
            native_window.makeKeyAndOrderFront(None);
            native_window.orderFrontRegardless();
        })
        .map_err(|error| error.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.show().map_err(|error| error.to_string())?;
        window.set_focus().map_err(|error| error.to_string())?;
    }
    if let Some(destination) = destination {
        let _ = app.emit_to("platform", "bitling://navigate", destination);
    }
    Ok(())
}

#[tauri::command]
fn shutdown_app(app: AppHandle) -> Result<(), String> {
    let state = app.state::<NativeState>();
    if state.shutting_down.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    state.signature_active.store(false, Ordering::SeqCst);
    let _ = persist_motion(&app);
    if let Ok(mut runtime) = state.bitlings.lock() {
        if let Some(runtime) = runtime.as_mut() {
            let _ = runtime.clear_timer();
        }
    }
    if let Ok(requests) = state.requests.lock() {
        for cancelled in requests.values() {
            cancelled.store(true, Ordering::SeqCst);
        }
    }
    stop_local_server(&app);
    if let Ok(mut motion) = state.motion.lock() {
        motion.active = false;
        motion.paused = true;
        motion.keys.clear();
        motion.velocity = (0.0, 0.0);
        motion.travel_target = None;
        motion.travel_bounds = None;
        motion.destination_bounds = None;
        motion.target_display = None;
        motion.hop_destination = None;
        motion.hop_at = None;
        motion.phase = MotionPhase::Idle;
    }
    if let Ok(mut chat) = state.chat.lock() {
        chat.visible = false;
    }
    let _ = app.global_shortcut().unregister_all();
    for label in ["chat", "main", "platform"] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.hide();
        }
    }
    let exit_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(180)).await;
        exit_handle.exit(0);
    });
    Ok(())
}

#[tauri::command]
async fn convert_heic_image(data_url: String) -> Result<String, String> {
    let (header, payload) = data_url
        .split_once(',')
        .ok_or_else(|| "Malformed HEIC input".to_string())?;
    if !matches!(header, "data:image/heic;base64" | "data:image/heif;base64") {
        return Err("Only HEIC or HEIF input is accepted by the macOS converter".into());
    }
    let bytes = BASE64
        .decode(payload)
        .map_err(|_| "Malformed HEIC input".to_string())?;
    if bytes.len() > 20 * 1024 * 1024 {
        return Err("Picture exceeds 20 MB".into());
    }

    #[cfg(target_os = "macos")]
    {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "System clock is unavailable".to_string())?
            .as_nanos();
        let stem = format!("bitling-heic-{}-{stamp}", std::process::id());
        let work_dir = std::env::temp_dir().join(stem);
        fs::create_dir(&work_dir).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        fs::set_permissions(
            &work_dir,
            std::os::unix::fs::PermissionsExt::from_mode(0o700),
        )
        .map_err(|error| error.to_string())?;
        let input = work_dir.join("input.heic");
        let output = work_dir.join("output.png");
        let mut input_file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&input)
            .map_err(|error| error.to_string())?;
        input_file
            .write_all(&bytes)
            .map_err(|error| error.to_string())?;
        let conversion = Command::new("/usr/bin/sips")
            .args(["-s", "format", "png"])
            .arg(&input)
            .arg("--out")
            .arg(&output)
            .output()
            .await;
        let _ = fs::remove_file(&input);
        let status =
            conversion.map_err(|error| format!("macOS HEIC conversion failed: {error}"))?;
        if !status.status.success() {
            let _ = fs::remove_dir_all(&work_dir);
            return Err("macOS could not decode this HEIC picture".into());
        }
        let converted = fs::read(&output).map_err(|error| error.to_string());
        let _ = fs::remove_dir_all(&work_dir);
        let sanitized = bitlings::sanitize_image(&converted?)?;
        Ok(format!(
            "data:image/png;base64,{}",
            BASE64.encode(sanitized)
        ))
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = bytes;
        Err("HEIC conversion is available in the packaged macOS app".into())
    }
}

#[tauri::command]
fn save_secret(secret_name: String, value: String) -> Result<(), String> {
    keyring::Entry::new(KEYRING_SERVICE, &secret_name)
        .map_err(|error| error.to_string())?
        .set_password(&value)
        .map_err(|error| error.to_string())
}

fn api_provider_status(id: &str, credential_name: &str) -> ProviderStatus {
    let authenticated = secret(credential_name).is_ok();
    ProviderStatus {
        id: id.into(),
        state: if authenticated {
            "ready".into()
        } else {
            "signedOut".into()
        },
        available: true,
        authenticated,
        detail: if authenticated {
            "Credential stored securely".into()
        } else {
            "Add an API key to connect".into()
        },
    }
}

fn nonempty_path(value: Option<&str>) -> Option<&Path> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(Path::new)
}

fn cli_provider_status(
    provider: cli_adapter::CliProvider,
    override_path: Option<&Path>,
) -> ProviderStatus {
    let status = cli_adapter::check_cli_status(provider, override_path);
    ProviderStatus {
        id: provider.provider_id().into(),
        state: if !status.available {
            "unavailable".into()
        } else if status.authenticated {
            "ready".into()
        } else {
            "signedOut".into()
        },
        available: status.available,
        authenticated: status.authenticated,
        detail: status.detail,
    }
}

fn local_model_path(app: &AppHandle) -> PathBuf {
    app.path()
        .resource_dir()
        .ok()
        .map(|root| root.join("resources/models/qwen2.5-coder-1.5b-instruct-q4_k_m.gguf"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources/models/qwen2.5-coder-1.5b-instruct-q4_k_m.gguf")
        })
}

fn local_server_path(app: &AppHandle) -> PathBuf {
    let bundled = app
        .path()
        .resource_dir()
        .ok()
        .map(|root| root.join("bin/llama-server-aarch64-apple-darwin"))
        .unwrap_or_default();
    if bundled.is_file() {
        return bundled;
    }
    #[cfg(debug_assertions)]
    {
        let workspace =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bin/llama-server-aarch64-apple-darwin");
        if workspace.is_file() {
            return workspace;
        }
        PathBuf::from("/opt/homebrew/bin/llama-server")
    }
    #[cfg(not(debug_assertions))]
    bundled
}

fn local_runtime_path(app: &AppHandle) -> PathBuf {
    app.path()
        .resource_dir()
        .ok()
        .map(|root| root.join("bin"))
        .filter(|path| path.is_dir())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bin"))
}

fn local_runtime_is_complete(path: &Path) -> bool {
    LOCAL_RUNTIME_LIBRARIES
        .iter()
        .all(|library| path.join(library).is_file())
}

fn local_model_size_is_valid(size: u64) -> bool {
    size == LOCAL_MODEL_BYTES
}

fn local_model_checksum_is_valid(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 1024 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => hasher.update(&buffer[..count]),
            Err(_) => return false,
        }
    }
    format!("{:x}", hasher.finalize()) == LOCAL_MODEL_SHA256
}

fn local_brain_status(app: &AppHandle) -> ProviderStatus {
    let model = local_model_path(app);
    let server = local_server_path(app);
    let runtime = local_runtime_path(app);
    let model_size_valid = model
        .metadata()
        .map(|metadata| local_model_size_is_valid(metadata.len()))
        .unwrap_or(false);
    let model_complete = if model_size_valid {
        let cached = app
            .state::<NativeState>()
            .local_brain
            .lock()
            .ok()
            .and_then(|local| local.model_valid);
        cached.unwrap_or_else(|| {
            let valid = local_model_checksum_is_valid(&model);
            if let Ok(mut local) = app.state::<NativeState>().local_brain.lock() {
                local.model_valid = Some(valid);
            }
            valid
        })
    } else {
        false
    };
    let runtime_complete = local_runtime_is_complete(&runtime);
    let available = model_complete && server.is_file() && runtime_complete;
    ProviderStatus {
        id: LOCAL_PROVIDER_ID.into(),
        state: if available {
            "ready".into()
        } else {
            "unavailable".into()
        },
        available,
        // The local provider never uses credentials; readiness is separate from authentication.
        authenticated: false,
        detail: if available {
            format!("On-device {LOCAL_MODEL_NAME} · offline · Metal acceleration")
        } else if model.is_file() && !model_complete {
            "Local model is incomplete or corrupted; reinstall the model resource".into()
        } else if !runtime_complete {
            "Local inference runtime is incomplete; reinstall Bitling AI".into()
        } else {
            "Local model or inference runtime is missing from this installation".into()
        },
    }
}

async fn ensure_local_server(
    app: &AppHandle,
    cancelled: &AtomicBool,
) -> Result<LocalServerConnection, String> {
    let client = Client::new();
    let status = local_brain_status(app);
    if !status.available {
        return Err(status.detail);
    }
    let (connection, should_start) = {
        let state = app.state::<NativeState>();
        let mut local = state
            .local_brain
            .lock()
            .map_err(|_| "local brain lock unavailable".to_string())?;
        if let (Some(port), Some(api_key)) = (local.port, local.api_key.clone()) {
            (LocalServerConnection { port, api_key }, local.pid.is_none())
        } else {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
                .map_err(|error| format!("Unable to reserve a local brain port: {error}"))?;
            let port = listener
                .local_addr()
                .map_err(|error| format!("Unable to inspect the local brain port: {error}"))?
                .port();
            drop(listener);
            let mut random = [0_u8; 32];
            getrandom::fill(&mut random)
                .map_err(|error| format!("Unable to secure the local brain: {error}"))?;
            let api_key: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
            local.pid = Some(0);
            local.port = Some(port);
            local.api_key = Some(api_key.clone());
            (LocalServerConnection { port, api_key }, true)
        }
    };
    if should_start {
        let model = local_model_path(app);
        let server = local_server_path(app);
        let runtime = local_runtime_path(app);
        let child_result = Command::new(server)
            .args([
                "--model",
                model.to_string_lossy().as_ref(),
                "--host",
                "127.0.0.1",
                "--port",
                &connection.port.to_string(),
                "--api-key",
                &connection.api_key,
                "--ctx-size",
                "4096",
                "--n-predict",
                "1024",
                "--parallel",
                "1",
                "--n-gpu-layers",
                "99",
                "--no-webui",
                "--no-slots",
            ])
            .env("DYLD_LIBRARY_PATH", runtime)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match child_result {
            Ok(child) => child,
            Err(error) => {
                if let Ok(mut local) = app.state::<NativeState>().local_brain.lock() {
                    local.pid = None;
                    local.port = None;
                    local.api_key = None;
                }
                return Err(format!("Unable to start the local brain: {error}"));
            }
        };
        let pid = child.id().unwrap_or(0);
        if let Ok(mut local) = app.state::<NativeState>().local_brain.lock() {
            local.pid = Some(pid);
        }
        let process_app = app.clone();
        tokio::spawn(async move {
            let _ = child.wait().await;
            if let Ok(mut local) = process_app.state::<NativeState>().local_brain.lock() {
                if local.pid == Some(pid) {
                    local.pid = None;
                    local.port = None;
                    local.api_key = None;
                }
            }
        });
    }
    for _ in 0..300 {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Request cancelled".into());
        }
        if client
            .get(format!("http://127.0.0.1:{}/health", connection.port))
            .bearer_auth(&connection.api_key)
            .timeout(Duration::from_millis(350))
            .send()
            .await
            .map(|response| response.status().is_success())
            .unwrap_or(false)
        {
            return Ok(connection);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if let Ok(mut local) = app.state::<NativeState>().local_brain.lock() {
        local.pid = None;
        local.port = None;
        local.api_key = None;
    }
    Err("Local brain took too long to start".into())
}

fn stop_local_server(app: &AppHandle) {
    let pid = app
        .state::<NativeState>()
        .local_brain
        .lock()
        .ok()
        .and_then(|mut local| {
            local.port = None;
            local.api_key = None;
            local.pid.take()
        })
        .filter(|pid| *pid > 0);
    if let Some(pid) = pid {
        let _ = std::process::Command::new("/bin/kill")
            .arg(pid.to_string())
            .status();
    }
}

#[tauri::command]
fn provider_statuses(
    app: AppHandle,
    cli_overrides: Option<HashMap<String, String>>,
) -> Vec<ProviderStatus> {
    let codex_override = cli_overrides
        .as_ref()
        .and_then(|paths| paths.get("codex-cli"))
        .and_then(|path| nonempty_path(Some(path)));
    let claude_override = cli_overrides
        .as_ref()
        .and_then(|paths| paths.get("claude-cli"))
        .and_then(|path| nonempty_path(Some(path)));
    vec![
        local_brain_status(&app),
        api_provider_status("openai-api", "openai-api-key"),
        api_provider_status("anthropic-api", "anthropic-api-key"),
        api_provider_status("gemini-api", "gemini-api-key"),
        api_provider_status("openai-compatible", "compatible-api-key"),
        cli_provider_status(cli_adapter::CliProvider::Codex, codex_override),
        cli_provider_status(cli_adapter::CliProvider::Claude, claude_override),
    ]
}

#[tauri::command]
async fn test_provider(app: AppHandle, request: ProviderTestRequest) -> Result<String, String> {
    if request.provider == LOCAL_PROVIDER_ID {
        let status = local_brain_status(&app);
        return if status.available {
            Ok(status.detail)
        } else {
            Err(status.detail)
        };
    }
    let client = Client::new();
    match request.provider.as_str() {
        "openai-api" => {
            let key = secret("openai-api-key")?;
            client
                .get(format!("{OPENAI_API_ROOT}/v1/models"))
                .bearer_auth(key)
                .send()
                .await
                .map_err(|error| error.to_string())?
                .error_for_status()
                .map_err(|error| error.to_string())?;
        }
        "openai-compatible" => {
            let key = secret("compatible-api-key")?;
            let root = request.base_url.unwrap_or_else(|| OPENAI_API_ROOT.into());
            client
                .get(format!("{}/v1/models", root.trim_end_matches('/')))
                .bearer_auth(key)
                .send()
                .await
                .map_err(|error| error.to_string())?
                .error_for_status()
                .map_err(|error| error.to_string())?;
        }
        "anthropic-api" => {
            let key = secret("anthropic-api-key")?;
            client
                .get(format!("{ANTHROPIC_API_ROOT}/v1/models"))
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .send()
                .await
                .map_err(|error| error.to_string())?
                .error_for_status()
                .map_err(|error| error.to_string())?;
        }
        "gemini-api" => {
            let key = secret("gemini-api-key")?;
            client
                .get(format!("{GEMINI_API_ROOT}/v1beta/models"))
                .header("x-goog-api-key", key)
                .send()
                .await
                .map_err(|error| error.to_string())?
                .error_for_status()
                .map_err(|error| error.to_string())?;
        }
        "codex-cli" => {
            let status = cli_adapter::check_cli_status(
                cli_adapter::CliProvider::Codex,
                nonempty_path(request.cli_path.as_deref()),
            );
            if !status.available || !status.authenticated {
                return Err(status.detail);
            }
        }
        "claude-cli" => {
            let status = cli_adapter::check_cli_status(
                cli_adapter::CliProvider::Claude,
                nonempty_path(request.cli_path.as_deref()),
            );
            if !status.available || !status.authenticated {
                return Err(status.detail);
            }
        }
        other => return Err(format!("Unsupported provider: {other}")),
    }
    Ok(format!("{} connection verified", request.provider))
}

#[tauri::command]
fn connect_cli(provider: String, mode: String, cli_path: Option<String>) -> Result<String, String> {
    use cli_adapter::{CliProvider, LoginShell};

    let provider = CliProvider::from_provider_id(&provider)
        .ok_or_else(|| "Only Codex or Claude CLI can be connected this way".to_string())?;
    if mode != "browser" && mode != "device" {
        return Err("Connection mode must be browser or device".into());
    }
    if provider == CliProvider::Claude && mode == "device" {
        return Err(
            "Claude CLI does not expose a separate device-code login. Use browser sign in.".into(),
        );
    }
    let override_path = nonempty_path(cli_path.as_deref());
    let status = cli_adapter::check_cli_status(provider, override_path);
    if status.authenticated {
        return Ok(format!("{} is already connected", provider.display_name()));
    }
    let resolved =
        cli_adapter::resolve_cli(provider, override_path).ok_or_else(|| status.detail.clone())?;
    #[cfg(target_os = "macos")]
    {
        let mut command = cli_adapter::build_login_shell_command(
            provider,
            &resolved.executable,
            LoginShell::Posix,
        )
        .map_err(|error| error.to_string())?;
        if provider == CliProvider::Codex && mode == "device" {
            command.push_str(" '--device-auth'");
        }
        let script = format!(
            "tell application \"Terminal\" to do script {}",
            cli_adapter::quote_applescript_string(&command).map_err(|error| error.to_string())?
        );
        std::process::Command::new("osascript")
            .args(["-e", &script])
            .spawn()
            .map_err(|error| format!("Unable to open the official login in Terminal: {error}"))?;
    }
    #[cfg(target_os = "windows")]
    {
        let mut powershell = cli_adapter::build_login_shell_command(
            provider,
            &resolved.executable,
            LoginShell::PowerShell,
        )
        .map_err(|error| error.to_string())?;
        if provider == CliProvider::Codex && mode == "device" {
            powershell.push_str(" '--device-auth'");
        }
        std::process::Command::new("powershell.exe")
            .args(["-NoExit", "-Command", &powershell])
            .spawn()
            .map_err(|error| format!("Unable to open the official login in PowerShell: {error}"))?;
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let mut arguments: Vec<&str> = provider.login_args().to_vec();
        if provider == CliProvider::Codex && mode == "device" {
            arguments.push("--device-auth");
        }
        std::process::Command::new(&resolved.executable)
            .args(arguments)
            .spawn()
            .map_err(|error| error.to_string())?;
    }
    Ok(format!(
        "Opened the official {} login",
        provider.display_name()
    ))
}

#[tauri::command]
fn request_input_monitoring() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent")
            .spawn()
            .map_err(|error| error.to_string())?;
        Ok("Opened macOS Input Monitoring. Enable Bitling AI, then return here.".into())
    }
    #[cfg(target_os = "windows")]
    {
        Ok("Global gestures use the current Windows desktop. If Windows blocks a shortcut, restore Atlas with Ctrl + Shift + Space.".into())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Ok("Global gesture permissions are managed by your desktop environment.".into())
    }
}

#[tauri::command]
fn set_text_entry_active(app: AppHandle, active: bool) {
    if let Ok(mut input) = app.state::<NativeState>().input.lock() {
        input.text_entry_active = active;
    }
}

#[tauri::command]
fn set_pet_form(app: AppHandle, form: String) -> Result<MotionSnapshot, String> {
    if form != "robot" && form != "truck" {
        return Err("Unsupported pet form".into());
    }
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    motion.form = form;
    let snapshot = motion.snapshot();
    drop(motion);
    let _ = position_chat_window(&app);
    Ok(snapshot)
}

#[tauri::command]
fn set_pet_active(app: AppHandle, active: bool) -> Result<MotionSnapshot, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window missing".to_string())?;
    let boundary_brakes = active
        && app
            .state::<NativeState>()
            .bitlings
            .lock()
            .ok()
            .and_then(|runtime| runtime.as_ref()?.active_definition())
            .is_some_and(|definition| definition.manifest.id == "el-drago");
    let mut snapshot = {
        let state = app.state::<NativeState>();
        let mut motion = state
            .motion
            .lock()
            .map_err(|_| "motion lock unavailable".to_string())?;
        motion.active = active;
        motion.keys.clear();
        motion.velocity = (0.0, 0.0);
        motion.travel_target = None;
        motion.travel_bounds = None;
        motion.destination_bounds = None;
        motion.target_display = None;
        motion.hop_destination = None;
        motion.hop_at = None;
        motion.phase = MotionPhase::Idle;
        motion.boundary_brakes = boundary_brakes;
        motion.clear_boundary_brake();
        motion.snapshot()
    };
    if active {
        update_target_monitor(&app, true)?;
        snapshot = app
            .state::<NativeState>()
            .motion
            .lock()
            .map_err(|_| "motion lock unavailable".to_string())?
            .snapshot();
        window.show().map_err(|error| error.to_string())?;
        refresh_visible_overlays(&app);
    } else {
        let _ = persist_motion(&app);
        if let Ok(mut chat) = app.state::<NativeState>().chat.lock() {
            chat.visible = false;
            if let Some(mut snapshot) = chat.last_snapshot.clone() {
                snapshot.visible = false;
                chat.last_snapshot = Some(snapshot.clone());
                let _ = app.emit("pet://chat-dock", snapshot);
            }
        }
        if let Some(chat_window) = app.get_webview_window("chat") {
            let _ = chat_window.hide();
        }
        window.hide().map_err(|error| error.to_string())?;
    }
    Ok(snapshot)
}

#[tauri::command]
fn set_manual_motion(app: AppHandle, key: String, pressed: bool) -> Result<MotionSnapshot, String> {
    let key = key.to_lowercase();
    if !matches!(key.as_str(), "w" | "a" | "s" | "d") {
        return Err("Only W/A/S/D control a Bitling".into());
    }
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    if !motion.unlocked || motion.paused {
        return Ok(motion.snapshot());
    }
    motion.travel_target = None;
    motion.travel_bounds = None;
    motion.destination_bounds = None;
    motion.target_display = None;
    motion.hop_destination = None;
    motion.hop_at = None;
    if pressed {
        if motion.boundary_stalled && motion.manual_key_moves_away_from_boundary(&key) {
            motion.clear_boundary_brake();
        }
        motion.keys.insert(key);
        motion.phase = MotionPhase::Manual;
    } else {
        motion.keys.remove(&key);
        if motion.keys.is_empty() {
            motion.phase = MotionPhase::Idle;
        }
    }
    Ok(motion.snapshot())
}

#[tauri::command]
fn release_manual_motion(app: AppHandle) -> Result<MotionSnapshot, String> {
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    motion.keys.clear();
    if motion.phase == MotionPhase::Manual {
        motion.velocity = (0.0, 0.0);
        motion.phase = MotionPhase::Idle;
    }
    Ok(motion.snapshot())
}

#[tauri::command]
fn set_movement_speed(app: AppHandle, speed: f32) -> Result<MotionSnapshot, String> {
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    motion.speed_factor = (speed / 360.0).clamp(0.44, 1.72);
    Ok(motion.snapshot())
}

#[tauri::command]
fn toggle_movement_lock(app: AppHandle) -> Result<MotionSnapshot, String> {
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    motion.unlocked = !motion.unlocked;
    if motion.unlocked {
        motion.clear_boundary_brake();
    }
    motion.keys.clear();
    motion.velocity = (0.0, 0.0);
    motion.travel_target = None;
    motion.travel_bounds = None;
    motion.destination_bounds = None;
    motion.target_display = None;
    motion.hop_destination = None;
    motion.hop_at = None;
    motion.phase = MotionPhase::Idle;
    Ok(motion.snapshot())
}

#[tauri::command]
fn begin_pet_drag(app: AppHandle, grab_x: f32, grab_y: f32) -> Result<(), String> {
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    motion.drag_grab_logical = Some(StoredPoint {
        x: grab_x.max(0.0),
        y: grab_y.max(0.0),
    });
    Ok(())
}

#[tauri::command]
fn end_pet_drag(app: AppHandle) -> Result<(), String> {
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    motion.drag_grab_logical = None;
    Ok(())
}

#[tauri::command]
fn drag_pet_to(app: AppHandle, grab_x: f32, grab_y: f32) -> Result<MotionSnapshot, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window missing".to_string())?;
    let pointer = window
        .cursor_position()
        .map_err(|error| error.to_string())?;
    let pointer_monitor = window
        .monitor_from_point(pointer.x, pointer.y)
        .map_err(|error| error.to_string())?;
    let state = app.state::<NativeState>();
    let mut motion = state
        .motion
        .lock()
        .map_err(|_| "motion lock unavailable".to_string())?;
    if let Some(monitor) = pointer_monitor {
        motion.bounds = monitor_bounds(&monitor);
        motion.monitor = monitor_key(&monitor);
        motion.display_scale = (monitor.scale_factor() as f32).max(0.5);
    } else {
        motion.refresh_display_scale(window.scale_factor().unwrap_or(1.0) as f32);
    }
    motion.travel_target = None;
    motion.travel_bounds = None;
    motion.destination_bounds = None;
    motion.target_display = None;
    motion.hop_destination = None;
    motion.hop_at = None;
    let grab = motion.drag_grab_logical.unwrap_or(StoredPoint {
        x: grab_x.max(0.0),
        y: grab_y.max(0.0),
    });
    let raw_position = StoredPoint {
        x: pointer.x as f32 - grab.x * motion.display_scale,
        y: pointer.y as f32 - grab.y * motion.display_scale,
    };
    let bounded = motion.clamp_position(motion.bounds, raw_position);
    motion.position = bounded;
    motion.velocity = (0.0, 0.0);
    // A sustained user drag against an edge is positioning, not repeated
    // collisions. Only autonomous/manual motion increments the five-hit brake.
    if motion.is_clear_of_boundary(bounded) {
        motion.clear_boundary_brake();
    }
    if !motion.boundary_stalled {
        motion.phase = MotionPhase::Manual;
    }
    let snapshot = motion.snapshot();
    drop(motion);
    set_window_position(&window, &snapshot);
    let _ = app.emit("pet://motion", snapshot.clone());
    Ok(snapshot)
}

#[tauri::command]
fn persist_pet_position(app: AppHandle) -> Result<(), String> {
    persist_motion(&app)
}

#[tauri::command]
fn sync_foreground_display(app: AppHandle) -> Result<(), String> {
    update_target_monitor(&app, false)
}

#[tauri::command]
fn set_follow_foreground(app: AppHandle, enabled: bool) -> Result<(), String> {
    app.state::<NativeState>()
        .follow_foreground
        .store(enabled, Ordering::Relaxed);
    if enabled {
        update_target_monitor(&app, true)?;
    }
    Ok(())
}

#[tauri::command]
fn set_chat_visible(
    app: AppHandle,
    visible: bool,
    focus: bool,
) -> Result<ChatDockSnapshot, String> {
    let window = app
        .get_webview_window("chat")
        .ok_or_else(|| "chat window missing".to_string())?;
    let state = app.state::<NativeState>();
    if visible {
        {
            let mut chat = state
                .chat
                .lock()
                .map_err(|_| "chat dock lock unavailable".to_string())?;
            chat.visible = true;
        }
        let snapshot = position_chat_window(&app)?
            .ok_or_else(|| "chat dock could not be positioned".to_string())?;
        window.show().map_err(|error| error.to_string())?;
        refresh_visible_overlays(&app);
        if focus {
            window.set_focus().map_err(|error| error.to_string())?;
            let _ = app.emit_to("chat", "pet://chat-focus", ());
        }
        Ok(snapshot)
    } else {
        window.hide().map_err(|error| error.to_string())?;
        let snapshot = {
            let mut chat = state
                .chat
                .lock()
                .map_err(|_| "chat dock lock unavailable".to_string())?;
            chat.visible = false;
            let mut snapshot = chat.last_snapshot.clone().unwrap_or(ChatDockSnapshot {
                side: chat.side,
                x: 0.0,
                y: 0.0,
                width: CHAT_WIDTH,
                height: CHAT_HEIGHT,
                visible: false,
                form: "robot".into(),
                pet_bounds: VisualBounds {
                    x: 0.0,
                    y: 0.0,
                    width: ROBOT_VISUAL_WIDTH,
                    height: CHAT_HEIGHT,
                },
            });
            snapshot.visible = false;
            chat.last_snapshot = Some(snapshot.clone());
            snapshot
        };
        let _ = app.emit("pet://chat-dock", snapshot.clone());
        Ok(snapshot)
    }
}

#[tauri::command]
fn focus_pet_window(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window missing".to_string())?;
    window.show().map_err(|error| error.to_string())?;
    refresh_visible_overlays(&app);
    window.set_focus().map_err(|error| error.to_string())
}

fn emit_chunk(
    app: &AppHandle,
    request: &ChatRequest,
    delta: String,
    done: bool,
    error: Option<String>,
) {
    let _ = app.emit(
        "pet://provider-chunk",
        ProviderChunk {
            request_id: request.request_id.clone(),
            provider: request.provider.clone(),
            delta,
            done,
            error,
        },
    );
}

fn find_stream_text(value: &Value) -> Option<String> {
    [
        "/choices/0/delta/content",
        "/delta/text",
        "/candidates/0/content/parts/0/text",
        "/content_block/text",
        "/message/content/0/text",
        "/text",
    ]
    .iter()
    .find_map(|path| {
        value
            .pointer(path)
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

async fn stream_sse(
    response: reqwest::Response,
    app: &AppHandle,
    request: &ChatRequest,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let mut output = String::new();
    let mut buffer = String::new();
    let mut stream = response.bytes_stream();
    while let Some(next) = stream.next().await {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Request cancelled".into());
        }
        let bytes = next.map_err(|error| error.to_string())?;
        buffer.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(split) = buffer.find("\n\n") {
            let event = buffer[..split].to_string();
            buffer.drain(..split + 2);
            for line in event.lines().filter_map(|line| {
                line.strip_prefix("data: ")
                    .or_else(|| line.strip_prefix("data:"))
            }) {
                if line.trim() == "[DONE]" {
                    continue;
                }
                if let Ok(value) = serde_json::from_str::<Value>(line.trim()) {
                    if let Some(delta) = find_stream_text(&value) {
                        output.push_str(&delta);
                        emit_chunk(app, request, delta, false, None);
                    }
                }
            }
        }
    }
    Ok(output)
}

async fn stream_openai(
    client: &Client,
    app: &AppHandle,
    request: &ChatRequest,
    key: &str,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let root = request
        .base_url
        .clone()
        .unwrap_or_else(|| OPENAI_API_ROOT.into());
    let body = json!({ "model": request.model, "stream": true, "messages": [{"role": "system", "content": SYSTEM_PROMPT}, {"role": "user", "content": request.prompt}], "temperature": 0.7 });
    let response = client
        .post(format!(
            "{}/v1/chat/completions",
            root.trim_end_matches('/')
        ))
        .bearer_auth(key)
        .json(&body)
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?;
    stream_sse(response, app, request, cancelled).await
}

async fn stream_anthropic(
    client: &Client,
    app: &AppHandle,
    request: &ChatRequest,
    key: &str,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let root = request
        .base_url
        .clone()
        .unwrap_or_else(|| ANTHROPIC_API_ROOT.into());
    let body = json!({ "model": request.model, "max_tokens": 1200, "stream": true, "system": SYSTEM_PROMPT, "messages": [{"role": "user", "content": request.prompt}] });
    let response = client
        .post(format!("{}/v1/messages", root.trim_end_matches('/')))
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?;
    stream_sse(response, app, request, cancelled).await
}

async fn stream_gemini(
    client: &Client,
    app: &AppHandle,
    request: &ChatRequest,
    key: &str,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let root = request
        .base_url
        .clone()
        .unwrap_or_else(|| GEMINI_API_ROOT.into());
    let body = json!({ "system_instruction": { "parts": [{ "text": SYSTEM_PROMPT }] }, "contents": [{ "role": "user", "parts": [{ "text": request.prompt }] }] });
    let response = client
        .post(format!(
            "{}/v1beta/models/{}:streamGenerateContent?alt=sse",
            root.trim_end_matches('/'),
            request.model
        ))
        .header("x-goog-api-key", key)
        .json(&body)
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?;
    stream_sse(response, app, request, cancelled).await
}

async fn stream_cli(
    app: &AppHandle,
    request: &ChatRequest,
    provider: cli_adapter::CliProvider,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let override_path = nonempty_path(request.cli_path.as_deref());
    let status = cli_adapter::check_cli_status(provider, override_path);
    if !status.available || !status.authenticated {
        return Err(status.detail);
    }
    let resolved = cli_adapter::resolve_cli(provider, override_path)
        .ok_or_else(|| format!("{} CLI is unavailable", provider.display_name()))?;
    let mut command = Command::new(&resolved.executable);
    match provider {
        cli_adapter::CliProvider::Codex => {
            command.args([
                "exec",
                "--json",
                "--ephemeral",
                "--ignore-user-config",
                "--ignore-rules",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
            ]);
        }
        cli_adapter::CliProvider::Claude => {
            command.args(provider.chat_args());
        }
    }
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        command.current_dir(home);
    }
    let cli_prompt = format!("{SYSTEM_PROMPT}\n\nUser request:\n{}", request.prompt);
    let mut child = command
        .arg(cli_prompt)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            format!(
                "Unable to start {} at {}: {error}",
                provider.display_name(),
                resolved.executable.display()
            )
        })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "CLI stdout unavailable".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "CLI stderr unavailable".to_string())?;
    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut output = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str(&line);
        }
        output
    });
    let mut lines = BufReader::new(stdout).lines();
    let mut output = String::new();
    loop {
        let next = tokio::select! {
            line = lines.next_line() => line.map_err(|error| error.to_string())?,
            _ = tokio::time::sleep(Duration::from_millis(100)) => {
                if cancelled.load(Ordering::Relaxed) {
                    let _ = child.kill().await;
                    let _ = stderr_task.await;
                    return Err("Request cancelled".into());
                }
                continue;
            }
        };
        let Some(line) = next else {
            break;
        };
        let delta = match provider {
            cli_adapter::CliProvider::Codex => cli_adapter::parse_codex_jsonl_assistant_text(&line),
            cli_adapter::CliProvider::Claude => serde_json::from_str::<Value>(&line)
                .ok()
                .and_then(|value| find_stream_text(&value)),
        };
        if let Some(delta) = delta.filter(|delta| !delta.trim().is_empty()) {
            output.push_str(&delta);
            emit_chunk(app, request, delta, false, None);
        }
    }
    let status = child.wait().await.map_err(|error| error.to_string())?;
    let stderr = stderr_task.await.unwrap_or_default();
    if !status.success() {
        let detail = cli_adapter::redact_sensitive_stderr(stderr.trim());
        return Err(if detail.is_empty() {
            format!("{} exited with {status}", provider.display_name())
        } else {
            format!("{} failed: {detail}", provider.display_name())
        });
    }
    if output.trim().is_empty() {
        let detail = cli_adapter::redact_sensitive_stderr(stderr.trim());
        return Err(if detail.is_empty() {
            format!("{} returned no assistant text", provider.display_name())
        } else {
            format!(
                "{} returned no assistant text: {detail}",
                provider.display_name()
            )
        });
    }
    Ok(output)
}

#[tauri::command]
async fn cancel_request(app: AppHandle, request_id: String) -> Result<(), String> {
    if let Ok(requests) = app.state::<NativeState>().requests.lock() {
        if let Some(cancelled) = requests.get(&request_id) {
            cancelled.store(true, Ordering::Relaxed);
        }
    }
    Ok(())
}

#[tauri::command]
async fn chat_request(app: AppHandle, request: ChatRequest) -> Result<ChatResponse, String> {
    if request.provider == LOCAL_PROVIDER_ID {
        if request.base_url.is_some() || request.cli_path.is_some() {
            return Err(
                "The on-device brain does not accept endpoints, credentials, CLI paths, or tools"
                    .into(),
            );
        }
        if request.prompt.chars().count() > 12_000 {
            return Err("The on-device prompt is too long for the 4,096-token context".into());
        }
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    app.state::<NativeState>()
        .requests
        .lock()
        .map_err(|_| "request lock unavailable".to_string())?
        .insert(request.request_id.clone(), cancelled.clone());
    let client = Client::new();
    let result = async {
        match request.provider.as_str() {
            LOCAL_PROVIDER_ID => match ensure_local_server(&app, &cancelled).await {
                Ok(connection) => {
                    let mut local_request = request.clone();
                    local_request.model = LOCAL_MODEL_NAME.into();
                    local_request.base_url = Some(format!("http://127.0.0.1:{}", connection.port));
                    stream_openai(
                        &client,
                        &app,
                        &local_request,
                        &connection.api_key,
                        &cancelled,
                    )
                    .await
                }
                Err(error) => Err(error),
            },
            "openai-api" => {
                let mut official_request = request.clone();
                official_request.base_url = Some(OPENAI_API_ROOT.into());
                stream_openai(
                    &client,
                    &app,
                    &official_request,
                    &secret("openai-api-key")?,
                    &cancelled,
                )
                .await
            }
            "openai-compatible" => {
                stream_openai(
                    &client,
                    &app,
                    &request,
                    &secret("compatible-api-key")?,
                    &cancelled,
                )
                .await
            }
            "anthropic-api" => {
                let mut official_request = request.clone();
                official_request.base_url = Some(ANTHROPIC_API_ROOT.into());
                stream_anthropic(
                    &client,
                    &app,
                    &official_request,
                    &secret("anthropic-api-key")?,
                    &cancelled,
                )
                .await
            }
            "gemini-api" => {
                let mut official_request = request.clone();
                official_request.base_url = Some(GEMINI_API_ROOT.into());
                stream_gemini(
                    &client,
                    &app,
                    &official_request,
                    &secret("gemini-api-key")?,
                    &cancelled,
                )
                .await
            }
            "codex-cli" => {
                stream_cli(&app, &request, cli_adapter::CliProvider::Codex, &cancelled).await
            }
            "claude-cli" => {
                stream_cli(&app, &request, cli_adapter::CliProvider::Claude, &cancelled).await
            }
            other => Err(format!("Unsupported provider: {other}")),
        }
    }
    .await;
    if let Ok(mut requests) = app.state::<NativeState>().requests.lock() {
        requests.remove(&request.request_id);
    }
    match result {
        Ok(text) => {
            emit_chunk(&app, &request, String::new(), true, None);
            Ok(ChatResponse {
                request_id: request.request_id,
                provider: request.provider,
                text,
            })
        }
        Err(error) => {
            emit_chunk(&app, &request, String::new(), true, Some(error.clone()));
            Err(error)
        }
    }
}

fn handle_tray_command(app: &AppHandle, id: &str) {
    match id {
        "show-hide" => {
            let visible = app
                .get_webview_window("main")
                .and_then(|window| window.is_visible().ok())
                .unwrap_or(false);
            let _ = set_pet_active(app.clone(), !visible);
        }
        "chat" => emit_command(app, "toggle-chat"),
        "controls" => emit_command(app, "toggle-controls"),
        "signature" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = execute_signature_action(app, None).await;
            });
        }
        "movement" => {
            let _ = toggle_runtime_movement_paused(app.clone());
        }
        "platform" => {
            let _ = open_bitling_platform(app.clone(), Some("home".into()));
        }
        "settings" => {
            let _ = open_bitling_platform(app.clone(), Some("settings".into()));
        }
        "quit" => {
            let _ = shutdown_app(app.clone());
        }
        _ => {}
    }
}

fn active_signature_label(app: &AppHandle) -> String {
    app.state::<NativeState>()
        .bitlings
        .lock()
        .ok()
        .and_then(|runtime| runtime.as_ref()?.active_definition())
        .map(|definition| definition.manifest.signature_action.label)
        .unwrap_or_else(|| "Signature Action".into())
}

fn refresh_signature_menu(app: &AppHandle) {
    let label = active_signature_label(app);
    if let Ok(menu) = app.state::<NativeState>().signature_menu.lock() {
        if let Some(item) = menu.as_ref() {
            let _ = item.set_text(format!("Signature: {label}"));
        }
    }
}

fn movement_menu_label(app: &AppHandle) -> &'static str {
    let paused = app
        .state::<NativeState>()
        .bitlings
        .lock()
        .ok()
        .and_then(|runtime| {
            runtime
                .as_ref()
                .map(bitlings::BitlingRuntime::autonomy_config)
        })
        .is_some_and(|config| config.movement_paused);
    if paused {
        "Resume Movement"
    } else {
        "Pause Movement"
    }
}

fn refresh_movement_menu(app: &AppHandle) {
    let label = movement_menu_label(app);
    if let Ok(menu) = app.state::<NativeState>().movement_menu.lock() {
        if let Some(item) = menu.as_ref() {
            let _ = item.set_text(label);
        }
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let platform = MenuItem::with_id(app, "platform", "Open Bitling AI", true, None::<&str>)?;
    let show = MenuItem::with_id(app, "show-hide", "Show / Hide Bitling", true, None::<&str>)?;
    let chat = MenuItem::with_id(app, "chat", "Open chat", true, None::<&str>)?;
    let controls = MenuItem::with_id(app, "controls", "Show controls", true, None::<&str>)?;
    let signature = MenuItem::with_id(
        app,
        "signature",
        format!("Signature: {}", active_signature_label(app)),
        true,
        None::<&str>,
    )?;
    let movement = MenuItem::with_id(
        app,
        "movement",
        movement_menu_label(app),
        true,
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Bitling AI & Pets", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &platform, &show, &chat, &controls, &signature, &movement, &settings, &quit,
        ],
    )?;
    if let Ok(mut slot) = app.state::<NativeState>().signature_menu.lock() {
        *slot = Some(signature.clone());
    }
    if let Ok(mut slot) = app.state::<NativeState>().movement_menu.lock() {
        *slot = Some(movement.clone());
    }
    let mut tray = TrayIconBuilder::with_id("bitling-ai-tray")
        .tooltip("Bitling AI")
        .menu(&menu);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    let _ = tray
        .on_menu_event(|app, event| handle_tray_command(app, event.id().as_ref()))
        .build(app)?;
    Ok(())
}

fn main() {
    migrate_legacy_webview_data();
    let autostart = tauri_plugin_autostart::Builder::new();
    #[cfg(target_os = "macos")]
    let autostart = autostart.macos_launcher(MacosLauncher::LaunchAgent);
    tauri::Builder::default()
        .manage(NativeState::default())
        .plugin(autostart.build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(handle_shortcut)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            registry_snapshot,
            runtime_snapshot,
            select_bitling,
            switch_bitling,
            launch_selected_bitling,
            deactivate_bitling,
            set_activity_profile,
            update_runtime_preferences,
            set_runtime_movement_paused,
            toggle_runtime_movement_paused,
            move_pet_to_point,
            update_bitling_nickname,
            install_bitling,
            duplicate_bitling,
            delete_bitling,
            start_bitling_timer,
            clear_bitling_timer,
            run_signature_action,
            open_launcher_target,
            open_bitling_platform,
            shutdown_app,
            convert_heic_image,
            save_secret,
            provider_statuses,
            test_provider,
            connect_cli,
            request_input_monitoring,
            set_text_entry_active,
            set_pet_form,
            set_pet_active,
            set_manual_motion,
            release_manual_motion,
            set_movement_speed,
            toggle_movement_lock,
            begin_pet_drag,
            drag_pet_to,
            end_pet_drag,
            persist_pet_position,
            sync_foreground_display,
            set_follow_foreground,
            set_chat_visible,
            focus_pet_window,
            cancel_request,
            chat_request
        ])
        .on_window_event(|window, event| {
            if window.label() == "platform" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = shutdown_app(window.app_handle().clone());
                }
            }
            if window.label() == "main" {
                if let tauri::WindowEvent::ScaleFactorChanged { scale_factor, .. } = event {
                    let app = window.app_handle();
                    if let Some(snapshot) = refresh_motion_scale(app, *scale_factor as f32) {
                        let _ = window.set_position(PhysicalPosition::new(
                            snapshot.x.round() as i32,
                            snapshot.y.round() as i32,
                        ));
                        let _ = app.emit("pet://motion", snapshot);
                        let _ = position_chat_window(app);
                    }
                }
            }
        })
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.handle()
                .set_activation_policy(tauri::ActivationPolicy::Regular)?;
            let handle = app.handle().clone();
            let bitling_root = bitling_data_root(&handle)?;
            let bitling_runtime = bitlings::BitlingRuntime::load(bitling_root)?;
            *handle
                .state::<NativeState>()
                .bitlings
                .lock()
                .map_err(|_| "Bitling runtime lock unavailable")? = Some(bitling_runtime);
            *handle
                .state::<NativeState>()
                .positions
                .lock()
                .map_err(|_| "position lock unavailable")? = load_positions(&handle);
            let window = app
                .get_webview_window("main")
                .ok_or("main window missing")?;
            let chat_window = app
                .get_webview_window("chat")
                .ok_or("chat window missing")?;
            let platform_window = app
                .get_webview_window("platform")
                .ok_or("platform window missing")?;
            let _ = window.set_visible_on_all_workspaces(true);
            let _ = chat_window.set_visible_on_all_workspaces(true);
            let _ = window.set_shadow(false);
            let _ = chat_window.set_shadow(false);
            let _ = platform_window.set_shadow(true);
            let _ = platform::apply_overlay_policy(&window);
            initialize_motion(&handle).map_err(|error| error.to_string())?;
            let initially_active = runtime_snapshot(handle.clone())?.active_id.is_some();
            if !initially_active {
                if let Ok(mut motion) = handle.state::<NativeState>().motion.lock() {
                    motion.active = false;
                }
                let _ = window.hide();
            } else {
                let _ = window.show();
            }
            let _ = platform_window.show();
            let _ = update_target_monitor(&handle, true);
            build_tray(&handle)?;
            let launch_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let _ = open_bitling_platform(launch_handle, Some("home".into()));
            });
            for (shortcut, _) in GLOBAL_SHORTCUTS {
                let _ = handle.global_shortcut().register(shortcut);
            }
            let tick_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_millis(16));
                loop {
                    interval.tick().await;
                    if tick_handle
                        .state::<NativeState>()
                        .shutting_down
                        .load(Ordering::Relaxed)
                    {
                        break;
                    }
                    let state = tick_handle.state::<NativeState>();
                    let snapshot = state.motion.lock().ok().and_then(|mut motion| {
                        if motion.tick() {
                            Some(motion.snapshot())
                        } else {
                            None
                        }
                    });
                    if let Some(snapshot) = snapshot {
                        if let Some(window) = tick_handle.get_webview_window("main") {
                            set_window_position(&window, &snapshot);
                        }
                        let _ = tick_handle.emit("pet://motion", snapshot);
                        let _ = position_chat_window(&tick_handle);
                    }
                }
            });
            let autonomy_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_millis(250));
                loop {
                    interval.tick().await;
                    if autonomy_handle
                        .state::<NativeState>()
                        .shutting_down
                        .load(Ordering::Relaxed)
                    {
                        break;
                    }
                    let _ = autonomy_tick(&autonomy_handle);
                }
            });
            let follow_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_millis(450));
                loop {
                    interval.tick().await;
                    if follow_handle
                        .state::<NativeState>()
                        .shutting_down
                        .load(Ordering::Relaxed)
                    {
                        break;
                    }
                    if follow_handle
                        .state::<NativeState>()
                        .follow_foreground
                        .load(Ordering::Relaxed)
                    {
                        let _ = update_target_monitor(&follow_handle, false);
                    }
                    refresh_visible_overlays(&follow_handle);
                }
            });
            let runtime_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(1));
                loop {
                    interval.tick().await;
                    if runtime_handle
                        .state::<NativeState>()
                        .shutting_down
                        .load(Ordering::Relaxed)
                    {
                        break;
                    }
                    let _ = emit_bitling_snapshots(&runtime_handle);
                }
            });
            let _ = emit_bitling_snapshots(&handle);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Bitling AI")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                if !app
                    .state::<NativeState>()
                    .shutting_down
                    .load(Ordering::SeqCst)
                {
                    api.prevent_exit();
                    let _ = shutdown_app(app.clone());
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_shortcuts_match_the_documented_commands() {
        for (binding, command) in GLOBAL_SHORTCUTS {
            let shortcut = Shortcut::from_str(binding).expect("documented shortcut should parse");
            assert_eq!(command_for_shortcut(&shortcut), Some(command));
        }
    }

    #[test]
    fn bare_keys_are_not_global_shortcuts() {
        for binding in ["TAB", "Z", "X", "T", "S"] {
            let shortcut = Shortcut::from_str(binding).expect("bare key should parse");
            assert_eq!(command_for_shortcut(&shortcut), None);
        }
    }

    #[test]
    fn local_brain_accepts_only_the_pinned_complete_model_size() {
        assert_eq!(LOCAL_PROVIDER_ID, "local-slm");
        assert_eq!(LOCAL_MODEL_NAME, "qwen2.5-coder-1.5b-instruct-q4_k_m");
        assert!(local_model_size_is_valid(LOCAL_MODEL_BYTES));
        assert!(!local_model_size_is_valid(LOCAL_MODEL_BYTES - 1));
        assert!(!local_model_size_is_valid(LOCAL_MODEL_BYTES + 1));
        assert!(LOCAL_RUNTIME_LIBRARIES.contains(&"libllama-server-impl.dylib"));
        assert!(LOCAL_RUNTIME_LIBRARIES.contains(&"libggml.0.dylib"));
    }

    #[test]
    fn official_api_provider_roots_are_pinned() {
        assert_eq!(OPENAI_API_ROOT, "https://api.openai.com");
        assert_eq!(ANTHROPIC_API_ROOT, "https://api.anthropic.com");
        assert_eq!(GEMINI_API_ROOT, "https://generativelanguage.googleapis.com");
    }

    #[test]
    fn text_entry_keeps_non_activation_commands_quiet() {
        assert!(command_allowed_while_typing("toggle-active", true));
        assert!(command_allowed_while_typing("toggle-movement-paused", true));
        assert!(!command_allowed_while_typing("toggle-controls", true));
        assert!(!command_allowed_while_typing("toggle-chat", true));
        assert!(!command_allowed_while_typing("transform", true));
        assert!(!command_allowed_while_typing("signature-action", true));
    }

    #[test]
    fn command_shift_t_routes_to_the_active_signature() {
        let shortcut = Shortcut::from_str("CommandOrControl+Shift+T").unwrap();
        assert_eq!(command_for_shortcut(&shortcut), Some("signature-action"));
    }

    #[test]
    fn command_shift_s_routes_to_the_stationary_toggle() {
        let shortcut = Shortcut::from_str("CommandOrControl+Shift+S").unwrap();
        assert_eq!(
            command_for_shortcut(&shortcut),
            Some("toggle-movement-paused")
        );
    }

    #[test]
    fn signature_guard_rejects_reentry_and_recovers() {
        let active = AtomicBool::new(false);
        assert!(begin_signature_action(&active));
        assert!(!begin_signature_action(&active));
        active.store(false, Ordering::SeqCst);
        assert!(begin_signature_action(&active));
    }

    #[test]
    fn el_drago_signature_summons_in_normal_and_reduced_motion_modes() {
        assert_eq!(
            signature_visual_mode("el-drago", false),
            Some(("spirit-summon".into(), 1_180))
        );
        assert_eq!(
            signature_visual_mode("el-drago", true),
            Some(("spirit-summon".into(), 650))
        );
    }

    #[test]
    fn custom_signature_has_animated_and_reduced_motion_modes() {
        assert_eq!(
            custom_signature_visual_mode(false),
            ("custom-special".into(), 1_800)
        );
        assert_eq!(
            custom_signature_visual_mode(true),
            ("custom-special".into(), 900)
        );
    }

    #[test]
    fn atlas_signature_retains_its_transform_behavior() {
        assert_eq!(
            signature_visual_mode("atlas", false),
            Some(("transforming".into(), 840))
        );
        assert_eq!(
            signature_visual_mode("atlas", true),
            Some(("review".into(), 900))
        );
    }

    #[test]
    fn visual_bounds_clamp_to_all_edges_on_retina_displays() {
        let bounds = Bounds {
            x: 0.0,
            y: 0.0,
            width: 2880.0,
            height: 1800.0,
        };
        let motion = MotionController {
            bounds,
            display_scale: 2.0,
            ..MotionController::default()
        };
        let top_left = motion.clamp_position(
            bounds,
            StoredPoint {
                x: -900.0,
                y: -900.0,
            },
        );
        let bottom_right = motion.clamp_position(
            bounds,
            StoredPoint {
                x: 9_000.0,
                y: 9_000.0,
            },
        );
        assert_eq!(
            top_left,
            StoredPoint {
                x: -126.0,
                y: -256.0
            }
        );
        assert_eq!(
            bottom_right,
            StoredPoint {
                x: 2370.0,
                y: 1128.0
            }
        );

        let (_, max_x, _, max_y) = motion.visual_origin_limits(bounds);
        let center = StoredPoint {
            x: (top_left.x + max_x) * 0.5,
            y: (top_left.y + max_y) * 0.5,
        };
        for position in [
            top_left,
            bottom_right,
            StoredPoint {
                x: top_left.x,
                y: center.y,
            },
            StoredPoint {
                x: max_x,
                y: center.y,
            },
            StoredPoint {
                x: center.x,
                y: top_left.y,
            },
            StoredPoint {
                x: center.x,
                y: max_y,
            },
        ] {
            let visual = pet_visual_bounds(position, "robot", 2.0);
            assert!(visual.x >= bounds.x);
            assert!(visual.y >= bounds.y);
            assert!(visual.x + visual.width <= bounds.x + bounds.width);
            assert!(visual.y + visual.height <= bounds.y + bounds.height);
        }

        let mut moved_between_scales = MotionController {
            bounds,
            display_scale: 1.0,
            position: StoredPoint {
                x: 9_000.0,
                y: 9_000.0,
            },
            ..MotionController::default()
        };
        moved_between_scales.refresh_display_scale(2.0);
        assert_eq!(moved_between_scales.position, bottom_right);
    }

    #[test]
    fn manual_motion_accelerates_in_a_curved_path() {
        let mut motion = MotionController {
            initialized: true,
            unlocked: true,
            bounds: Bounds {
                x: 0.0,
                y: 0.0,
                width: 2000.0,
                height: 1200.0,
            },
            position: StoredPoint { x: 300.0, y: 300.0 },
            ..MotionController::default()
        };
        motion.keys.insert("d".into());
        motion.last_tick = Instant::now() - Duration::from_millis(45);
        assert!(motion.tick());
        assert!(motion.velocity.0 > 0.0);
        assert_ne!(motion.velocity.1, 0.0);
        assert!(motion.position.x > 300.0);
    }

    #[test]
    fn stationary_motion_never_ticks_even_with_manual_input() {
        let mut motion = MotionController {
            initialized: true,
            unlocked: true,
            paused: true,
            velocity: (120.0, 0.0),
            ..MotionController::default()
        };
        motion.keys.insert("d".into());
        assert!(!motion.tick());
    }

    #[test]
    fn el_drago_stalls_after_five_boundary_impacts_and_manual_resume_clears_it() {
        let bounds = Bounds {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let mut motion = MotionController {
            initialized: true,
            boundary_brakes: true,
            bounds,
            ..MotionController::default()
        };
        let right_edge = motion.visual_origin_limits(bounds).1;
        motion.position = StoredPoint {
            x: right_edge,
            y: 120.0,
        };
        for hit in 1..=EL_DRAGO_BOUNDARY_HIT_LIMIT {
            motion.position.x = right_edge;
            motion.velocity = (420.0, 0.0);
            motion.last_tick = Instant::now() - Duration::from_millis(45);
            motion.last_boundary_hit = Some(Instant::now() - Duration::from_millis(500));
            assert!(motion.tick());
            assert_eq!(motion.boundary_hit_count, hit);
            assert_eq!(motion.boundary_stalled, hit == EL_DRAGO_BOUNDARY_HIT_LIMIT);
        }
        assert_eq!(motion.phase, MotionPhase::Idle);
        assert_eq!(motion.velocity, (0.0, 0.0));
        assert!(!motion.tick());

        motion.clear_boundary_brake();
        motion.keys.insert("a".into());
        motion.unlocked = true;
        motion.last_tick = Instant::now() - Duration::from_millis(45);
        assert!(motion.tick());
        assert!(!motion.boundary_stalled);
        assert!(motion.velocity.0 < 0.0);
    }

    #[test]
    fn el_drago_boundary_impacts_accumulate_and_an_interior_position_recovers_motion() {
        let bounds = Bounds {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let mut motion = MotionController {
            initialized: true,
            boundary_brakes: true,
            bounds,
            ..MotionController::default()
        };
        let right_edge = motion.visual_origin_limits(bounds).1;
        motion.position = StoredPoint {
            x: right_edge,
            y: 120.0,
        };
        for hit in 1..=EL_DRAGO_BOUNDARY_HIT_LIMIT {
            motion.last_boundary_hit = Some(Instant::now() - Duration::from_millis(500));
            motion.note_boundary_impact(true, false, Instant::now());
            assert_eq!(motion.boundary_hit_count, hit);
        }
        assert!(motion.boundary_stalled);
        assert!(motion.manual_key_moves_away_from_boundary("a"));

        motion.position = StoredPoint { x: 180.0, y: 120.0 };
        assert!(motion.is_clear_of_boundary(motion.position));
        motion.clear_boundary_brake();
        assert!(!motion.boundary_stalled);
        assert_eq!(motion.boundary_hit_count, 0);
    }

    #[test]
    fn boundary_brake_is_disabled_for_every_other_bitling() {
        let bounds = Bounds {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let mut motion = MotionController {
            initialized: true,
            bounds,
            ..MotionController::default()
        };
        let right_edge = motion.visual_origin_limits(bounds).1;
        motion.position = StoredPoint {
            x: right_edge,
            y: 120.0,
        };
        for _ in 0..EL_DRAGO_BOUNDARY_HIT_LIMIT + 2 {
            motion.position.x = right_edge;
            motion.velocity = (420.0, 0.0);
            motion.last_tick = Instant::now() - Duration::from_millis(45);
            assert!(motion.tick());
        }
        assert_eq!(motion.boundary_hit_count, 0);
        assert!(!motion.boundary_stalled);
    }

    #[test]
    fn truck_travel_has_a_destination_and_stays_clamped() {
        let mut motion = MotionController {
            initialized: true,
            form: "truck".into(),
            bounds: Bounds {
                x: 0.0,
                y: 0.0,
                width: 800.0,
                height: 600.0,
            },
            travel_bounds: Some(Bounds {
                x: 0.0,
                y: 0.0,
                width: 800.0,
                height: 600.0,
            }),
            travel_target: Some(StoredPoint {
                x: 10000.0,
                y: 10000.0,
            }),
            ..MotionController::default()
        };
        motion.last_tick = Instant::now() - Duration::from_millis(45);
        motion.tick();
        assert!(motion.position.x <= 470.0);
        assert!(motion.position.y <= 250.0);
    }

    #[test]
    fn idle_motion_is_not_dirty_and_arrival_emits_once() {
        let mut idle = MotionController {
            initialized: true,
            ..MotionController::default()
        };
        assert!(!idle.tick());

        idle.position = StoredPoint { x: 100.0, y: 100.0 };
        idle.travel_target = Some(StoredPoint { x: 102.0, y: 101.0 });
        idle.travel_bounds = Some(idle.bounds);
        idle.phase = MotionPhase::Roaming;
        assert!(idle.tick());
        assert_eq!(idle.velocity, (0.0, 0.0));
        assert_eq!(idle.phase, MotionPhase::Idle);
        assert!(idle.travel_target.is_none());
        assert!(!idle.tick());
    }

    #[test]
    fn display_topology_distinguishes_shared_edges_from_gaps() {
        let primary = Bounds {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        };
        let touching = Bounds {
            x: 1440.0,
            y: 120.0,
            width: 1200.0,
            height: 800.0,
        };
        let disjoint = Bounds {
            x: 1700.0,
            y: 1050.0,
            width: 1200.0,
            height: 800.0,
        };
        let corner_only = Bounds {
            x: 1440.0,
            y: 900.0,
            width: 1200.0,
            height: 800.0,
        };
        assert!(bounds_touch_or_overlap(primary, touching));
        assert!(!bounds_touch_or_overlap(primary, disjoint));
        assert!(!bounds_touch_or_overlap(primary, corner_only));
    }

    #[test]
    fn autonomy_delay_matches_each_energy_profile() {
        let mut autonomy = AutonomyController::default();
        for (profile, minimum_ms, maximum_ms) in [
            (bitlings::ActivityProfile::HighlyActive, 2_500, 5_500),
            (bitlings::ActivityProfile::PlayfulPolite, 8_000, 15_000),
            (bitlings::ActivityProfile::CalmProductivity, 60_000, 90_000),
        ] {
            let before = Instant::now();
            autonomy.schedule_next(profile);
            let delay = autonomy.next_action.duration_since(before).as_millis();
            assert!(delay >= minimum_ms);
            assert!(delay <= maximum_ms + 10);
        }
    }

    #[test]
    fn chat_docks_right_when_space_is_available() {
        let bounds = Bounds {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        };
        let (pet, chat) = calculate_chat_dock(
            bounds,
            StoredPoint { x: 300.0, y: 400.0 },
            ChatDockSide::Right,
            "robot",
            1.0,
            true,
        );
        assert_eq!(pet.x, 300.0);
        assert_eq!(chat.side, ChatDockSide::Right);
        assert_eq!(chat.x, 571.0);
        assert!(chat.x >= chat.pet_bounds.x + chat.pet_bounds.width + CHAT_GAP);
        assert_eq!(chat.height, CHAT_HEIGHT);
    }

    #[test]
    fn chat_switches_left_without_covering_pet_near_right_edge() {
        let bounds = Bounds {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        };
        let (_pet, chat) = calculate_chat_dock(
            bounds,
            StoredPoint {
                x: 1080.0,
                y: 400.0,
            },
            ChatDockSide::Right,
            "robot",
            1.0,
            true,
        );
        assert_eq!(chat.side, ChatDockSide::Left);
        assert!(chat.x + CHAT_WIDTH + CHAT_GAP <= chat.pet_bounds.x);
        assert!(chat.x >= bounds.x);
    }

    #[test]
    fn left_dock_hysteresis_waits_for_clear_right_margin() {
        let bounds = Bounds {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        };
        let (_, near_edge) = calculate_chat_dock(
            bounds,
            StoredPoint { x: 820.0, y: 400.0 },
            ChatDockSide::Left,
            "robot",
            1.0,
            true,
        );
        let (_, clear) = calculate_chat_dock(
            bounds,
            StoredPoint { x: 740.0, y: 400.0 },
            ChatDockSide::Left,
            "robot",
            1.0,
            true,
        );
        assert_eq!(near_edge.side, ChatDockSide::Left);
        assert_eq!(clear.side, ChatDockSide::Right);
    }

    #[test]
    fn chat_height_tracks_the_committed_form_and_scaled_visual_bounds() {
        let bounds = Bounds {
            x: 0.0,
            y: 0.0,
            width: 3000.0,
            height: 1800.0,
        };
        let (_, robot) = calculate_chat_dock(
            bounds,
            StoredPoint { x: 400.0, y: 400.0 },
            ChatDockSide::Right,
            "robot",
            2.0,
            true,
        );
        let (_, truck) = calculate_chat_dock(
            bounds,
            StoredPoint { x: 400.0, y: 400.0 },
            ChatDockSide::Right,
            "truck",
            2.0,
            true,
        );
        assert_eq!(robot.height, CHAT_HEIGHT * 2.0);
        assert_eq!(truck.height, CHAT_HEIGHT * 2.0);
        assert_eq!(robot.width, CHAT_WIDTH * 2.0);
        assert!(robot.x >= robot.pet_bounds.x + robot.pet_bounds.width + CHAT_GAP * 2.0);
    }

    #[test]
    fn foreground_monitor_changes_are_debounced() {
        let mut state = ForegroundState::default();
        assert!(!state.observe("display-two"));
        assert!(state.observe("display-two"));
        assert!(!state.observe("display-one"));
        assert!(state.observe("display-one"));
    }
}
