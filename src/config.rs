//! Config file shared by the daemon and the settings UI.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub display: DisplayCfg,
    pub update: UpdateCfg,
    pub theme: ThemeCfg,
    pub stats: StatsCfg,
    /// Per-skin overrides, keyed by skin id (`[skins.vice]`).
    #[serde(default)]
    pub skins: BTreeMap<String, SkinCfg>,
}

/// Fine-tuning for a single skin. Every field is optional: absent means
/// "use the global / built-in default".
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinCfg {
    /// Overrides `[theme] accent` for this skin only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// Multiplier for every text size in this skin (default 1.14).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_scale: Option<f32>,
    /// Multiplier for bar heights and gauge thickness (default 1.0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar_scale: Option<f32>,
    /// `scale` (green→yellow→red), `accent`, or a `#RRGGBB` colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar_colors: Option<String>,
    /// Metric shown as the skin's main value (`cpu_temp`, `gpu_temp`, ...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary: Option<String>,
    /// Ordered list of metrics shown in the skin's list/rows part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Vec<String>>,
}

impl SkinCfg {
    pub fn is_empty(&self) -> bool {
        self.accent.is_none()
            && self.text_scale.is_none()
            && self.bar_scale.is_none()
            && self.bar_colors.is_none()
            && self.primary.is_none()
            && self.metrics.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayCfg {
    pub port: String,
    pub brightness: u8,
    pub rotation: u32,
    pub width: u32,
    pub height: u32,
    pub flow_control: bool,
    pub format: String,
}

impl Default for DisplayCfg {
    fn default() -> Self {
        Self {
            port: "auto".into(),
            brightness: 55,
            rotation: 270,
            width: 480,
            height: 480,
            flow_control: true,
            format: "auto".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateCfg {
    pub interval_ms: u64,
    pub full_frame_every: u32,
}

impl Default for UpdateCfg {
    fn default() -> Self {
        Self {
            interval_ms: 1000,
            full_frame_every: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeCfg {
    /// Skin id, see `skins::all()`.
    pub skin: String,
    pub accent: String,
    pub background: String,
}

impl Default for ThemeCfg {
    fn default() -> Self {
        Self {
            skin: "dial".into(),
            accent: "#35C8FF".into(),
            background: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StatsCfg {
    pub gpu: bool,
}

impl Default for StatsCfg {
    fn default() -> Self {
        Self { gpu: true }
    }
}

impl Config {
    /// Path resolution shared by both binaries: `$TURZX_CONFIG`, `./config.toml`,
    /// then `config.toml` next to (or two levels above) the executable.
    pub fn default_path() -> PathBuf {
        if let Ok(p) = std::env::var("TURZX_CONFIG") {
            if !p.is_empty() {
                return PathBuf::from(p);
            }
        }
        let local = PathBuf::from("config.toml");
        if local.exists() {
            return local;
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                for candidate in [dir.join("config.toml"), dir.join("../../config.toml")] {
                    if candidate.exists() {
                        return candidate;
                    }
                }
            }
        }
        // Installed package location (see packaging/debian).
        let system = PathBuf::from("/etc/lcd-cooling-system/config.toml");
        if system.exists() {
            return system;
        }
        local
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("не удалось прочитать {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("ошибка в {}", path.display()))
    }

    /// Load, or fall back to defaults when the file is missing/broken.
    pub fn load_or_default(path: &Path) -> Self {
        Self::load(path).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string_pretty(self).context("не удалось сериализовать конфиг")?;
        std::fs::write(path, text)
            .with_context(|| format!("не удалось записать {}", path.display()))
    }
}

/// Last modification time, used for hot-reload.
pub fn mtime(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_keeps_skin_and_rotation() {
        let mut cfg = Config::default();
        cfg.theme.skin = "grid".into();
        cfg.display.rotation = 180;
        cfg.display.brightness = 42;
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.theme.skin, "grid");
        assert_eq!(back.display.rotation, 180);
        assert_eq!(back.display.brightness, 42);
    }

    #[test]
    fn per_skin_overrides_roundtrip() {
        let mut cfg = Config::default();
        cfg.skins.insert(
            "vice".into(),
            SkinCfg {
                accent: Some("#FF2D95".into()),
                text_scale: Some(1.3),
                bar_scale: Some(1.2),
                bar_colors: Some("accent".into()),
                primary: Some("gpu_temp".into()),
                metrics: Some(vec!["cpu_temp".into(), "ram_pct".into()]),
            },
        );
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.contains("[skins.vice]"), "ожидалась секция skins.vice");
        let back: Config = toml::from_str(&text).unwrap();
        let vice = back.skins.get("vice").unwrap();
        assert_eq!(vice.accent.as_deref(), Some("#FF2D95"));
        assert_eq!(vice.text_scale, Some(1.3));
        assert_eq!(vice.bar_scale, Some(1.2));
        assert_eq!(vice.bar_colors.as_deref(), Some("accent"));
        assert_eq!(vice.primary.as_deref(), Some("gpu_temp"));
        assert_eq!(
            vice.metrics.as_deref(),
            Some(["cpu_temp".to_string(), "ram_pct".to_string()].as_slice())
        );
    }

    #[test]
    fn partial_config_uses_defaults() {
        let cfg: Config = toml::from_str("[theme]\nskin = \"mono\"\n").unwrap();
        assert_eq!(cfg.theme.skin, "mono");
        assert_eq!(cfg.display.rotation, 270);
        assert_eq!(cfg.display.format, "auto");
    }
}
