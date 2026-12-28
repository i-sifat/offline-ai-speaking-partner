//! Centralized design tokens and shared widget styles.
//! Every color, radius, and spacing value in the UI comes from
//! here so the whole app can be re-skinned from one file.

use iced::widget::{button, container, pick_list, scrollable, slider};
use iced::{Background, Border, Color, Theme};

pub const BACKGROUND: Color = Color::from_rgb8(0x10, 0x11, 0x1B);
pub const SURFACE: Color = Color::from_rgb8(0x17, 0x18, 0x27);
pub const CARD: Color = Color::from_rgb8(0x1B, 0x1B, 0x2D);
pub const INPUT: Color = Color::from_rgb8(0x25, 0x25, 0x3B);
pub const INPUT_HOVER: Color = Color::from_rgb8(0x34, 0x34, 0x54);
pub const PRIMARY: Color = Color::from_rgb8(0x79, 0x57, 0xF5);
pub const BLUE: Color = Color::from_rgb8(0x39, 0x8B, 0xFF);
pub const TEXT: Color = Color::from_rgb8(0xF1, 0xF0, 0xFA);
pub const MUTED: Color = Color::from_rgb8(0xA3, 0xA3, 0xBA);
pub const BORDER: Color = Color::from_rgb8(0x30, 0x30, 0x47);
pub const SUCCESS: Color = Color::from_rgb8(0x35, 0xD6, 0x9A);
pub const WARNING: Color = Color::from_rgb8(0xF6, 0xC9, 0x72);
pub const DANGER: Color = Color::from_rgb8(0xF1, 0x6B, 0x78);
pub const LAVENDER: Color = Color::from_rgb8(0xA9, 0x9A, 0xFF);

/// Spacing rhythm (8pt grid).
pub const XS: f32 = 4.0;
pub const SM: f32 = 8.0;
pub const MD: f32 = 12.0;
pub const LG: f32 = 16.0;
pub const XL: f32 = 24.0;
pub const XXL: f32 = 32.0;

pub const PANEL_PADDING: f32 = XL;
pub const CARD_PADDING: f32 = XL - 2.0;
pub const PANEL_RADIUS: f32 = 22.0;
pub const CARD_RADIUS: f32 = 18.0;
pub const INPUT_RADIUS: f32 = 12.0;
pub const BUTTON_RADIUS: f32 = 12.0;

pub fn panel_style() -> container::Style {
    container::Style {
        background: Some(Background::Color(SURFACE)),
        text_color: Some(TEXT),
        border: Border::default().rounded(PANEL_RADIUS).color(BORDER).width(1),
        ..container::Style::default()
    }
}

pub fn card_style() -> container::Style {
    container::Style {
        background: Some(Background::Color(CARD)),
        text_color: Some(TEXT),
        border: Border::default().rounded(CARD_RADIUS).color(BORDER).width(1),
        ..container::Style::default()
    }
}

pub fn app_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => INPUT_HOVER,
        button::Status::Pressed | button::Status::Disabled => SURFACE,
        button::Status::Active => INPUT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TEXT,
        border: Border::default().rounded(BUTTON_RADIUS).color(BORDER).width(1),
        shadow: iced::Shadow::default(),
        snap: true,
    }
}

pub fn app_pick_style(
    _theme: &Theme,
    _status: pick_list::Status,
) -> pick_list::Style {
    pick_list::Style {
        text_color: TEXT,
        placeholder_color: MUTED,
        handle_color: LAVENDER,
        background: Background::Color(INPUT),
        border: Border::default().rounded(INPUT_RADIUS).color(BORDER).width(1),
    }
}

pub fn app_slider_style(
    _theme: &Theme,
    _status: slider::Status,
) -> slider::Style {
    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                Background::Color(PRIMARY),
                Background::Color(INPUT),
            ),
            width: 6.0,
            border: Border::default().rounded(3),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 9.0 },
            background: Background::Color(Color::WHITE),
            border_width: 2.0,
            border_color: PRIMARY,
        },
    }
}

/// Purple-to-blue gradient used by primary actions (Talk,
/// Download). Hover lifts, pressed dims (Phase E states).
pub fn primary_button_style(
    _theme: &Theme,
    status: button::Status,
) -> button::Style {
    let (lift, dim) = match status {
        button::Status::Hovered => (0.18f32, 1.0f32),
        button::Status::Pressed => (0.0, 0.82),
        _ => (0.0, 1.0),
    };
    let adj = |c: Color| {
        let f = |v: f32| (v * dim + (1.0 - v) * lift).clamp(0.0, 1.0);
        Color::from_rgb(f(c.r), f(c.g), f(c.b))
    };
    button::Style {
        background: Some(Background::Gradient(
            iced::gradient::Gradient::Linear(
                iced::gradient::Linear::new(iced::Radians::PI / 4.0)
                    .add_stop(0.0, adj(PRIMARY))
                    .add_stop(1.0, adj(BLUE)),
            ),
        )),
        text_color: Color::WHITE,
        border: Border::default().rounded(50),
        shadow: iced::Shadow {
            color: Color::from_rgba8(0x79, 0x57, 0xF5, 0.35),
            offset: iced::Vector::new(0.0, 4.0),
            blur_radius: 18.0,
        },
        snap: true,
    }
}

/// Thin, quiet scrollbar for the sidebar and transcript:
/// no rail background, small rounded thumb.
pub fn app_scroll_style(
    _theme: &Theme,
    _status: scrollable::Status,
) -> scrollable::Style {
    let rail = scrollable::Rail {
        background: None,
        border: Border::default().rounded(3),
        scroller: scrollable::Scroller {
            background: Background::Color(INPUT_HOVER),
            border: Border::default().rounded(3),
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: scrollable::Rail {
            background: None,
            border: Border::default().rounded(3),
            scroller: scrollable::Scroller {
                background: Background::Color(Color::TRANSPARENT),
                border: Border::default().rounded(3),
            },
        },
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            shadow: iced::Shadow::default(),
            icon: MUTED,
        },
    }
}
