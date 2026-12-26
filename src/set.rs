//! Your settings. Same names as the earlier C# Harbor used, so they carry over.
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, path::PathBuf, sync::OnceLock};

#[derive(Serialize, Deserialize, Clone, Default, Debug)] #[serde(default, rename_all = "PascalCase")] pub struct City { pub name: String, pub lat: f64, pub lon: f64 }
#[derive(Serialize, Deserialize, Clone, Default, Debug)] #[serde(default, rename_all = "PascalCase")] pub struct Item { pub kind: i32, pub path: String, pub name: String, pub place: Option<Vec<i32>>, #[serde(flatten)] pub rest: BTreeMap<String, serde_json::Value> }
#[derive(Serialize, Deserialize, Clone, Default, Debug)] #[serde(default, rename_all = "PascalCase")] pub struct Workspace { pub name: String, pub look: String, pub tidy: bool, pub items: Vec<Item>, #[serde(flatten)] pub rest: BTreeMap<String, serde_json::Value> }

#[derive(Serialize, Deserialize, Clone, Debug)] #[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub pins: Option<Vec<String>>, pub hide_taskbar: bool, pub hide_icons: bool, pub own_start: bool, pub used: BTreeMap<String, u32>, pub dock_size: f32, pub check_updates: bool, pub always_show_dock: bool, pub tucked_tray: BTreeSet<String>,
    pub scene: String, pub scene_on_all: bool, pub show_clock: bool, pub show_player: bool, pub show_weather: bool, pub show_stats: bool, pub show_notes: bool, pub city: Option<City>, pub fahrenheit: Option<bool>,
    pub claude: bool, pub claude_acts: bool, pub claude_sees: bool, pub theme: String, pub look: String, pub workspace: String, pub saved_workspaces: Option<Vec<Workspace>>, pub places: BTreeMap<String, [f64; 2]>,
    #[serde(flatten)] pub rest: BTreeMap<String, serde_json::Value>,
}
impl Default for Settings {
    fn default() -> Self { Self { pins: None, hide_taskbar: true, hide_icons: true, own_start: true, used: Default::default(), dock_size: 46., check_updates: true, always_show_dock: false, tucked_tray: Default::default(), scene: "Bay".into(), scene_on_all: true, show_clock: true, show_player: true, show_weather: true, show_stats: true, show_notes: false, city: None, fahrenheit: None, claude: true, claude_acts: true, claude_sees: false, theme: "Harbor".into(), look: "Harbor".into(), workspace: String::new(), saved_workspaces: None, places: Default::default(), rest: Default::default() } }
}

/// Beside the program, so this version and the first Harbor never share a file. HARBOR_DATA points somewhere else for tests.
static D: OnceLock<PathBuf> = OnceLock::new();
/// The update helper runs from a temporary folder, so it is told where your settings are.
pub fn use_dir(d: &str) { let _ = D.set(d.into()); }
pub fn data_dir() -> &'static PathBuf {
    D.get_or_init(|| { let d = std::env::var("HARBOR_DATA").ok().filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| std::env::current_exe().unwrap().parent().unwrap().join("data")); let _ = std::fs::create_dir_all(d.join("pins")); d })
}
impl Settings {
    pub fn load() -> Self {
        let f = data_dir().join("harbor.json"); let read = |p: &PathBuf| std::fs::read(p).ok().and_then(|b| match serde_json::from_slice::<Settings>(&b) { Ok(s) => Some(s), Err(e) => { crate::sys::log(format!("settings: {e}")); None } });
        if let Some(s) = read(&f) { return s; } if f.exists() { let _ = std::fs::copy(&f, data_dir().join("harbor.broken.json")); return Self::default(); }
        // first run: bring a copy of the other Harbor's setup, and leave that one as it is
        let old = PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Harbor"); let mut s = Self::default();
        if let Some(o) = read(&old.join("harbor.json")) { s = o; s.scene = "Bay".into(); s.places.clear(); if let Ok(l) = std::fs::read_dir(old.join("pins")) { for p in l.flatten() { let _ = std::fs::copy(p.path(), data_dir().join("pins").join(p.file_name())); } } let _ = std::fs::copy(old.join("notes.txt"), data_dir().join("notes.txt")); }
        s.save(); s
    }
    pub fn save(&self) { let f = data_dir().join("harbor.json"); let t = f.with_extension("tmp"); if let Ok(b) = serde_json::to_vec_pretty(self) && std::fs::write(&t, b).is_ok() { let _ = std::fs::rename(&t, &f); } }
    pub fn spaces(&mut self) -> &mut Vec<Workspace> { self.saved_workspaces.get_or_insert_with(Vec::new) }
}
