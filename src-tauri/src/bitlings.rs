use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use image::{imageops::FilterType, GenericImageView, ImageFormat};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const RUNTIME_VERSION: &str = "1.0.0";
const SETTINGS_FILE: &str = "runtime-v1.json";
const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 40_000_000;
const MAX_LONG_EDGE: u32 = 2048;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ActivityProfile {
    PlayfulPolite,
    #[default]
    HighlyActive,
    CalmProductivity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetSet {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spritesheet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vehicle_atlas: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_atlas: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub procedural_svg: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hitbox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Movement {
    pub style: String,
    pub speed: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationDefinition {
    pub row: u8,
    pub frames: u8,
    pub frame_ms: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Personality {
    pub traits: Vec<String>,
    pub greeting: String,
    pub palette: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureAction {
    pub kind: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_minutes: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnchorPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EyeAnchors {
    pub left: AnchorPoint,
    pub right: AnchorPoint,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BitlingManifestV1 {
    pub manifest_version: u8,
    pub id: String,
    pub name: String,
    pub role: String,
    pub origin: String,
    pub renderer: String,
    pub assets: AssetSet,
    pub hitbox: Hitbox,
    pub movement: Movement,
    pub animations: HashMap<String, AnimationDefinition>,
    pub personality: Personality,
    pub signature_action: SignatureAction,
    pub accessibility_text: String,
    pub created_at: String,
    pub updated_at: String,
    pub source_mode: String,
    pub runtime_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sprite_version_number: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eye_anchors: Option<EyeAnchors>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BitlingDefinition {
    pub manifest: BitlingManifestV1,
    pub nickname: String,
    pub installed: bool,
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistrySnapshot {
    pub bundled: Vec<BitlingDefinition>,
    pub user: Vec<BitlingDefinition>,
    pub selected_id: String,
    pub active_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerSnapshot {
    pub id: String,
    pub bitling_id: String,
    pub label: String,
    pub duration_seconds: u64,
    pub remaining_seconds: u64,
    pub running: bool,
    pub completed: bool,
    pub started_at: Option<String>,
    #[serde(default)]
    started_unix: Option<u64>,
}

impl TimerSnapshot {
    fn refresh(&mut self) {
        let Some(started) = self.started_unix else {
            return;
        };
        let elapsed = unix_seconds().saturating_sub(started);
        self.remaining_seconds = self.duration_seconds.saturating_sub(elapsed);
        self.completed = self.remaining_seconds == 0;
        self.running = !self.completed;
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSnapshot {
    pub selected_id: String,
    pub active_id: Option<String>,
    pub activity_profile: ActivityProfile,
    pub sound_enabled: bool,
    pub quiet_mode: bool,
    pub reduced_motion: bool,
    pub movement_paused: bool,
    pub follow_foreground_display: bool,
    pub current_display: String,
    pub last_local_status: String,
    pub timer: Option<TimerSnapshot>,
    pub switch_in_progress: bool,
}

#[derive(Debug, Clone)]
pub struct AutonomyConfig {
    pub active_id: Option<String>,
    pub activity_profile: ActivityProfile,
    pub reduced_motion: bool,
    pub movement_paused: bool,
    pub timer_running: bool,
    pub switch_in_progress: bool,
    pub movement_speed: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchTicket {
    pub id: String,
    pub from_id: Option<String>,
    pub to_id: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BitlingDraft {
    pub name: String,
    pub nickname: String,
    pub role: String,
    #[serde(default)]
    pub personality: Vec<String>,
    #[serde(default)]
    pub palette: Vec<String>,
    pub size: f32,
    pub movement: String,
    pub speed: f32,
    pub greeting: String,
    pub sound: bool,
    pub reduced_motion_behavior: String,
    pub activity_profile: ActivityProfile,
    pub signature_kind: String,
    pub signature_label: String,
    pub source_mode: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub sanitized_image: Option<String>,
    #[serde(default)]
    pub eye_anchors: Option<EyeAnchors>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimePreferences {
    pub sound_enabled: Option<bool>,
    pub quiet_mode: Option<bool>,
    pub reduced_motion: Option<bool>,
    pub follow_foreground_display: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedRuntime {
    selected_id: String,
    active_id: Option<String>,
    #[serde(default)]
    nicknames: HashMap<String, String>,
    #[serde(default)]
    activity_profile: ActivityProfile,
    #[serde(default = "default_true")]
    sound_enabled: bool,
    #[serde(default)]
    quiet_mode: bool,
    #[serde(default)]
    reduced_motion: bool,
    #[serde(default)]
    movement_paused: bool,
    #[serde(default = "default_true")]
    follow_foreground_display: bool,
    #[serde(default)]
    timer: Option<TimerSnapshot>,
    #[serde(default = "default_status")]
    last_local_status: String,
}

fn default_true() -> bool {
    true
}
fn default_status() -> String {
    "Atlas is active".into()
}

impl Default for PersistedRuntime {
    fn default() -> Self {
        Self {
            selected_id: "atlas".into(),
            active_id: Some("atlas".into()),
            nicknames: HashMap::new(),
            activity_profile: ActivityProfile::HighlyActive,
            sound_enabled: true,
            quiet_mode: false,
            reduced_motion: false,
            movement_paused: false,
            follow_foreground_display: true,
            timer: None,
            last_local_status: default_status(),
        }
    }
}

pub struct BitlingRuntime {
    root: PathBuf,
    persisted: PersistedRuntime,
    bundled: Vec<BitlingDefinition>,
    user: Vec<BitlingDefinition>,
    switch_in_progress: bool,
}

impl BitlingRuntime {
    pub fn load(root: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(root.join("bitlings")).map_err(|error| error.to_string())?;
        fs::create_dir_all(root.join(".staging")).map_err(|error| error.to_string())?;
        let persisted = fs::read(root.join(SETTINGS_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut runtime = Self {
            root,
            persisted,
            bundled: bundled_definitions(),
            user: Vec::new(),
            switch_in_progress: false,
        };
        runtime.reload_user_packs();
        if !runtime.has_id(&runtime.persisted.selected_id) {
            runtime.persisted.selected_id = "atlas".into();
        }
        if runtime
            .persisted
            .active_id
            .as_deref()
            .is_some_and(|id| !runtime.has_id(id))
        {
            runtime.persisted.active_id = Some("atlas".into());
        }
        runtime.apply_nicknames();
        runtime.persist()?;
        Ok(runtime)
    }

    pub fn registry_snapshot(&self) -> RegistrySnapshot {
        let mut user = self.user.clone();
        for entry in &mut user {
            let pack = self.root.join("bitlings").join(&entry.manifest.id);
            absolutize_asset(&pack, &mut entry.manifest.assets.spritesheet);
            absolutize_asset(&pack, &mut entry.manifest.assets.vehicle_atlas);
            absolutize_asset(&pack, &mut entry.manifest.assets.signature_atlas);
            absolutize_asset(&pack, &mut entry.manifest.assets.portrait);
            absolutize_asset(&pack, &mut entry.manifest.assets.procedural_svg);
        }
        RegistrySnapshot {
            bundled: self.bundled.clone(),
            user,
            selected_id: self.persisted.selected_id.clone(),
            active_id: self.persisted.active_id.clone(),
        }
    }

    pub fn runtime_snapshot(&mut self, current_display: String) -> RuntimeSnapshot {
        if let Some(timer) = self.persisted.timer.as_mut() {
            timer.refresh();
            if timer.completed && !self.persisted.last_local_status.contains("complete") {
                self.persisted.last_local_status = format!("{} complete", timer.label);
                let _ = self.persist();
            }
        }
        RuntimeSnapshot {
            selected_id: self.persisted.selected_id.clone(),
            active_id: self.persisted.active_id.clone(),
            activity_profile: self.persisted.activity_profile,
            sound_enabled: self.persisted.sound_enabled,
            quiet_mode: self.persisted.quiet_mode,
            reduced_motion: self.persisted.reduced_motion,
            movement_paused: self.persisted.movement_paused,
            follow_foreground_display: self.persisted.follow_foreground_display,
            current_display,
            last_local_status: self.persisted.last_local_status.clone(),
            timer: self.persisted.timer.clone(),
            switch_in_progress: self.switch_in_progress,
        }
    }

    pub fn autonomy_config(&self) -> AutonomyConfig {
        let definition = self.persisted.active_id.as_deref().and_then(|id| {
            self.bundled
                .iter()
                .chain(self.user.iter())
                .find(|entry| entry.manifest.id == id && entry.valid)
        });
        AutonomyConfig {
            active_id: self.persisted.active_id.clone(),
            activity_profile: self.persisted.activity_profile,
            reduced_motion: self.persisted.reduced_motion,
            movement_paused: self.persisted.movement_paused,
            timer_running: self
                .persisted
                .timer
                .as_ref()
                .is_some_and(|timer| timer.running && !timer.completed),
            switch_in_progress: self.switch_in_progress,
            movement_speed: definition
                .map(|entry| entry.manifest.movement.speed)
                .unwrap_or(360.0),
        }
    }

    pub fn active_definition(&self) -> Option<BitlingDefinition> {
        let active = self.persisted.active_id.as_deref()?;
        self.bundled
            .iter()
            .chain(self.user.iter())
            .find(|entry| entry.manifest.id == active && entry.valid)
            .cloned()
    }

    pub fn select(&mut self, id: &str) -> Result<(), String> {
        self.require_valid(id)?;
        self.persisted.selected_id = id.into();
        self.persisted.last_local_status = format!("{} selected", self.display_name(id));
        self.persist()
    }

    pub fn launch_selected(&mut self) -> Result<SwitchTicket, String> {
        let id = self.persisted.selected_id.clone();
        self.switch_to(&id)
    }

    pub fn deactivate(&mut self) -> Result<(), String> {
        self.persisted.active_id = None;
        self.persisted.movement_paused = false;
        self.persisted.last_local_status = "Companion deactivated".into();
        self.persist()
    }

    pub fn switch_to(&mut self, id: &str) -> Result<SwitchTicket, String> {
        self.require_valid(id)?;
        let previous = self.persisted.active_id.clone();
        let previous_selected = self.persisted.selected_id.clone();
        self.switch_in_progress = true;
        let mut ticket = SwitchTicket {
            id: unique_id("switch"),
            from_id: previous.clone(),
            to_id: id.into(),
            status: "validated".into(),
            created_at: iso_now(),
        };
        ticket.status = "preloaded".into();
        self.persisted.selected_id = id.into();
        self.persisted.active_id = Some(id.into());
        self.persisted.movement_paused = false;
        self.persisted.last_local_status = format!("{} is active", self.display_name(id));
        if let Err(error) = self.persist() {
            self.persisted.selected_id = previous_selected;
            self.persisted.active_id = previous;
            self.switch_in_progress = false;
            ticket.status = "rolled-back".into();
            return Err(format!("Switch rolled back: {error}"));
        }
        ticket.status = "committed".into();
        self.switch_in_progress = false;
        Ok(ticket)
    }

    pub fn set_activity_profile(&mut self, profile: ActivityProfile) -> Result<(), String> {
        self.persisted.activity_profile = profile;
        self.persisted.last_local_status = "Energy mode updated".into();
        self.persist()
    }

    pub fn update_preferences(&mut self, preferences: RuntimePreferences) -> Result<(), String> {
        if let Some(value) = preferences.sound_enabled {
            self.persisted.sound_enabled = value;
        }
        if let Some(value) = preferences.quiet_mode {
            self.persisted.quiet_mode = value;
        }
        if let Some(value) = preferences.reduced_motion {
            self.persisted.reduced_motion = value;
        }
        if let Some(value) = preferences.follow_foreground_display {
            self.persisted.follow_foreground_display = value;
        }
        self.persisted.last_local_status = "Settings saved locally".into();
        self.persist()
    }

    pub fn set_movement_paused(&mut self, paused: bool) -> Result<(), String> {
        self.persisted.movement_paused = paused;
        self.persisted.last_local_status = if paused {
            "Movement paused"
        } else {
            "Movement resumed"
        }
        .into();
        self.persist()
    }

    pub fn update_nickname(&mut self, id: &str, nickname: String) -> Result<(), String> {
        self.require_valid(id)?;
        let clean = clean_text(&nickname, 32);
        if clean.is_empty() {
            return Err("Nickname cannot be empty".into());
        }
        self.persisted.nicknames.insert(id.into(), clean);
        self.apply_nicknames();
        self.persist()
    }

    pub fn start_timer(&mut self, minutes: u32, label: String) -> Result<TimerSnapshot, String> {
        let duration = minutes.clamp(1, 180) as u64 * 60;
        let timer = TimerSnapshot {
            id: unique_id("timer"),
            bitling_id: self
                .persisted
                .active_id
                .clone()
                .unwrap_or_else(|| self.persisted.selected_id.clone()),
            label: clean_text(&label, 64),
            duration_seconds: duration,
            remaining_seconds: duration,
            running: true,
            completed: false,
            started_at: Some(iso_now()),
            started_unix: Some(unix_seconds()),
        };
        self.persisted.timer = Some(timer.clone());
        self.persisted.last_local_status = format!("{} started", timer.label);
        self.persist()?;
        Ok(timer)
    }

    pub fn clear_timer(&mut self) -> Result<(), String> {
        self.persisted.timer = None;
        self.persisted.last_local_status = "Timer cleared".into();
        self.persist()
    }

    pub fn signature(&mut self, minutes: Option<u32>) -> Result<String, String> {
        let active = self
            .persisted
            .active_id
            .clone()
            .unwrap_or_else(|| self.persisted.selected_id.clone());
        let active_definition = self.definition(&active).cloned();
        let message = match active.as_str() {
            "atlas" => "Atlas transformation ready".to_string(),
            "miso" => {
                let minutes = minutes.unwrap_or(25).clamp(1, 180);
                self.start_timer(minutes, "Miso focus session".into())?;
                format!("Miso curled up for {minutes} minutes")
            }
            "byte" => "Byte opened the local finder".to_string(),
            "orbit" => "Orbit refreshed provider and runtime status".to_string(),
            "ember" => "Ember sparked a local creative prompt".to_string(),
            _ if active_definition
                .as_ref()
                .is_some_and(|entry| entry.manifest.signature_action.kind == "custom") =>
            {
                let definition = active_definition
                    .as_ref()
                    .expect("custom action definition");
                format!(
                    "{} used {}",
                    definition.nickname, definition.manifest.signature_action.label
                )
            }
            _ => format!(
                "{} performed its signature action",
                self.display_name(&active)
            ),
        };
        self.persisted.last_local_status = message.clone();
        self.persist()?;
        Ok(message)
    }

    pub fn install(&mut self, draft: BitlingDraft) -> Result<BitlingDefinition, String> {
        validate_draft(&draft)?;
        let stem = slugify(&draft.name);
        let id = self.unique_user_id(&stem);
        let ticket = unique_id("install");
        let stage = self.root.join(".staging").join(format!("{id}-{ticket}"));
        fs::create_dir_all(&stage).map_err(|error| error.to_string())?;
        let result = self.install_into(&stage, &id, &draft);
        if let Err(error) = result {
            let _ = fs::remove_dir_all(&stage);
            return Err(error);
        }
        let destination = self.root.join("bitlings").join(&id);
        fs::rename(&stage, &destination).map_err(|error| {
            let _ = fs::remove_dir_all(&stage);
            format!("Atomic installation failed: {error}")
        })?;
        self.reload_user_packs();
        self.persisted.selected_id = id.clone();
        let nickname = clean_text(&draft.nickname, 32);
        if !nickname.is_empty() {
            self.persisted.nicknames.insert(id.clone(), nickname);
        }
        self.apply_nicknames();
        if draft.sound {
            self.persisted.sound_enabled = true;
        }
        self.persisted.activity_profile = draft.activity_profile;
        self.persisted.last_local_status = format!("{} installed", draft.name);
        self.persist()?;
        self.definition(&id)
            .cloned()
            .ok_or_else(|| "Installed Bitling could not be loaded".into())
    }

    pub fn duplicate(&mut self, id: &str) -> Result<BitlingDefinition, String> {
        let source = self.root.join("bitlings").join(id);
        if !source.is_dir() {
            return Err("Only My Bitlings can be duplicated".into());
        }
        let definition = self
            .definition(id)
            .cloned()
            .ok_or_else(|| "Bitling not found".to_string())?;
        let new_id = self.unique_user_id(&format!("{}-copy", id));
        let stage = self
            .root
            .join(".staging")
            .join(format!("{}-{}", new_id, unique_id("copy")));
        copy_pack(&source, &stage)?;
        let manifest_path = stage.join("manifest.json");
        let mut manifest: BitlingManifestV1 =
            serde_json::from_slice(&fs::read(&manifest_path).map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?;
        manifest.id = new_id.clone();
        manifest.name = format!("{} Copy", definition.manifest.name);
        manifest.updated_at = iso_now();
        atomic_json(&manifest_path, &manifest)?;
        let destination = self.root.join("bitlings").join(&new_id);
        fs::rename(&stage, &destination).map_err(|error| error.to_string())?;
        self.reload_user_packs();
        self.persisted.selected_id = new_id.clone();
        self.persist()?;
        self.definition(&new_id)
            .cloned()
            .ok_or_else(|| "Duplicate could not be loaded".into())
    }

    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        if !valid_id(id) {
            return Err("Invalid Bitling id".into());
        }
        if self.persisted.active_id.as_deref() == Some(id) {
            return Err("Deactivate this Bitling before deleting it".into());
        }
        if self.bundled.iter().any(|entry| entry.manifest.id == id) {
            return Err("Starter Bitlings cannot be deleted".into());
        }
        let path = self.root.join("bitlings").join(id);
        let canonical_root = self
            .root
            .join("bitlings")
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let metadata = path
            .symlink_metadata()
            .map_err(|_| "Bitling not found".to_string())?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err("Unsafe Bitling path rejected".into());
        }
        let canonical = path
            .canonicalize()
            .map_err(|_| "Bitling not found".to_string())?;
        if canonical.parent() != Some(canonical_root.as_path()) {
            return Err("Unsafe Bitling path rejected".into());
        }
        fs::remove_dir_all(canonical).map_err(|error| error.to_string())?;
        self.persisted.nicknames.remove(id);
        if self.persisted.selected_id == id {
            self.persisted.selected_id = "atlas".into();
        }
        self.reload_user_packs();
        self.persisted.last_local_status = "Bitling deleted".into();
        self.persist()
    }

    fn install_into(&self, stage: &Path, id: &str, draft: &BitlingDraft) -> Result<(), String> {
        let (renderer, assets) = if let Some(data_url) = draft.sanitized_image.as_deref() {
            let bytes = decode_data_url(data_url)?;
            let png = sanitize_image(&bytes)?;
            fs::write(stage.join("portrait.png"), png).map_err(|error| error.to_string())?;
            (
                "image-cutout-v1",
                AssetSet {
                    spritesheet: None,
                    vehicle_atlas: None,
                    signature_atlas: None,
                    portrait: Some("portrait.png".into()),
                    procedural_svg: None,
                },
            )
        } else {
            let palette = validated_palette(&draft.palette);
            fs::write(stage.join("companion.svg"), procedural_svg(&palette))
                .map_err(|error| error.to_string())?;
            (
                "procedural-svg-v1",
                AssetSet {
                    spritesheet: None,
                    vehicle_atlas: None,
                    signature_atlas: None,
                    portrait: None,
                    procedural_svg: Some("companion.svg".into()),
                },
            )
        };
        let timestamp = iso_now();
        let manifest = BitlingManifestV1 {
            manifest_version: 1,
            id: id.into(),
            name: clean_text(&draft.name, 48),
            role: clean_text(&draft.role, 72),
            origin: "user".into(),
            renderer: renderer.into(),
            assets,
            hitbox: Hitbox {
                x: 63.0,
                y: 128.0,
                width: 192.0,
                height: 208.0,
            },
            movement: Movement {
                style: clean_text(&draft.movement, 24),
                speed: draft.speed.clamp(120.0, 620.0),
                scale: draft.size.clamp(0.72, 1.25),
            },
            animations: procedural_animations(),
            personality: Personality {
                traits: draft
                    .personality
                    .iter()
                    .take(6)
                    .map(|value| clean_text(value, 24))
                    .collect(),
                greeting: clean_text(&draft.greeting, 180),
                palette: validated_palette(&draft.palette),
            },
            signature_action: SignatureAction {
                kind: draft.signature_kind.clone(),
                label: clean_text(&draft.signature_label, 48),
                default_minutes: if draft.signature_kind == "timer" {
                    Some(25)
                } else {
                    None
                },
            },
            accessibility_text: format!(
                "{} — {}",
                clean_text(&draft.name, 48),
                clean_text(&draft.role, 72)
            ),
            created_at: timestamp.clone(),
            updated_at: timestamp,
            source_mode: draft.source_mode.clone(),
            runtime_version: RUNTIME_VERSION.into(),
            sprite_version_number: None,
            eye_anchors: draft.eye_anchors.clone(),
        };
        atomic_json(&stage.join("manifest.json"), &manifest)?;
        validate_pack(stage, &manifest)
    }

    fn persist(&self) -> Result<(), String> {
        atomic_json(&self.root.join(SETTINGS_FILE), &self.persisted)
    }
    fn has_id(&self, id: &str) -> bool {
        self.definition(id).is_some()
    }
    fn require_valid(&self, id: &str) -> Result<(), String> {
        match self.definition(id) {
            Some(entry) if entry.valid => Ok(()),
            Some(entry) => Err(entry
                .issue
                .clone()
                .unwrap_or_else(|| "Bitling pack is invalid".into())),
            None => Err("Bitling not found".into()),
        }
    }
    fn definition(&self, id: &str) -> Option<&BitlingDefinition> {
        self.bundled
            .iter()
            .chain(self.user.iter())
            .find(|entry| entry.manifest.id == id)
    }
    fn display_name(&self, id: &str) -> String {
        self.definition(id)
            .map(|entry| entry.nickname.clone())
            .unwrap_or_else(|| id.into())
    }
    fn unique_user_id(&self, stem: &str) -> String {
        let mut id = stem.to_string();
        let mut suffix = 2;
        while self.has_id(&id) || self.root.join("bitlings").join(&id).exists() {
            id = format!("{stem}-{suffix}");
            suffix += 1;
        }
        id
    }
    fn apply_nicknames(&mut self) {
        for entry in self.bundled.iter_mut().chain(self.user.iter_mut()) {
            entry.nickname = self
                .persisted
                .nicknames
                .get(&entry.manifest.id)
                .cloned()
                .unwrap_or_else(|| entry.manifest.name.clone());
        }
    }
    fn reload_user_packs(&mut self) {
        self.user.clear();
        let root = self.root.join("bitlings");
        let Ok(entries) = fs::read_dir(&root) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let id = entry.file_name().to_string_lossy().to_string();
            if !path.is_dir()
                || path
                    .symlink_metadata()
                    .ok()
                    .is_some_and(|metadata| metadata.file_type().is_symlink())
            {
                continue;
            }
            let loaded = fs::read(path.join("manifest.json"))
                .map_err(|error| error.to_string())
                .and_then(|bytes| {
                    serde_json::from_slice::<BitlingManifestV1>(&bytes)
                        .map_err(|error| error.to_string())
                })
                .and_then(|manifest| {
                    validate_pack(&path, &manifest)?;
                    Ok(manifest)
                });
            match loaded {
                Ok(manifest) => self.user.push(BitlingDefinition {
                    nickname: manifest.name.clone(),
                    manifest,
                    installed: true,
                    valid: true,
                    issue: None,
                }),
                Err(issue) => self.user.push(BitlingDefinition {
                    manifest: invalid_manifest(&id),
                    nickname: id.clone(),
                    installed: true,
                    valid: false,
                    issue: Some(issue),
                }),
            }
        }
        self.user
            .sort_by(|left, right| left.manifest.name.cmp(&right.manifest.name));
        self.apply_nicknames();
    }
}

fn absolutize_asset(root: &Path, asset: &mut Option<String>) {
    if let Some(relative) = asset
        .as_ref()
        .filter(|value| !Path::new(value).is_absolute())
    {
        *asset = Some(root.join(relative).to_string_lossy().to_string());
    }
}

fn validate_draft(draft: &BitlingDraft) -> Result<(), String> {
    if clean_text(&draft.name, 48).is_empty() {
        return Err("Give your Bitling a name".into());
    }
    if !matches!(
        draft.source_mode.as_str(),
        "prompt" | "pictures" | "prompt-pictures"
    ) {
        return Err("Unsupported creator source mode".into());
    }
    if !matches!(
        draft.signature_kind.as_str(),
        "timer" | "status" | "prompt" | "launcher" | "animation" | "custom"
    ) {
        return Err("Unsupported custom action".into());
    }
    if draft.prompt.chars().count() > 800 {
        return Err("Creator prompt exceeds 800 characters".into());
    }
    if clean_text(&draft.reduced_motion_behavior, 180).is_empty() {
        return Err("Describe the Reduced Motion behavior".into());
    }
    if matches!(draft.source_mode.as_str(), "pictures" | "prompt-pictures")
        && draft.sanitized_image.is_none()
    {
        return Err("Add and prepare at least one picture".into());
    }
    Ok(())
}

fn validate_pack(root: &Path, manifest: &BitlingManifestV1) -> Result<(), String> {
    if manifest.manifest_version != 1 {
        return Err("Unsupported manifest version".into());
    }
    if !valid_id(&manifest.id) {
        return Err("Invalid Bitling id".into());
    }
    if !matches!(
        manifest.renderer.as_str(),
        "sprite-v2" | "procedural-svg-v1" | "image-cutout-v1"
    ) {
        return Err("Unsupported renderer".into());
    }
    if let Some(anchors) = manifest.eye_anchors.as_ref() {
        for point in [&anchors.left, &anchors.right] {
            if !point.x.is_finite()
                || !point.y.is_finite()
                || !(0.0..=1.0).contains(&point.x)
                || !(0.0..=1.0).contains(&point.y)
            {
                return Err("Eye anchors must use normalized coordinates between 0 and 1".into());
            }
        }
        if anchors.left.x >= anchors.right.x {
            return Err("Left eye anchor must be left of the right eye anchor".into());
        }
    }
    if !matches!(
        manifest.signature_action.kind.as_str(),
        "timer" | "status" | "prompt" | "launcher" | "animation" | "custom"
    ) {
        return Err("Unsupported signature action".into());
    }
    let canonical_root = root.canonicalize().map_err(|error| error.to_string())?;
    for relative in [
        &manifest.assets.spritesheet,
        &manifest.assets.vehicle_atlas,
        &manifest.assets.signature_atlas,
        &manifest.assets.portrait,
        &manifest.assets.procedural_svg,
    ]
    .into_iter()
    .flatten()
    {
        if Path::new(relative).is_absolute() || relative.contains("..") {
            return Err("Unsafe asset path rejected".into());
        }
        let candidate = root.join(relative);
        let metadata = candidate
            .symlink_metadata()
            .map_err(|_| format!("Missing asset: {relative}"))?;
        if metadata.file_type().is_symlink() {
            return Err("Symlinked assets are not allowed".into());
        }
        let canonical = candidate
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if !canonical.starts_with(&canonical_root) {
            return Err("Asset path escaped its Bitling pack".into());
        }
        if metadata.len() > MAX_IMAGE_BYTES as u64 {
            return Err("Asset exceeds 20 MB".into());
        }
        let extension = candidate
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "svg") {
            return Err("Unsupported asset type".into());
        }
    }
    if manifest.renderer == "sprite-v2" && manifest.sprite_version_number != Some(2) {
        return Err("sprite-v2 requires spriteVersionNumber 2".into());
    }
    Ok(())
}

fn decode_data_url(value: &str) -> Result<Vec<u8>, String> {
    let (header, payload) = value
        .split_once(',')
        .ok_or_else(|| "Malformed prepared image".to_string())?;
    if !matches!(
        header,
        "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/webp;base64"
    ) {
        return Err("Only prepared PNG, JPEG, or WebP images are accepted".into());
    }
    let bytes = BASE64
        .decode(payload)
        .map_err(|_| "Malformed prepared image".to_string())?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("Prepared image exceeds 20 MB".into());
    }
    Ok(bytes)
}

pub(crate) fn sanitize_image(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image =
        image::load_from_memory(bytes).map_err(|_| "Image could not be decoded".to_string())?;
    let (width, height) = image.dimensions();
    if width as u64 * height as u64 > MAX_IMAGE_PIXELS {
        return Err("Image exceeds 40 megapixels".into());
    }
    let long = width.max(height);
    let image = if long > MAX_LONG_EDGE {
        let ratio = MAX_LONG_EDGE as f32 / long as f32;
        image.resize(
            (width as f32 * ratio).round() as u32,
            (height as f32 * ratio).round() as u32,
            FilterType::Lanczos3,
        )
    } else {
        image
    };
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(output.into_inner())
}

fn copy_pack(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let metadata = entry
            .path()
            .symlink_metadata()
            .map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() {
            return Err("Symlinked packs cannot be duplicated".into());
        }
        if metadata.is_dir() {
            copy_pack(&entry.path(), &destination.join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), destination.join(entry.file_name()))
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn bundled_definitions() -> Vec<BitlingDefinition> {
    vec![
        bundled(BundledSpec {
            id: "atlas",
            name: "Atlas",
            role: "Systems guardian",
            traits: &["capable", "protective", "direct"],
            palette: &["#e64b3f", "#172c45", "#67e8f9"],
            greeting: "Atlas online. What are we building?",
            accessibility: "A compact red and navy robotic guardian",
            action: "animation",
            label: "Transform",
            minutes: None,
            vehicle: true,
            signature: false,
        }),
        bundled(BundledSpec {
            id: "miso",
            name: "Miso",
            role: "Focus companion",
            traits: &["gentle", "observant", "steady"],
            palette: &["#f7e3c3", "#e7a56f", "#24a7a0"],
            greeting: "I saved you a quiet place to focus.",
            accessibility: "A compact cream and apricot cat with a centered teal charm",
            action: "timer",
            label: "Start focus curl",
            minutes: Some(25),
            vehicle: false,
            signature: false,
        }),
        bundled(BundledSpec {
            id: "byte",
            name: "Byte",
            role: "Finder fox",
            traits: &["agile", "resourceful", "bright"],
            palette: &["#b95834", "#17324d", "#55d9ee"],
            greeting: "Point me at the thing you lost.",
            accessibility: "A russet fox with navy and cyan finder accents",
            action: "launcher",
            label: "Find something",
            minutes: None,
            vehicle: false,
            signature: false,
        }),
        bundled(BundledSpec {
            id: "orbit",
            name: "Orbit",
            role: "Runtime drone",
            traits: &["precise", "calm", "reliable"],
            palette: &["#e8eceb", "#343b48", "#54dff4"],
            greeting: "All systems visible. Nothing hidden.",
            accessibility: "A pearl and graphite drone with a physically attached cyan status ring",
            action: "status",
            label: "Show status ring",
            minutes: None,
            vehicle: false,
            signature: false,
        }),
        bundled(BundledSpec {
            id: "ember",
            name: "Ember",
            role: "Creative spark",
            traits: &["warm", "curious", "encouraging"],
            palette: &["#d94c3f", "#633f75", "#e7b95b"],
            greeting: "Let us make one small bright thing.",
            accessibility: "An ember red and amethyst dragon with a gold belly and attached tail spark",
            action: "prompt",
            label: "Spark a break",
            minutes: Some(5),
            vehicle: false,
            signature: false,
        }),
        bundled(BundledSpec {
            id: "el-drago",
            name: "El Drago",
            role: "Dragon Emperor bey",
            traits: &["fierce", "focused", "resolute"],
            palette: &["#d8dce0", "#102c55", "#e5263b"],
            greeting: "The Dragon Emperor is listening.",
            accessibility: "A compact silver and violet battle top with a recessed navy face bolt and a flat red dragon crest",
            action: "animation",
            label: "Summon Dragon Emperor",
            minutes: None,
            vehicle: false,
            signature: true,
        }),
    ]
}

struct BundledSpec<'a> {
    id: &'a str,
    name: &'a str,
    role: &'a str,
    traits: &'a [&'a str],
    palette: &'a [&'a str],
    greeting: &'a str,
    accessibility: &'a str,
    action: &'a str,
    label: &'a str,
    minutes: Option<u32>,
    vehicle: bool,
    signature: bool,
}

fn bundled(spec: BundledSpec<'_>) -> BitlingDefinition {
    let BundledSpec {
        id,
        name,
        role,
        traits,
        palette,
        greeting,
        accessibility,
        action,
        label,
        minutes,
        vehicle,
        signature,
    } = spec;
    let timestamp = "2026-07-15T00:00:00Z".to_string();
    let manifest = BitlingManifestV1 {
        manifest_version: 1,
        id: id.into(),
        name: name.into(),
        role: role.into(),
        origin: "bundled".into(),
        renderer: "sprite-v2".into(),
        assets: AssetSet {
            spritesheet: Some(format!("pets/{id}/spritesheet.webp")),
            vehicle_atlas: vehicle.then(|| "pets/atlas/vehicle-atlas.webp".into()),
            signature_atlas: signature.then(|| format!("pets/{id}/signature-atlas.webp")),
            portrait: None,
            procedural_svg: None,
        },
        hitbox: Hitbox {
            x: 63.0,
            y: 128.0,
            width: 192.0,
            height: 208.0,
        },
        movement: Movement {
            style: if id == "orbit" {
                "hover"
            } else if id == "ember" {
                "glide"
            } else {
                "walk"
            }
            .into(),
            speed: if id == "byte" { 430.0 } else { 360.0 },
            scale: 1.0,
        },
        animations: sprite_animations(),
        personality: Personality {
            traits: traits.iter().map(|value| (*value).into()).collect(),
            greeting: greeting.into(),
            palette: palette.iter().map(|value| (*value).into()).collect(),
        },
        signature_action: SignatureAction {
            kind: action.into(),
            label: label.into(),
            default_minutes: minutes,
        },
        accessibility_text: accessibility.into(),
        created_at: timestamp.clone(),
        updated_at: timestamp,
        source_mode: "bundled".into(),
        runtime_version: RUNTIME_VERSION.into(),
        sprite_version_number: Some(2),
        eye_anchors: None,
    };
    BitlingDefinition {
        nickname: name.into(),
        manifest,
        installed: true,
        valid: true,
        issue: None,
    }
}

fn sprite_animations() -> HashMap<String, AnimationDefinition> {
    [
        ("idle", 0, 6, 125),
        ("running-right", 1, 8, 84),
        ("running-left", 2, 8, 84),
        ("waving", 3, 4, 135),
        ("jumping", 4, 5, 105),
        ("failed", 5, 8, 135),
        ("waiting", 6, 6, 145),
        ("running", 7, 6, 105),
        ("review", 8, 6, 125),
        ("look-a", 9, 8, 125),
        ("look-b", 10, 8, 125),
    ]
    .into_iter()
    .map(|(name, row, frames, frame_ms)| {
        (
            name.into(),
            AnimationDefinition {
                row,
                frames,
                frame_ms,
            },
        )
    })
    .collect()
}
fn procedural_animations() -> HashMap<String, AnimationDefinition> {
    [
        ("idle", 0, 6, 140),
        ("running-right", 1, 8, 90),
        ("running-left", 2, 8, 90),
        ("waving", 3, 4, 150),
        ("jumping", 4, 5, 120),
        ("failed", 5, 8, 150),
        ("waiting", 6, 6, 150),
        ("running", 7, 6, 110),
        ("review", 8, 6, 140),
        ("look-a", 9, 8, 140),
        ("look-b", 10, 8, 140),
    ]
    .into_iter()
    .map(|(name, row, frames, frame_ms)| {
        (
            name.into(),
            AnimationDefinition {
                row,
                frames,
                frame_ms,
            },
        )
    })
    .collect()
}
fn invalid_manifest(id: &str) -> BitlingManifestV1 {
    bundled(BundledSpec {
        id,
        name: id,
        role: "Invalid user pack",
        traits: &[],
        palette: &["#888888"],
        greeting: "Unavailable",
        accessibility: "An invalid Bitling pack",
        action: "animation",
        label: "Unavailable",
        minutes: None,
        vehicle: false,
        signature: false,
    })
    .manifest
}
fn procedural_svg(palette: &[String]) -> String {
    let first = palette.first().map(String::as_str).unwrap_or("#dd7c58");
    let second = palette.get(1).map(String::as_str).unwrap_or("#263d54");
    let accent = palette.get(2).map(String::as_str).unwrap_or("#5ed9d0");
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 192 208"><g stroke="{second}" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"><path fill="{first}" d="M49 88c-9-32 8-59 47-59s56 27 47 59c20 8 29 27 24 53-6 32-30 52-71 52s-65-20-71-52c-5-26 4-45 24-53Z"/><path fill="{first}" d="m59 51-18-25 4 39m88-14 18-25-4 39"/><circle fill="{second}" stroke="none" cx="72" cy="89" r="8"/><circle fill="{second}" stroke="none" cx="120" cy="89" r="8"/><path fill="none" d="M85 116q11 10 22 0"/><circle fill="{accent}" cx="96" cy="151" r="13"/></g></svg>"#
    )
}
fn validated_palette(values: &[String]) -> Vec<String> {
    let mut result: Vec<String> = values
        .iter()
        .filter(|value| {
            value.len() == 7
                && value.starts_with('#')
                && value[1..].chars().all(|ch| ch.is_ascii_hexdigit())
        })
        .take(5)
        .map(|value| value.to_ascii_lowercase())
        .collect();
    if result.len() < 3 {
        result = vec!["#dd7c58".into(), "#263d54".into(), "#5ed9d0".into()];
    }
    result
}
fn clean_text(value: &str, max: usize) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}
fn slugify(value: &str) -> String {
    let mut slug = String::new();
    for ch in value.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        "bitling".into()
    } else {
        slug.into()
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}
fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn unique_id(prefix: &str) -> String {
    format!(
        "{prefix}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}
fn iso_now() -> String {
    std::process::Command::new("/bin/date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("{}Z", unix_seconds()))
}
fn atomic_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Invalid storage path".to_string())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let temporary = parent.join(format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("state")
    ));
    fs::write(
        &temporary,
        serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    fs::rename(&temporary, path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_root(label: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("bitling-ai-test-{label}-{}", unique_id("run")));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn test_draft(name: &str) -> BitlingDraft {
        BitlingDraft {
            name: name.into(),
            nickname: "Pip".into(),
            role: "Test companion".into(),
            personality: vec!["warm".into(), "curious".into()],
            palette: vec!["#aa6644".into(), "#223344".into(), "#55ccbb".into()],
            size: 1.0,
            movement: "walk".into(),
            speed: 360.0,
            greeting: "Hello".into(),
            sound: true,
            reduced_motion_behavior: "Keep subtle eye and head cues".into(),
            activity_profile: ActivityProfile::HighlyActive,
            signature_kind: "animation".into(),
            signature_label: "Celebrate".into(),
            source_mode: "prompt".into(),
            prompt: "A warm helper".into(),
            sanitized_image: None,
            eye_anchors: None,
        }
    }

    #[test]
    fn all_three_activity_profiles_round_trip() {
        for profile in [
            ActivityProfile::PlayfulPolite,
            ActivityProfile::HighlyActive,
            ActivityProfile::CalmProductivity,
        ] {
            let json = serde_json::to_string(&profile).unwrap();
            assert_eq!(
                serde_json::from_str::<ActivityProfile>(&json).unwrap(),
                profile
            );
        }
    }

    #[test]
    fn bundled_registry_has_exact_starter_six() {
        let ids: Vec<_> = bundled_definitions()
            .into_iter()
            .map(|entry| entry.manifest.id)
            .collect();
        assert_eq!(ids, ["atlas", "miso", "byte", "orbit", "ember", "el-drago"]);
    }

    #[test]
    fn el_drago_has_an_optional_signature_atlas() {
        let el_drago = bundled_definitions()
            .into_iter()
            .find(|entry| entry.manifest.id == "el-drago")
            .expect("El Drago should be bundled");
        assert_eq!(
            el_drago.manifest.assets.signature_atlas.as_deref(),
            Some("pets/el-drago/signature-atlas.webp")
        );
        assert_eq!(
            el_drago.manifest.signature_action.label,
            "Summon Dragon Emperor"
        );
    }

    #[test]
    fn user_pack_accepts_a_named_custom_signature() {
        let root = temporary_root("custom-signature");
        let mut runtime = BitlingRuntime::load(root.clone()).unwrap();
        let mut draft = test_draft("Glow Owl");
        draft.signature_kind = "custom".into();
        draft.signature_label = "Insight Glow".into();
        let installed = runtime.install(draft).unwrap();
        assert_eq!(installed.manifest.signature_action.kind, "custom");
        assert_eq!(installed.manifest.signature_action.label, "Insight Glow");
        runtime.switch_to(&installed.manifest.id).unwrap();
        assert_eq!(runtime.signature(None).unwrap(), "Pip used Insight Glow");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn unsafe_ids_and_assets_are_rejected() {
        assert!(!valid_id(""));
        assert!(!valid_id("."));
        assert!(!valid_id("../atlas"));
        assert!(!valid_id("Atlas"));
        assert!(valid_id("miso-copy-2"));
    }

    #[test]
    fn delete_invalid_id_cannot_remove_user_pack_root() {
        let root = temporary_root("delete-invalid-id");
        let mut runtime = BitlingRuntime::load(root.clone()).unwrap();
        runtime.install(test_draft("Keep Me")).unwrap();
        let pack_root = root.join("bitlings");
        assert!(runtime.delete("").is_err());
        assert!(pack_root.is_dir());
        assert!(runtime.delete(".").is_err());
        assert!(pack_root.is_dir());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn prepared_image_rejects_unsupported_mime() {
        assert!(decode_data_url("data:image/gif;base64,AAAA").is_err());
    }

    #[test]
    fn palette_accepts_only_safe_hex_colors() {
        assert_eq!(
            validated_palette(&[
                "#AABBCC".into(),
                "red".into(),
                "#112233".into(),
                "#445566".into()
            ]),
            ["#aabbcc", "#112233", "#445566"]
        );
    }

    #[test]
    fn install_switch_persist_and_delete_follow_explicit_runtime_rules() {
        let root = temporary_root("crud");
        let mut runtime = BitlingRuntime::load(root.clone()).unwrap();
        let installed = runtime.install(test_draft("Pocket Pal")).unwrap();
        assert_eq!(installed.manifest.renderer, "procedural-svg-v1");
        assert_eq!(
            runtime.registry_snapshot().selected_id,
            installed.manifest.id
        );
        assert_eq!(
            runtime.registry_snapshot().active_id.as_deref(),
            Some("atlas")
        );
        runtime.switch_to(&installed.manifest.id).unwrap();
        assert!(runtime.delete(&installed.manifest.id).is_err());
        runtime.deactivate().unwrap();
        runtime.delete(&installed.manifest.id).unwrap();
        assert_eq!(runtime.registry_snapshot().selected_id, "atlas");
        let reloaded = BitlingRuntime::load(root.clone()).unwrap();
        assert!(reloaded.registry_snapshot().user.is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn invalid_user_pack_is_isolated_without_blocking_starters() {
        let root = temporary_root("invalid-pack");
        let broken = root.join("bitlings").join("broken-pack");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("manifest.json"), b"{}").unwrap();
        let runtime = BitlingRuntime::load(root.clone()).unwrap();
        assert_eq!(runtime.registry_snapshot().bundled.len(), 6);
        assert_eq!(runtime.registry_snapshot().user.len(), 1);
        assert!(!runtime.registry_snapshot().user[0].valid);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn image_ingestion_reencodes_and_resizes_to_safe_png() {
        let original = image::DynamicImage::new_rgb8(3000, 300);
        let mut source = Cursor::new(Vec::new());
        original.write_to(&mut source, ImageFormat::Jpeg).unwrap();
        let sanitized = sanitize_image(&source.into_inner()).unwrap();
        let decoded = image::load_from_memory_with_format(&sanitized, ImageFormat::Png).unwrap();
        assert_eq!(decoded.width(), 2048);
        assert!(decoded.height() <= 2048);
    }

    #[test]
    fn atomic_install_leaves_no_staging_pack() {
        let root = temporary_root("atomic");
        let mut runtime = BitlingRuntime::load(root.clone()).unwrap();
        let installed = runtime.install(test_draft("Atom")).unwrap();
        assert!(root
            .join("bitlings")
            .join(installed.manifest.id)
            .join("manifest.json")
            .is_file());
        assert_eq!(fs::read_dir(root.join(".staging")).unwrap().count(), 0);
        let _ = fs::remove_dir_all(root);
    }
}
