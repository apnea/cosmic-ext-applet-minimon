use std::collections::HashMap;

use cosmic::{
    cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry},
    cosmic_theme::palette::Srgba,
    theme,
};
use serde::{Deserialize, Serialize};
use serde_json;

use crate::{fl, sensors::TempUnit};

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Ord, Eq)]
pub enum ColorVariant {
    Background,
    Frame,
    Text,
    Graph1,
    Graph2,
    Graph3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn current() -> Self {
        if theme::is_dark() {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartKind {
    Ring,
    Line,
    Heat,
    /// One stacked bar per CPU core, as wide as the machine has cores.
    StackedBars,
    /// One vertical bar per reading, filled to its current value.
    VerticalBar,
}

impl From<usize> for ChartKind {
    fn from(index: usize) -> Self {
        match index {
            0 => ChartKind::Ring,
            1 => ChartKind::Line,
            2 => ChartKind::Heat,
            3 => ChartKind::StackedBars,
            4 => ChartKind::VerticalBar,
            _ => {
                log::error!("GrapKind::From({}) Invalid index for ChartKind", index);
                ChartKind::Line
            }
        }
    }
}

impl From<ChartKind> for usize {
    fn from(kind: ChartKind) -> Self {
        match kind {
            ChartKind::Ring => 0,
            ChartKind::Line => 1,
            ChartKind::Heat => 2,
            ChartKind::StackedBars => 3,
            ChartKind::VerticalBar => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Cpu,
    CpuTemp,
    SystemLoad,
    Memory,
    Network(NetworkVariant),
    Ping,
    Disks(DisksVariant),
    Gpu,
    Vram,
    GpuTemp,
}

impl std::fmt::Display for DeviceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            DeviceKind::Cpu => write!(f, "{}", fl!("sensor-cpu")),
            DeviceKind::CpuTemp => write!(f, "{}", fl!("sensor-cpu-temperature")),
            DeviceKind::SystemLoad => write!(f, "{}", fl!("sensor-system-load")),
            DeviceKind::Memory => write!(f, "{}", fl!("sensor-memory")),
            DeviceKind::Network(_) => write!(f, "{}", fl!("sensor-network")),
            DeviceKind::Ping => write!(f, "{}", fl!("sensor-ping")),
            DeviceKind::Disks(_) => write!(f, "{}", fl!("sensor-disks")),
            DeviceKind::Gpu => write!(f, "{}", fl!("sensor-gpu")),
            DeviceKind::Vram => write!(f, "{}", fl!("sensor-vram")),
            DeviceKind::GpuTemp => write!(f, "{}", fl!("sensor-gpu-temp")),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, CosmicConfigEntry, PartialEq, Eq)]
#[version = 2]
pub struct ChartColors {
    pub dark: ThemeChartColors,
    pub light: ThemeChartColors,
}

impl<'de> serde::Deserialize<'de> for ChartColors {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // Parse once into a Value so both formats can be tried from the same tree
        // (serde deserializers are single-use).
        let value = serde_json::Value::deserialize(deserializer)?;

        // Try new format first (per-theme dark/light colors)
        #[derive(Deserialize)]
        struct NewFormat {
            dark: ThemeChartColors,
            light: ThemeChartColors,
        }
        if let Ok(new) = serde_json::from_value::<NewFormat>(value.clone()) {
            return Ok(ChartColors {
                dark: new.dark,
                light: new.light,
            });
        }

        // Try old format (flat fields) and migrate: apply the same colors to both modes
        #[derive(Deserialize)]
        struct OldFormat {
            background: Srgba<u8>,
            frame: Srgba<u8>,
            text: Srgba<u8>,
            graph1: Srgba<u8>,
            graph2: Srgba<u8>,
            graph3: Srgba<u8>,
        }
        if let Ok(old) = serde_json::from_value::<OldFormat>(value) {
            let theme_colors = ThemeChartColors {
                background: old.background,
                frame: old.frame,
                text: old.text,
                graph1: old.graph1,
                graph2: old.graph2,
                graph3: old.graph3,
            };
            return Ok(ChartColors {
                dark: theme_colors,
                light: theme_colors,
            });
        }

        // If both fail, use defaults
        Ok(ChartColors::default())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, CosmicConfigEntry, PartialEq, Eq)]
#[version = 1]
pub struct ThemeChartColors {
    pub background: Srgba<u8>,
    pub frame: Srgba<u8>,
    pub text: Srgba<u8>,
    pub graph1: Srgba<u8>,
    pub graph2: Srgba<u8>,
    pub graph3: Srgba<u8>,
}

macro_rules! rgba {
    ($r:expr, $g:expr, $b:expr, $a:expr) => {
        Srgba::from_components(($r as u8, $g as u8, $b as u8, $a as u8))
    };
}

impl Default for ThemeChartColors {
    fn default() -> Self {
        Self {
            background: rgba!(0x2b, 0x2b, 0x2b, 0xff),
            frame: rgba!(255, 255, 255, 255),
            text: rgba!(255, 255, 255, 255),
            graph1: rgba!(255, 6, 0, 255),
            graph2: rgba!(85, 85, 85, 255),
            graph3: rgba!(255, 165, 0, 255),
        }
    }
}

impl ThemeChartColors {
    pub fn new_dark(device: DeviceKind, chart: ChartKind) -> Self {
        match device {
            DeviceKind::SystemLoad => ThemeChartColors {
                graph1: rgba!(47, 141, 255, 255),
                graph2: rgba!(0, 220, 120, 255),
                graph3: rgba!(255, 165, 0, 255),
                ..Default::default()
            },
            DeviceKind::Cpu => match chart {
                ChartKind::Ring => ThemeChartColors {
                    graph1: rgba!(255, 6, 0, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    graph1: rgba!(255, 6, 0, 85),
                    ..Default::default()
                },
                ChartKind::StackedBars => ThemeChartColors {
                    graph1: rgba!(80, 80, 255, 255),
                    graph2: rgba!(255, 0, 0, 255),
                    ..Default::default()
                },
                ChartKind::Heat => ThemeChartColors::default(),
            },

            DeviceKind::CpuTemp => match chart {
                ChartKind::Ring => ThemeChartColors {
                    graph1: rgba!(255, 6, 0, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    graph1: rgba!(255, 90, 0, 85),
                    ..Default::default()
                },
                _ => ThemeChartColors::default(),
            },

            DeviceKind::Memory => match chart {
                ChartKind::Ring => ThemeChartColors {
                    graph1: rgba!(29, 172, 214, 255),
                    graph3: rgba!(44, 87, 101, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    graph1: rgba!(29, 172, 214, 140),
                    graph3: rgba!(44, 87, 101, 140),
                    ..Default::default()
                },
                _ => ThemeChartColors::default(),
            },

            DeviceKind::Network(_) => ThemeChartColors {
                graph1: rgba!(47, 141, 255, 85),
                graph2: rgba!(0, 255, 0, 85),
                ..Default::default()
            },

            DeviceKind::Ping => ThemeChartColors {
                graph1: rgba!(255, 165, 0, 85),
                graph2: rgba!(171, 71, 188, 85),
                ..Default::default()
            },

            DeviceKind::Disks(_) => ThemeChartColors {
                graph1: rgba!(255, 102, 0, 85),
                graph2: rgba!(255, 255, 0, 85),
                ..Default::default()
            },
            DeviceKind::Gpu => match chart {
                ChartKind::Ring => ThemeChartColors {
                    graph1: rgba!(0, 255, 0, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    graph1: rgba!(0, 255, 0, 85),
                    ..Default::default()
                },
                _ => ThemeChartColors::default(),
            },
            DeviceKind::Vram => match chart {
                ChartKind::Ring => ThemeChartColors {
                    graph1: rgba!(0, 255, 0, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    graph1: rgba!(0, 255, 0, 85),
                    ..Default::default()
                },
                _ => ThemeChartColors::default(),
            },
            DeviceKind::GpuTemp => match chart {
                ChartKind::Ring => ThemeChartColors {
                    graph1: rgba!(255, 6, 0, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    graph1: rgba!(255, 6, 0, 85),
                    ..Default::default()
                },
                _ => ThemeChartColors::default(),
            },
        }
    }

    pub fn new_light(device: DeviceKind, chart: ChartKind) -> Self {
        match device {
            DeviceKind::SystemLoad => ThemeChartColors {
                background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                frame: rgba!(0x33, 0x33, 0x33, 0xff),
                text: rgba!(0x33, 0x33, 0x33, 0xff),
                graph1: rgba!(0x00, 0x66, 0xcc, 255),
                graph2: rgba!(0x00, 0xaa, 0x55, 255),
                graph3: rgba!(0xcc, 0x77, 0x00, 255),
            },
            DeviceKind::Cpu => match chart {
                ChartKind::Ring => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0xcc, 0x00, 0x00, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0xcc, 0x00, 0x00, 85),
                    ..Default::default()
                },
                ChartKind::StackedBars => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0x33, 0x33, 0xcc, 255),
                    graph2: rgba!(0xcc, 0x00, 0x00, 255),
                    ..Default::default()
                },
                ChartKind::Heat => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    ..Default::default()
                },
            },

            DeviceKind::CpuTemp => match chart {
                ChartKind::Ring => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0xcc, 0x33, 0x00, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0xcc, 0x33, 0x00, 85),
                    ..Default::default()
                },
                _ => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    ..Default::default()
                },
            },

            DeviceKind::Memory => match chart {
                ChartKind::Ring => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0x00, 0x88, 0xbb, 255),
                    graph3: rgba!(0x22, 0x44, 0x55, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0x00, 0x88, 0xbb, 140),
                    graph3: rgba!(0x22, 0x44, 0x55, 140),
                    ..Default::default()
                },
                _ => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    ..Default::default()
                },
            },

            DeviceKind::Network(_) => ThemeChartColors {
                background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                frame: rgba!(0x33, 0x33, 0x33, 0xff),
                text: rgba!(0x33, 0x33, 0x33, 0xff),
                graph1: rgba!(0x00, 0x66, 0xcc, 85),
                graph2: rgba!(0x00, 0xcc, 0x00, 85),
                ..Default::default()
            },

            DeviceKind::Ping => ThemeChartColors {
                background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                frame: rgba!(0x33, 0x33, 0x33, 0xff),
                text: rgba!(0x33, 0x33, 0x33, 0xff),
                graph1: rgba!(0xcc, 0x77, 0x00, 85),
                graph2: rgba!(0x88, 0x33, 0xcc, 85),
                ..Default::default()
            },

            DeviceKind::Disks(_) => ThemeChartColors {
                background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                frame: rgba!(0x33, 0x33, 0x33, 0xff),
                text: rgba!(0x33, 0x33, 0x33, 0xff),
                graph1: rgba!(0xcc, 0x55, 0x00, 85),
                graph2: rgba!(0xcc, 0xcc, 0x00, 85),
                ..Default::default()
            },
            DeviceKind::Gpu => match chart {
                ChartKind::Ring => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0x00, 0xaa, 0x00, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0x00, 0xaa, 0x00, 85),
                    ..Default::default()
                },
                _ => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    ..Default::default()
                },
            },
            DeviceKind::Vram => match chart {
                ChartKind::Ring => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0x00, 0xaa, 0x00, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0x00, 0xaa, 0x00, 85),
                    ..Default::default()
                },
                _ => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    ..Default::default()
                },
            },
            DeviceKind::GpuTemp => match chart {
                ChartKind::Ring => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0xcc, 0x00, 0x00, 255),
                    ..Default::default()
                },
                ChartKind::Line | ChartKind::VerticalBar => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    graph1: rgba!(0xcc, 0x00, 0x00, 85),
                    ..Default::default()
                },
                _ => ThemeChartColors {
                    background: rgba!(0xf0, 0xf0, 0xf0, 0xff),
                    frame: rgba!(0x33, 0x33, 0x33, 0xff),
                    text: rgba!(0x33, 0x33, 0x33, 0xff),
                    ..Default::default()
                },
            },
        }
    }
}

impl Default for ChartColors {
    fn default() -> Self {
        Self {
            dark: ThemeChartColors::default(),
            light: ThemeChartColors::default(),
        }
    }
}

impl ChartColors {
    pub fn new(device: DeviceKind, chart: ChartKind) -> Self {
        Self {
            dark: ThemeChartColors::new_dark(device, chart),
            light: ThemeChartColors::new_light(device, chart),
        }
    }

    pub fn for_theme(&self, mode: ThemeMode) -> &ThemeChartColors {
        match mode {
            ThemeMode::Dark => &self.dark,
            ThemeMode::Light => &self.light,
        }
    }

    pub fn for_theme_mut(&mut self, mode: ThemeMode) -> &mut ThemeChartColors {
        match mode {
            ThemeMode::Dark => &mut self.dark,
            ThemeMode::Light => &mut self.light,
        }
    }

    pub fn set_color(&mut self, srgb: Srgba<u8>, variant: ColorVariant, mode: ThemeMode) {
        let colors = self.for_theme_mut(mode);
        match variant {
            ColorVariant::Background => colors.background = srgb,
            ColorVariant::Frame => colors.frame = srgb,
            ColorVariant::Text => colors.text = srgb,
            ColorVariant::Graph1 => colors.graph1 = srgb,
            ColorVariant::Graph2 => colors.graph2 = srgb,
            ColorVariant::Graph3 => colors.graph3 = srgb,
        }
    }

    pub fn get_color(&self, variant: ColorVariant, mode: ThemeMode) -> Srgba<u8> {
        let colors = self.for_theme(mode);
        match variant {
            ColorVariant::Background => colors.background,
            ColorVariant::Frame => colors.frame,
            ColorVariant::Text => colors.text,
            ColorVariant::Graph1 => colors.graph1,
            ColorVariant::Graph2 => colors.graph2,
            ColorVariant::Graph3 => colors.graph3,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, CosmicConfigEntry, PartialEq, Eq)]
#[version = 1]
pub struct Colors {
    ring: ChartColors,
    line: ChartColors,
    heat: ChartColors,
    stackedbars: ChartColors,
}

impl Colors {
    pub fn new(device: DeviceKind) -> Self {
        Colors {
            ring: ChartColors::new(device, ChartKind::Ring),
            line: ChartColors::new(device, ChartKind::Line),
            heat: ChartColors::new(device, ChartKind::Heat),
            stackedbars: ChartColors::new(device, ChartKind::StackedBars),
        }
    }

    /// The colors a chart is drawn with.
    ///
    /// The vertical bar chart fills its bars with the line chart's first color
    /// and their tracks with its second, so the two share one set of colors
    /// instead of adding a fifth set a config saved before the bar chart existed
    /// cannot supply.
    pub fn get(&self, chart: ChartKind) -> &ChartColors {
        match chart {
            ChartKind::Ring => &self.ring,
            ChartKind::Line | ChartKind::VerticalBar => &self.line,
            ChartKind::Heat => &self.heat,
            ChartKind::StackedBars => &self.stackedbars,
        }
    }

    pub fn get_mut(&mut self, chart: ChartKind) -> &mut ChartColors {
        match chart {
            ChartKind::Ring => &mut self.ring,
            ChartKind::Line | ChartKind::VerticalBar => &mut self.line,
            ChartKind::Heat => &mut self.heat,
            ChartKind::StackedBars => &mut self.stackedbars,
        }
    }
}

/// Graph fill opacity should not make numeric text translucent.
pub fn value_style(enabled: bool, color: Srgba<u8>) -> cosmic::theme::Text {
    if enabled {
        cosmic::theme::Text::Color(cosmic::iced::Color::from_rgb8(
            color.red,
            color.green,
            color.blue,
        ))
    } else {
        cosmic::theme::Text::Default
    }
}

macro_rules! make_config {
    ($name:ident { $($extra:tt)* }) => {
        #[derive(Debug, Clone, Serialize, Deserialize, CosmicConfigEntry, PartialEq)]
        #[serde(default)]
        #[version = 1]
        pub struct $name {
            chart_visible: bool,
            value_visible: bool,
            label_visible: bool,
            icon_visible: bool,
            pub chart: ChartKind,
            pub use_graph_colors: bool,
            colors: Colors,
            $($extra)*
        }

       impl $name {
              pub fn visible(&self) -> bool {
                self.chart_visible() || self.value_visible()
            }
            pub fn chart_visible(&self) -> bool {
                self.chart_visible
            }
            pub fn value_visible(&self) -> bool {
                self.value_visible
            }
            pub fn label_visible(&self) -> bool {
                self.label_visible
            }
            pub fn icon_visible(&self) -> bool {
                self.icon_visible
            }
            pub fn show_chart(&mut self, visible: bool) {
                self.chart_visible = visible;
            }
            pub fn show_value(&mut self, visible: bool) {
                self.value_visible = visible;
            }
            pub fn show_label(&mut self, visible: bool) {
                self.label_visible = visible;
            }
            pub fn show_icon(&mut self, visible: bool) {
                self.icon_visible = visible;
            }
            pub fn colors(&self) -> &ChartColors {
                self.colors.get(self.chart)
            }
            pub fn value_style(&self, variant: ColorVariant) -> cosmic::theme::Text {
                value_style(
                    self.use_graph_colors,
                    self.colors().get_color(variant, ThemeMode::current()),
                )
            }
            pub fn colors_mut(&mut self) -> &mut ChartColors {
                self.colors.get_mut(self.chart)
            }
        }
    };
}

make_config!(CpuConfig {
    pub no_decimals: bool,
    pub bar_width: u16,
    pub bar_spacing: u16,
});

impl Default for CpuConfig {
    fn default() -> Self {
        Self {
            chart_visible: true,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Ring,
            colors: Colors::new(DeviceKind::Cpu),
            no_decimals: false,
            bar_width: 4,
            bar_spacing: 1,
        }
    }
}

make_config!(CpuTempConfig {
    pub unit: TempUnit,
    pub min_temp: f64,
});

impl Default for CpuTempConfig {
    fn default() -> Self {
        Self {
            chart_visible: false,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Heat,
            colors: Colors::new(DeviceKind::CpuTemp),
            unit: TempUnit::Celsius,
            min_temp: 0.0,
        }
    }
}

make_config!(SystemLoadConfig {});

impl Default for SystemLoadConfig {
    fn default() -> Self {
        Self {
            chart_visible: false,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Line,
            colors: Colors::new(DeviceKind::SystemLoad),
        }
    }
}

make_config!(MemoryConfig {
    pub percentage: bool,
    pub show_allocated: bool,
    pub stack_values: bool,
});

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            chart_visible: true,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Ring,
            colors: Colors::new(DeviceKind::Memory),
            percentage: false,
            show_allocated: false,
            stack_values: false, // future use
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum NetworkVariant {
    Download,
    Upload,
    Combined,
}

make_config!(NetworkConfig {
    pub adaptive: bool,
    pub bandwidth: u64,
    pub unit: Option<usize>,
    pub variant: NetworkVariant,
    pub show_bytes: bool,
    /// None monitors all interfaces; an empty selection monitors none.
    pub interfaces: Option<Vec<String>>,
});

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            chart_visible: true,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Line,
            colors: Colors::new(DeviceKind::Network(NetworkVariant::Combined)),
            adaptive: true,
            bandwidth: 62_500_000,
            unit: Some(0),
            variant: NetworkVariant::Combined,
            show_bytes: false,
            interfaces: None,
        }
    }
}

/// Replies the ping jitter may be computed over.
pub const PING_WINDOW_RANGE: (u16, u16) = (5, 120);

make_config!(PingConfig {
    /// Name or IPv4 address the echo requests are sent to.
    pub host: String,
    /// The interface to probe through: `None` follows the default route.
    pub interface: Option<String>,
    /// Newest replies the jitter is computed over.
    pub window: u16,
});

impl Default for PingConfig {
    fn default() -> Self {
        Self {
            chart_visible: false,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Line,
            colors: Colors::new(DeviceKind::Ping),
            host: "google.com".to_owned(),
            interface: None,
            window: 20,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum DisksVariant {
    Write,
    Read,
    Combined,
}

make_config!(DisksConfig {
    pub variant: DisksVariant,
});

impl Default for DisksConfig {
    fn default() -> Self {
        Self {
            chart_visible: false,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Line,
            colors: Colors::new(DeviceKind::Disks(DisksVariant::Combined)),
            variant: DisksVariant::Combined,
        }
    }
}

make_config!(GpuUsageConfig {});

impl Default for GpuUsageConfig {
    fn default() -> Self {
        Self {
            chart_visible: true,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Ring,
            colors: Colors::new(DeviceKind::Gpu),
        }
    }
}

make_config!(GpuVramConfig {});

impl Default for GpuVramConfig {
    fn default() -> Self {
        Self {
            chart_visible: true,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Ring,
            colors: Colors::new(DeviceKind::Vram),
        }
    }
}

make_config!(GpuTempConfig {
        pub unit: TempUnit,
        pub min_temp: f64,
});

impl Default for GpuTempConfig {
    fn default() -> Self {
        Self {
            chart_visible: false,
            value_visible: false,
            label_visible: false,
            icon_visible: false,
            use_graph_colors: false,
            chart: ChartKind::Ring,
            colors: Colors::new(DeviceKind::GpuTemp),
            unit: TempUnit::Celsius,
            min_temp: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, CosmicConfigEntry, PartialEq)]
#[version = 1]
pub struct GpuConfig {
    pub usage: GpuUsageConfig,
    pub vram: GpuVramConfig,
    pub temp: GpuTempConfig,
    pub pause_on_battery: bool,
    pub stack_values: bool,
}

impl GpuConfig {
    pub fn is_visible(&self) -> bool {
        self.usage.visible() || self.vram.visible() || self.temp.visible()
    }
}

impl Default for GpuConfig {
    fn default() -> Self {
        Self {
            usage: GpuUsageConfig::default(),
            vram: GpuVramConfig::default(),
            temp: GpuTempConfig::default(),
            pause_on_battery: true,
            stack_values: true,
        }
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
pub enum ContentType {
    CpuUsage,
    CpuTemp,
    SystemLoad,
    MemoryUsage,
    NetworkUsage,
    Ping,
    DiskUsage,
    GpuInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize, CosmicConfigEntry, PartialEq, Eq)]
#[version = 1]
pub struct ContentOrder {
    pub order: Vec<ContentType>,
}

impl Default for ContentOrder {
    fn default() -> Self {
        Self {
            order: vec![
                ContentType::CpuUsage,
                ContentType::CpuTemp,
                ContentType::SystemLoad,
                ContentType::MemoryUsage,
                ContentType::NetworkUsage,
                ContentType::DiskUsage,
                ContentType::GpuInfo,
                ContentType::Ping,
            ],
        }
    }
}

impl ContentOrder {
    /// Make newly introduced sensors available without changing the user's order.
    pub fn include_missing(&mut self) {
        for content in Self::default().order {
            if !self.order.contains(&content) {
                self.order.push(content);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, CosmicConfigEntry, PartialEq)]
#[version = 1]
pub struct MinimonConfig {
    pub refresh_rate: u32,
    pub value_size_default: u16,
    pub monospace_values: bool,

    pub cpu: CpuConfig,
    pub cputemp: CpuTempConfig,
    pub memory: MemoryConfig,
    #[serde(default)]
    pub systemload: SystemLoadConfig,

    #[serde(default)]
    pub ping: PingConfig,

    pub network1: NetworkConfig,
    pub network2: NetworkConfig,

    pub disks1: DisksConfig,
    pub disks2: DisksConfig,

    pub gpus: HashMap<String, GpuConfig>,

    pub sysmon: Option<String>,

    pub panel_spacing: u16,

    pub content_order: ContentOrder,
}

impl Default for MinimonConfig {
    fn default() -> Self {
        Self {
            refresh_rate: 1000,
            value_size_default: 11,
            monospace_values: false,
            cpu: CpuConfig::default(),
            cputemp: CpuTempConfig::default(),
            memory: MemoryConfig::default(),
            systemload: SystemLoadConfig::default(),
            ping: PingConfig::default(),
            network1: NetworkConfig {
                variant: NetworkVariant::Combined,
                ..Default::default()
            },
            network2: NetworkConfig {
                variant: NetworkVariant::Upload,
                ..Default::default()
            },
            disks1: DisksConfig {
                variant: DisksVariant::Combined,
                ..Default::default()
            },
            disks2: DisksConfig {
                variant: DisksVariant::Read,
                ..Default::default()
            },
            gpus: HashMap::new(),
            sysmon: None,
            panel_spacing: 3, // Slider setting for cosmic.space_xs()
            content_order: ContentOrder::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_configs_default_to_theme_colors_and_system_load_keeps_its_choice() {
        use serde::de::value::{Error, MapDeserializer};
        macro_rules! check_default {
            ($($config:ty),+) => { $(
                let empty = MapDeserializer::<_, Error>::new(std::iter::empty::<(&str, bool)>());
                let config = <$config>::deserialize(empty).unwrap();
                assert!(!config.use_graph_colors);
            )+ };
        }
        check_default!(
            CpuConfig,
            CpuTempConfig,
            SystemLoadConfig,
            MemoryConfig,
            NetworkConfig,
            PingConfig,
            DisksConfig,
            GpuUsageConfig,
            GpuVramConfig,
            GpuTempConfig
        );
        let saved = MapDeserializer::<_, Error>::new([("use_graph_colors", true)].into_iter());
        assert!(
            SystemLoadConfig::deserialize(saved)
                .unwrap()
                .use_graph_colors
        );
    }

    #[test]
    fn value_colors_use_selected_series_without_fill_transparency() {
        let mut config = MemoryConfig::default();
        assert!(matches!(
            config.value_style(ColorVariant::Graph1),
            cosmic::theme::Text::Default
        ));
        config.use_graph_colors = true;
        for kind in [ChartKind::Ring, ChartKind::Line] {
            config.chart = kind;
            config.colors_mut().for_theme_mut(ThemeMode::Dark).graph1 = Srgba::new(10, 20, 30, 40);
            config.colors_mut().for_theme_mut(ThemeMode::Dark).graph3 = Srgba::new(50, 60, 70, 80);
            for (series, expected) in [
                (ColorVariant::Graph1, (10, 20, 30)),
                (ColorVariant::Graph3, (50, 60, 70)),
            ] {
                let cosmic::theme::Text::Color(actual) = config.value_style(series) else {
                    panic!("expected graph color")
                };
                assert_eq!(
                    actual,
                    cosmic::iced::Color::from_rgb8(expected.0, expected.1, expected.2)
                );
            }
        }
    }

    #[test]
    fn vertical_bars_share_the_line_colors() {
        // The bar chart fills its bars from the line chart's color slots, so
        // picking colors for one paints the other, and a config saved before
        // the bar chart existed already has the colors it needs.
        let mut colors = Colors::new(DeviceKind::Memory);
        colors.get_mut(ChartKind::VerticalBar).for_theme_mut(ThemeMode::Dark).graph1 = Srgba::new(1, 2, 3, 4);
        assert_eq!(colors.get(ChartKind::Line).for_theme(ThemeMode::Dark).graph1, Srgba::new(1, 2, 3, 4));
        assert_eq!(
            ChartColors::new(DeviceKind::Cpu, ChartKind::VerticalBar).for_theme(ThemeMode::Dark).graph1,
            ChartColors::new(DeviceKind::Cpu, ChartKind::Line).for_theme(ThemeMode::Dark).graph1
        );
    }

    #[test]
    fn upgrading_content_order_preserves_custom_positions_and_is_idempotent() {
        let original = vec![
            ContentType::GpuInfo,
            ContentType::DiskUsage,
            ContentType::Ping,
            ContentType::NetworkUsage,
            ContentType::MemoryUsage,
            ContentType::CpuTemp,
            ContentType::CpuUsage,
        ];
        let mut order = ContentOrder {
            order: original.clone(),
        };
        order.include_missing();
        order.include_missing();
        assert_eq!(&order.order[..original.len()], original.as_slice());
        assert_eq!(order.order.last(), Some(&ContentType::SystemLoad));
        assert_eq!(order.order.len(), original.len() + 1);
    }

    #[test]
    fn upgrading_content_order_keeps_an_existing_system_load_position() {
        let mut order = ContentOrder::default();
        order.order.reverse();
        let original = order.clone();
        order.include_missing();
        assert_eq!(order, original);
    }
    #[test]
    fn upgrading_content_order_appends_all_missing_sensors_in_default_order() {
        let mut order = ContentOrder {
            order: vec![ContentType::GpuInfo],
        };
        let expected = std::iter::once(ContentType::GpuInfo)
            .chain(
                ContentOrder::default()
                    .order
                    .into_iter()
                    .filter(|kind| *kind != ContentType::GpuInfo),
            )
            .collect::<Vec<_>>();
        order.include_missing();
        order.include_missing();
        assert_eq!(order.order, expected);
    }
}
