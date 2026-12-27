use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeSide {
    Left,
    Right,
    Top,
}

impl EdgeSide {
    pub fn toggle(self) -> Self {
        match self {
            EdgeSide::Left => EdgeSide::Right,
            EdgeSide::Right => EdgeSide::Top,
            EdgeSide::Top => EdgeSide::Left,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpringParams {
    pub stiffness: f32,
    pub damping: f32,
    pub mass: f32,
}

impl Default for SpringParams {
    fn default() -> Self {
        Self {
            stiffness: 380.0,
            damping: 32.0,
            mass: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppItem {
    pub name: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    pub name: String,
    pub items: Vec<AppItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub side: EdgeSide,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default = "default_panel_width")]
    pub panel_width: f32,
    #[serde(default = "default_panel_height_ratio")]
    pub panel_height_ratio: f32,
    #[serde(default = "default_edge_strip_width")]
    pub edge_strip_width: f32,
    #[serde(default = "default_bg_color")]
    pub bg_color: String,
    #[serde(default = "default_bg_opacity")]
    pub bg_opacity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_image: Option<String>,
    #[serde(default = "default_hover_open_delay_ms")]
    pub hover_open_delay_ms: u32,
    #[serde(default = "default_leave_close_delay_ms")]
    pub leave_close_delay_ms: u32,
    #[serde(default)]
    pub active_category: usize,
    #[serde(default)]
    pub spring: SpringParams,
    pub categories: Vec<Category>,
}

fn default_panel_width() -> f32 {
    324.0
}
fn default_panel_height_ratio() -> f32 {
    0.78
}
fn default_edge_strip_width() -> f32 {
    6.0
}
fn default_bg_color() -> String {
    "#15171E".to_string()
}
fn default_bg_opacity() -> f32 {
    0.97
}
fn default_hover_open_delay_ms() -> u32 {
    75
}
fn default_leave_close_delay_ms() -> u32 {
    180
}

impl Default for Config {
    fn default() -> Self {
        Self {
            side: EdgeSide::Left,
            pinned: false,
            panel_width: default_panel_width(),
            panel_height_ratio: default_panel_height_ratio(),
            edge_strip_width: default_edge_strip_width(),
            bg_color: default_bg_color(),
            bg_opacity: default_bg_opacity(),
            bg_image: None,
            hover_open_delay_ms: default_hover_open_delay_ms(),
            leave_close_delay_ms: default_leave_close_delay_ms(),
            active_category: 0,
            spring: SpringParams::default(),
            categories: vec![
                Category { name: "常用".to_string(), items: Vec::new() },
                Category { name: "办公".to_string(), items: Vec::new() },
                Category { name: "开发".to_string(), items: Vec::new() },
                Category { name: "工具".to_string(), items: Vec::new() },
            ],
        }
    }
}

impl Config {
    pub fn config_path() -> PathBuf {
        let mut p = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
        p.pop();
        let candidate = p.join("config.json");
        if candidate.exists() {
            return candidate;
        }
        // Fallback to project root when running via `cargo run` from target/release or target/debug
        if let Ok(cwd) = std::env::current_dir() {
            let cwd_candidate = cwd.join("config.json");
            if cwd_candidate.exists() {
                return cwd_candidate;
            }
        }
        candidate
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<Config>(&content) {
                if cfg.categories.is_empty() {
                    cfg.categories = Config::default().categories;
                }
                if cfg.active_category >= cfg.categories.len() {
                    cfg.active_category = 0;
                }
                return cfg;
            }
        }
        let cfg = Config::default();
        let _ = cfg.save();
        cfg
    }

    pub fn parse_bg_rgb(&self) -> (f32, f32, f32) {
        let s = self.bg_color.trim().trim_start_matches('#');
        if s.len() == 6 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&s[0..2], 16),
                u8::from_str_radix(&s[2..4], 16),
                u8::from_str_radix(&s[4..6], 16),
            ) {
                return (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            }
        }
        (0.082, 0.090, 0.118)
    }

    pub fn is_light_bg(&self) -> bool {
        let (r, g, b) = self.parse_bg_rgb();
        (0.299 * r + 0.587 * g + 0.114 * b) > 0.62
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&path, json).map_err(|e| e.to_string())
    }
}
