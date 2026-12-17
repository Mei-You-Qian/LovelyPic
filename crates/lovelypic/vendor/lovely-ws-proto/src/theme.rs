//! 15 canonical ecosystem themes shared verbatim across LovelySpark,
//! LovelySandbox, LovelyHawk, and Lovely Forensic Workstation.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Canonical theme identifier across the Lovely ecosystem.
///
/// Exact lowercase serde IDs:
/// - 10 Light: `"light"`, `"pink"`, `"tingwu"`, `"dongfang"`, `"chunchen"`,
///   `"ruolan"`, `"linye"`, `"shanhu"`, `"nihong"`, `"spark"`
/// - 5 Dark: `"dark"`, `"shenhai"`, `"wuye"`, `"jiaotang"`, `"molv"`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeId {
    // 10 Light themes
    #[default]
    Light,
    Pink,
    Tingwu,
    Dongfang,
    Chunchen,
    Ruolan,
    Linye,
    Shanhu,
    Nihong,
    Spark,
    // 5 Dark themes
    Dark,
    Shenhai,
    Wuye,
    Jiaotang,
    Molv,
}

impl ThemeId {
    /// All 10 light themes in canonical picker order.
    pub const LIGHT_ALL: [Self; 10] = [
        Self::Light,
        Self::Pink,
        Self::Tingwu,
        Self::Dongfang,
        Self::Chunchen,
        Self::Ruolan,
        Self::Linye,
        Self::Shanhu,
        Self::Nihong,
        Self::Spark,
    ];

    /// All 5 dark themes in canonical picker order.
    pub const DARK_ALL: [Self; 5] = [
        Self::Dark,
        Self::Shenhai,
        Self::Wuye,
        Self::Jiaotang,
        Self::Molv,
    ];

    /// All 15 canonical themes (10 light followed by 5 dark).
    pub const ALL: [Self; 15] = [
        Self::Light,
        Self::Pink,
        Self::Tingwu,
        Self::Dongfang,
        Self::Chunchen,
        Self::Ruolan,
        Self::Linye,
        Self::Shanhu,
        Self::Nihong,
        Self::Spark,
        Self::Dark,
        Self::Shenhai,
        Self::Wuye,
        Self::Jiaotang,
        Self::Molv,
    ];

    /// Canonical wire string ID (matches serde serialization verbatim).
    pub const fn id(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Pink => "pink",
            Self::Tingwu => "tingwu",
            Self::Dongfang => "dongfang",
            Self::Chunchen => "chunchen",
            Self::Ruolan => "ruolan",
            Self::Linye => "linye",
            Self::Shanhu => "shanhu",
            Self::Nihong => "nihong",
            Self::Spark => "spark",
            Self::Dark => "dark",
            Self::Shenhai => "shenhai",
            Self::Wuye => "wuye",
            Self::Jiaotang => "jiaotang",
            Self::Molv => "molv",
        }
    }

    /// Parses a canonical theme ID (exact lowercase match).
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "light" => Some(Self::Light),
            "pink" => Some(Self::Pink),
            "tingwu" => Some(Self::Tingwu),
            "dongfang" => Some(Self::Dongfang),
            "chunchen" => Some(Self::Chunchen),
            "ruolan" => Some(Self::Ruolan),
            "linye" => Some(Self::Linye),
            "shanhu" => Some(Self::Shanhu),
            "nihong" => Some(Self::Nihong),
            "spark" => Some(Self::Spark),
            "dark" => Some(Self::Dark),
            "shenhai" => Some(Self::Shenhai),
            "wuye" => Some(Self::Wuye),
            "jiaotang" => Some(Self::Jiaotang),
            "molv" => Some(Self::Molv),
            _ => None,
        }
    }

    /// Parses a canonical theme ID, falling back to [`ThemeId::Light`] if unknown.
    pub fn resolve_or_default(id: &str) -> Self {
        Self::from_id(id).unwrap_or_default()
    }

    /// Returns `true` for the 5 dark themes and `false` for the 10 light themes.
    pub const fn is_dark(self) -> bool {
        matches!(
            self,
            Self::Dark | Self::Shenhai | Self::Wuye | Self::Jiaotang | Self::Molv
        )
    }

    /// Chinese display label matching LovelySpark / LovelySandbox / LovelyHawk.
    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::Light => "月白",
            Self::Pink => "桃夭",
            Self::Tingwu => "庭芜绿",
            Self::Dongfang => "东方既白",
            Self::Chunchen => "春辰",
            Self::Ruolan => "挼蓝",
            Self::Linye => "林野脉冲",
            Self::Shanhu => "珊瑚警报",
            Self::Nihong => "霓虹频谱",
            Self::Spark => "小小火花",
            Self::Dark => "玄青",
            Self::Shenhai => "深海薄荷绿",
            Self::Wuye => "午夜蓝紫",
            Self::Jiaotang => "咖棕焦糖",
            Self::Molv => "墨绿玫瑰",
        }
    }

    /// English display label matching LovelySpark.
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Light => "Moon White",
            Self::Pink => "Peach Blossom",
            Self::Tingwu => "Court Green",
            Self::Dongfang => "Daybreak Blue",
            Self::Chunchen => "Spring Olive",
            Self::Ruolan => "Soft Indigo",
            Self::Linye => "Forest Pulse",
            Self::Shanhu => "Coral Alert",
            Self::Nihong => "Neon Spectrum",
            Self::Spark => "Little Spark",
            Self::Dark => "Ink Blue",
            Self::Shenhai => "Deep Sea Mint",
            Self::Wuye => "Midnight Violet",
            Self::Jiaotang => "Caramel Mocha",
            Self::Molv => "Ink Green Rose",
        }
    }

    /// Four-color display swatch palette (`[ground, tint, mid, accent]`).
    pub const fn swatches(self) -> [&'static str; 4] {
        match self {
            Self::Light => ["#f8fafc", "#e2e8f0", "#94a3b8", "#3b82f6"],
            Self::Pink => ["#fef7fb", "#f3dce6", "#dba0b4", "#e8849f"],
            Self::Tingwu => ["#f5f6ec", "#d8e0c2", "#a8c47c", "#6fa054"],
            Self::Dongfang => ["#eef4fa", "#cdd9e8", "#a5b0cb", "#3a679e"],
            Self::Chunchen => ["#f0f1ed", "#d7dccd", "#b9d3e3", "#7b9651"],
            Self::Ruolan => ["#faf4e9", "#e6dac6", "#a9d1e7", "#4b90bf"],
            Self::Linye => ["#e6eec9", "#c2d099", "#7da78c", "#35858e"],
            Self::Shanhu => ["#faf5e4", "#f8b400", "#ff6363", "#125b50"],
            Self::Nihong => ["#cfe3ff", "#fcce9e", "#fd72ad", "#a561ff"],
            Self::Spark => ["#d1e1fc", "#f9dbf3", "#8eb6fa", "#5d9dfd"],
            Self::Dark => ["#0c1222", "#1e3050", "#3b6ea5", "#6db3ff"],
            Self::Shenhai => ["#0a1e21", "#1c4642", "#4f9b83", "#a8cdba"],
            Self::Wuye => ["#14152e", "#332e5c", "#6c62a4", "#a79edc"],
            Self::Jiaotang => ["#191007", "#4a3018", "#8a5b2e", "#d2954f"],
            Self::Molv => ["#0d1f19", "#2c4a3c", "#5d8069", "#cf838a"],
        }
    }
}

impl fmt::Display for ThemeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

impl FromStr for ThemeId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_id(s).ok_or_else(|| format!("unknown theme id: '{s}'"))
    }
}
