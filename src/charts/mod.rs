use crate::config::{ChartColors, ThemeMode};

#[derive(Debug, Clone, Copy)]
pub struct ChartColorsIced {
    pub color1: cosmic::iced::Color,
    pub color2: cosmic::iced::Color,
    pub color3: cosmic::iced::Color,
    pub color4: cosmic::iced::Color,
}

impl ChartColorsIced {
    pub fn from_chart_colors(colors: &ChartColors, mode: ThemeMode) -> Self {
        fn to_iced_color(srgba: cosmic::cosmic_theme::palette::Srgba<u8>) -> cosmic::iced::Color {
            cosmic::iced::Color {
                r: srgba.color.red as f32 / 255.0,
                g: srgba.color.green as f32 / 255.0,
                b: srgba.color.blue as f32 / 255.0,
                a: srgba.alpha as f32 / 255.0,
            }
        }

        let theme_colors = colors.for_theme(mode);
        ChartColorsIced {
            color1: to_iced_color(theme_colors.graph1),
            color2: to_iced_color(theme_colors.graph2),
            color3: to_iced_color(theme_colors.graph3),
            color4: to_iced_color(theme_colors.background),
        }
    }
}

pub mod ring;
pub mod heat;
pub mod line;