//! Settings sidebar: header, tabs, and every section.
//! Built from the shared theme tokens in `crate::theme`;
//! all actions flow back through `super::Message`.

use super::*;
#[allow(unused_imports)]
use iced::widget::column;
use crate::theme::{app_button_style, app_pick_style, app_slider_style, card_style};

/// Label above a full-width control (pickers in the sidebar):
/// keeps long option labels from wrapping or overflowing.
fn labeled_field<'a>(title: &'static str, control: Element<'a, Message>) -> Element<'a, Message> {
    column![
        text(title)
            .size(12)
            .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
        control
    ]
    .spacing(SP_XS)
    .width(Length::Fill)
    .into()
}

fn divider() -> Element<'static, Message> {
    container(Space::new().height(1))
        .style(|_| container::Style {
            background: Some(iced::Background::Color(sp_color(
                SP_BORDER.0, SP_BORDER.1, SP_BORDER.2,
            ))),
            ..container::Style::default()
        })
        .height(1)
        .into()
}


pub(super) fn phosphor_icon(cp: char, size: f32, color: Color) -> iced::widget::Text<'static, Theme, Renderer> {
    text(cp.to_string())
        .size(size)
        .font(iced::Font {
            family: iced::font::Family::Name("Phosphor"),
            ..iced::Font::default()
        })
        .color(color)
}


fn icon_badge(cp: char) -> Element<'static, Message> {
    container(phosphor_icon(cp, 20.0, sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2)))
        .padding([7, 9])
        .style(|_| container::Style {
            background: Some(iced::Background::Color(Color::from_rgba8(
                SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2, 0.16,
            ))),
            border: iced::Border::default().rounded(10),
            ..container::Style::default()
        })
        .into()
}


fn section_card<'a>(
    glyph: char,
    title: &'static str,
    subtitle: &'static str,
    content: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let muted = sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2);
    let lavender = sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2);
    container(
        column![
            row![
                container(phosphor_icon(glyph, 20.0, lavender))
                    .padding([7, 9])
                    .style(|_| container::Style {
                        background: Some(iced::Background::Color(Color::from_rgba8(
                            SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2, 0.16,
                        ))),
                        border: iced::Border::default().rounded(10),
                        ..container::Style::default()
                    }),
                column![
                    text(title).size(16).font(semibold()),
                    text(subtitle).size(12).color(muted),
                ]
                .spacing(2),
            ]
            .spacing(12),
            column(content).spacing(12),
        ]
        .spacing(14),
    )
    .padding(16)
    .style(|_| card_style())
    .width(Length::Fill)
    .into()
}



pub(super) fn sidebar<'a>(state: &'a AppState) -> container::Container<'a, Message> {
    let profile = state.current_profile();
    let profile_labels: Vec<String> = state.profiles.iter().map(profile_label).collect();
    let voice_labels: Vec<String> = profile.voices.iter().map(voice_label).collect();
    let selected_profile = profile_labels.get(state.profile_idx).cloned();
    let selected_voice = profile.voices.get(state.voice_idx).map(voice_label);
    // Phosphor icon glyphs (private-use codepoints).
    const I_GEARN: char = '\u{e270}';
    const I_X: char = '\u{e4f6}';
    const I_SLIDERS: char = '\u{e434}';
    const I_BOLT: char = '\u{e2de}';
    const I_CPU: char = '\u{e610}';
    const I_SPEAKER: char = '\u{e44a}';
    const I_SPEAKER_LOW: char = '\u{e44c}';
    const I_CHAT: char = '\u{e16e}';
    const I_MIC: char = '\u{e326}';
    const I_DOWNLOAD: char = '\u{e20c}';
    const I_SHIELD: char = '\u{e40c}';
    const I_PLAY: char = '\u{e3d0}';
    const I_CARED: char = '\u{e13a}';
    const I_CUBE: char = '\u{e1da}';
    const I_WAVE: char = '\u{e802}';
    const I_BOOK: char = '\u{e8f2}';
    const I_GAUGE: char = '\u{e628}';
    const I_STOP: char = '\u{e46c}';

    let icon = |cp: char, size: f32, color: Color| {
        text(cp.to_string())
            .size(size)
            .font(iced::Font {
                family: iced::font::Family::Name("Phosphor"),
                ..iced::Font::default()
            })
            .color(color)
    };
    let purple = sp_color(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2);
    let lavender = sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2);
    let muted = sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2);
    let _ = lavender;
    let tab_button = |label: &'static str,
                      glyph: char,
                      active: bool,
                      msg: Message| {
        button(
            row![
                Space::new().width(Length::Fill),
                icon(glyph, 16.0, if active { Color::WHITE } else { muted }),
                text(label).size(14).font(semibold()).color(if active {
                    Color::WHITE
                } else {
                    muted
                }),
                Space::new().width(Length::Fill),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        )
        .width(Length::Fill)
        .padding([10, 12])
        .style(move |_, _status| iced::widget::button::Style {
            background: Some(iced::Background::Color(if active {
                purple
            } else {
                Color::TRANSPARENT
            })),
            text_color: if active { Color::WHITE } else { muted },
            border: iced::Border::default().rounded(10),
            shadow: iced::Shadow::default(),
            snap: true,
        })
        .on_press(msg)
    };

    let llm_labels: Vec<String> = state.llm_files.iter().map(|f| llm_label(f)).collect();
    let input_labels = device_labels("Default Microphone", &state.input_names);
    let output_labels = device_labels("Default Speakers", &state.output_names);

    let mut content: Vec<Element<'_, Message>> = Vec::new();
    if state.settings_tab == 0 {
        // ---------- AI Model ----------
        content.push(section_card(
            I_CPU,
            "AI Model",
            "Choose your models",
            vec![
                row![
                    labeled_field(
                        "LLM Model",
                        pick_list(
                            llm_labels.clone(),
                            llm_labels.get(state.llm_idx).cloned(),
                            Message::LlmChosen,
                        )
                        .style(app_pick_style).padding([10, 12]).text_size(13)
                        .width(Length::Fill)
                        .into(),
                    ),
                    labeled_field(
                        "TTS Model",
                        pick_list(profile_labels, selected_profile, Message::ProfileChosen)
                            .style(app_pick_style).padding([10, 12]).text_size(13)
                            .width(Length::Fill)
                            .into(),
                    ),
                ]
                .spacing(12)
                .into(),
            ],
        ));
        // ---------- Voice ----------
        content.push(section_card(
            I_SPEAKER,
            "Voice",
            "Select a voice and adjust volume",
            vec![
                row![
                    labeled_field(
                        "Voice",
                        pick_list(voice_labels, selected_voice, Message::VoiceChosen)
                            .style(app_pick_style).padding([10, 12]).text_size(13)
                            .width(Length::Fill)
                            .into(),
                    ),
                    button(
                        row![
                            icon(
                                if state.previewing { I_STOP } else { I_PLAY },
                                14.0,
                                Color::WHITE,
                            ),
                            text(if state.previewing {
                                "Stop preview"
                            } else {
                                "Preview"
                            })
                            .size(14)
                            .color(Color::WHITE),
                        ]
                        .spacing(8),
                    )
                    .style(app_button_style)
                    .on_press(if state.previewing {
                        Message::StopPreview
                    } else {
                        Message::PreviewVoice
                    }),
                ]
                .spacing(12)
                .align_y(iced::Alignment::End)
                .into(),
                row![
                    icon(I_SPEAKER_LOW, 18.0, muted),
                    slider(0.0f32..=100.0f32, state.volume as f32, Message::VolumeChanged)
                        .step(1.0f32)
                        .style(app_slider_style),
                    text(format!("{}%", state.volume)).size(13),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .into(),
            ],
        ));
        // ---------- Conversation ----------
        content.push(section_card(
            I_CHAT,
            "Conversation",
            "Conversation behavior",
            vec![
                labeled_field(
                    "Mode",
                    pick_list(
                        MODE_LABELS.iter().map(|l| l.to_string()).collect::<Vec<_>>(),
                        Some(MODE_LABELS[state.mode_idx].to_string()),
                        Message::ModeChosen,
                    )
                    .style(app_pick_style).padding([10, 12]).text_size(13)
                    .width(Length::Fill)
                    .into(),
                ),
                column![
                    checkbox(state.auto_listen)
                        .label("Auto-listen after reply")
                        .on_toggle(Message::AutoListenChanged),
                    text("Automatically start listening after the AI finishes speaking.")
                        .size(12)
                        .color(muted),
                ]
                .spacing(4)
                .into(),
            ],
        ));
        // ---------- Performance ----------
        let rtf_v = profile
            .rtf_vulkan
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "-".to_string());
        let rtf_c = profile
            .rtf_cpu
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "-".to_string());
        let backend_picker: Element<'_, Message> = pick_list(
            vec![backend_label(0), backend_label(1)],
            Some(backend_label(state.backend_idx)),
            Message::BackendChosen,
        )
        .style(app_pick_style)
        .padding([10, 12])
        .text_size(13)
        .width(Length::Fill)
        .into();
        let mut perf_content: Vec<Element<'_, Message>> = vec![
            labeled_field("Backend", backend_picker),
            row![
                text("●").size(10).color(sp_color(SP_GREEN.0, SP_GREEN.1, SP_GREEN.2)),
                text(format!("RTF {rtf_v} Vulkan · {rtf_c} CPU"))
                    .size(12)
                    .color(muted),
            ]
            .spacing(8)
            .into(),
        ];
        if state.pending_backend.is_some() {
            perf_content.push(
                row![
                    text("Switch backend? Engines reload.").size(12).color(muted),
                    Space::new().width(Length::Fill),
                    button("No")
                        .style(app_button_style)
                        .on_press(Message::BackendConfirmNo),
                    button("Yes")
                        .style(crate::theme::primary_button_style)
                        .on_press(Message::BackendConfirmYes),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        content.push(section_card(
            I_BOLT,
            "Performance",
            "Optimize for your device",
            perf_content,
        ));
        // ---------- Audio ----------
        let input_picker: Element<'_, Message> = pick_list(
            input_labels.clone(),
            input_labels.get(state.input_idx).cloned(),
            Message::InputChosen,
        )
        .style(app_pick_style)
        .padding([10, 12])
        .text_size(13)
        .width(Length::Fill)
        .into();
        let output_picker: Element<'_, Message> = pick_list(
            output_labels.clone(),
            output_labels.get(state.output_idx).cloned(),
            Message::OutputChosen,
        )
        .style(app_pick_style)
        .padding([10, 12])
        .text_size(13)
        .width(Length::Fill)
        .into();
        content.push(section_card(
            I_MIC,
            "Audio",
            "Devices and input settings",
            vec![
                labeled_field("Input Device", input_picker),
                labeled_field("Output Device", output_picker),
                row![
                    button(
                        row![
                            icon(I_WAVE, 16.0, lavender),
                            text(if state.mic_on { "Stop test" } else { "Mic test" })
                                .size(13),
                        ]
                        .spacing(8),
                    )
                    .style(app_button_style)
                    .on_press(Message::ToggleMic)
                    .width(Length::Fill),
                    button(
                        row![
                            icon(I_PLAY, 14.0, lavender),
                            text("Speaker test").size(13),
                        ]
                        .spacing(8),
                    )
                    .style(app_button_style)
                    .on_press(Message::PreviewVoice)
                    .width(Length::Fill),
                ]
                .spacing(12)
                .into(),
            ],
        ));
        // ---------- Downloads ----------
        let voices_installed =
            models_root().join(&profile.model_file).exists();
        let dl_status = if !state.download_status.is_empty() {
            state.download_status.clone()
        } else if voices_installed {
            "~3.4 GiB · Installed".to_string()
        } else {
            "~3.4 GiB · Not installed".to_string()
        };
        content.push(section_card(
            I_DOWNLOAD,
            "Downloads",
            "Manage models and voices",
            vec![
                row![
                    icon_badge(I_CUBE),
                    column![
                        text("Default voices").size(14).font(semibold()),
                        text(dl_status).size(12).color(muted),
                    ]
                    .spacing(2),
                ]
                .spacing(12)
                .into(),
                button(
                    row![
                        icon(I_DOWNLOAD, 15.0, Color::WHITE),
                        text("Download").size(13).color(Color::WHITE),
                    ]
                    .spacing(8),
                )
                .style(|_, _status| iced::widget::button::Style {
                    background: Some(iced::Background::Gradient(
                        iced::gradient::Gradient::Linear(
                            iced::gradient::Linear::new(iced::Radians::PI / 4.0)
                                .add_stop(
                                    0.0,
                                    sp_color(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2),
                                )
                                .add_stop(1.0, sp_color(SP_BLUE.0, SP_BLUE.1, SP_BLUE.2)),
                        ),
                    )),
                    text_color: Color::WHITE,
                    border: iced::Border::default().rounded(10),
                    shadow: iced::Shadow::default(),
                    snap: true,
                })
                .padding([11, 16])
                .width(Length::Fill)
                .on_press(Message::DownloadModels)
                .into(),
            ],
        ));
        // ---------- Local processing ----------
        content.push(
            button(
                row![
                    container(icon(I_SHIELD, 22.0, sp_color(SP_GREEN.0, SP_GREEN.1, SP_GREEN.2)))
                        .padding([7, 9])
                        .style(|_| container::Style {
                            background: Some(iced::Background::Color(Color::from_rgba8(
                                SP_GREEN.0, SP_GREEN.1, SP_GREEN.2, 0.16,
                            ))),
                            border: iced::Border::default().rounded(10),
                            ..container::Style::default()
                        }),
                    column![
                        text("Local Processing").size(15).font(semibold()),
                        text("Your data stays on this device.")
                            .size(12)
                            .color(muted),
                    ]
                    .spacing(2),
                    Space::new().width(Length::Fill),
                    icon(I_CARED, 18.0, muted),
                ]
                .spacing(12)
                .align_y(iced::Alignment::Center),
            )
            .style(|_, _status| iced::widget::button::Style {
                background: Some(iced::Background::Color(sp_color(
                    SP_SURFACE.0, SP_SURFACE.1, SP_SURFACE.2,
                ))),
                text_color: sp_color(241, 240, 250),
                border: iced::Border::default()
                    .rounded(16)
                    .color(sp_color(SP_BORDER.0, SP_BORDER.1, SP_BORDER.2))
                    .width(1),
                shadow: iced::Shadow::default(),
                snap: true,
            })
            .padding(16)
            .width(Length::Fill)
            .on_press(Message::LocalInfoPressed)
            .into(),
        );
    } else {
        // ---------- Advanced tab ----------
        let turn_count = state
            .transcript
            .iter()
            .filter(|l| matches!(l, Line::User(..)))
            .count();
        let tip_count = state
            .transcript
            .iter()
            .filter(|l| matches!(l, Line::Correction(..)))
            .count();
        content.push(section_card(
            I_GAUGE,
            "Sampling",
            "Language model generation",
            vec![
                row![
                    text("Temperature").size(13),
                    slider(0.0f32..=2.0f32, state.temperature, Message::TemperatureChanged)
                        .step(0.05)
                        .style(app_slider_style),
                    text(format!("{:.2}", state.temperature)).size(13),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .into(),
                row![
                    text("Top-K").size(13),
                    slider(1.0f32..=200.0f32, state.top_k as f32, Message::TopKChanged)
                        .step(1.0)
                        .style(app_slider_style),
                    text(format!("{}", state.top_k)).size(13),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .into(),
                labeled_field(
                    "Context length",
                    pick_list(
                        vec!["2048".to_string(), "4096".to_string(), "8192".to_string()],
                        Some(state.ctx_len.to_string()),
                        Message::CtxLenChosen,
                    )
                    .style(app_pick_style).padding([10, 12]).text_size(13)
                    .width(Length::Fill)
                    .into(),
                ),
            ],
        ));
        content.push(section_card(
            I_SLIDERS,
            "Debug",
            "Diagnostics",
            vec![
                column![
                    checkbox(state.debug_logging)
                        .label("Log turns and engine loads")
                        .on_toggle(Message::DebugLoggingChanged),
                    text(format!("Models folder: {}", models_root().display()))
                        .size(12)
                        .color(muted),
                ]
                .spacing(4)
                .into(),
            ],
        ));
        let tiny_ready = models_root().join("tinyasr-en-ru-uk.tzf.gz").exists();
        let asr_note = if state.asr_engine_idx == 1 {
            if tiny_ready {
                "TinyASR model downloaded and ready."
            } else {
                "Downloads the 35 MB TinyASR model on select."
            }
        } else {
            "Moonshine comes with the default voices download."
        };
        content.push(section_card(
            I_WAVE,
            "Speech recognition",
            "How your voice becomes text",
            vec![
                labeled_field(
                    "Engine",
                    pick_list(
                        vec![
                            "Moonshine (GPU/CPU)".to_string(),
                            "TinyASR (CPU, 35 MB)".to_string(),
                        ],
                        Some(
                            if state.asr_engine_idx == 1 {
                                "TinyASR (CPU, 35 MB)".to_string()
                            } else {
                                "Moonshine (GPU/CPU)".to_string()
                            },
                        ),
                        Message::AsrChosen,
                    )
                    .style(app_pick_style)
                    .padding([10, 12])
                    .text_size(13)
                    .width(Length::Fill)
                    .into(),
                ),
                text(asr_note).size(12).color(muted).into(),
            ],
        ));
        content.push(section_card(
            I_GAUGE,
            "Session",
            "This conversation so far",
            vec![text(format!("{turn_count} turns · {tip_count} tips"))
                .size(14)
                .into()],
        ));
        let mut vocab_content: Vec<Element<'_, Message>> = Vec::new();
        if state.vocab.is_empty() {
            vocab_content.push(
                text("No words yet.").size(12).color(muted).into(),
            );
        } else {
            for word in state.vocab.iter().rev().take(12) {
                vocab_content.push(
                    text(word.as_str())
                        .size(13)
                        .color(lavender)
                        .into(),
                );
            }
        }
        content.push(section_card(
            I_BOOK,
            "Vocabulary",
            "Words from gentle corrections",
            vocab_content,
        ));
        content.push(section_card(
            I_DOWNLOAD,
            "History",
            "Saved conversations",
            {
                let mut items: Vec<Element<'_, Message>> = Vec::new();
                if state.history_files.is_empty() {
                    items.push(text("No saved conversations yet.").size(12).color(muted).into());
                } else {
                    for name in state.history_files.iter().take(6) {
                        items.push(
                            button(text(name.as_str()).size(12))
                                .style(app_button_style)
                                .on_press(Message::LoadHistory(name.clone()))
                                .width(Length::Fill)
                                .into(),
                        );
                    }
                }
                items
            },
        ));
    }

    let mut side: Vec<Element<'_, Message>> = Vec::new();
    side.push(
        row![
            container(icon(I_GEARN, 22.0, lavender))
                .padding([8, 10])
                .style(|_| container::Style {
                    background: Some(iced::Background::Color(sp_color(
                        SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2,
                    ))),
                    border: iced::Border::default().rounded(50),
                    ..container::Style::default()
                }),
            text("Settings").size(20).font(semibold()),
            Space::new().width(Length::Fill),
            button(icon(I_X, 16.0, muted))
                .style(|_, _status| iced::widget::button::Style {
                    background: None,
                    text_color: sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2),
                    border: iced::Border::default().rounded(8),
                    shadow: iced::Shadow::default(),
                    snap: true,
                })
                .on_press(Message::ToggleSettings),
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center)
        .into(),
    );
    side.push(
        container(
            row![
                tab_button("General", I_SLIDERS, state.settings_tab == 0, Message::SettingsTab(0)),
                tab_button("Advanced", I_BOLT, state.settings_tab == 1, Message::SettingsTab(1)),
            ]
            .spacing(4),
        )
        .padding(4)
        .style(|_| container::Style {
            background: Some(iced::Background::Color(sp_color(
                SP_ELEVATED.0, SP_ELEVATED.1, SP_ELEVATED.2,
            ))),
            border: iced::Border::default().rounded(12),
            ..container::Style::default()
        })
        .into(),
    );
    side.push(
        scrollable(column(content).spacing(14))
            .style(crate::theme::app_scroll_style)
            .height(Length::Fill)
            .into(),
    );
    container(column(side).spacing(SP_MD).padding(SP_MD))
        .style(|_| surface_style())
        .width(340)
        .height(Length::Fill)
}
