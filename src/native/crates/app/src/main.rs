mod theme;

use cleanchannel_audio::{AudioDevice, AudioEngine};
use cleanchannel_automation::Automation;
use cleanchannel_core::{Channel, ChannelSettings, Core, EqSettings, Profile, Snapshot};
use gpui::{
    canvas, div, point, prelude::*, px, quad, rgb, size, transparent_black, AnyElement, App,
    Bounds, ClickEvent, Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    SharedString, Window, WindowBounds, WindowOptions,
};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Dashboard,
    Channels,
    Devices,
    Profiles,
    Settings,
}

impl Page {
    const ALL: [Page; 5] = [
        Self::Dashboard,
        Self::Channels,
        Self::Devices,
        Self::Profiles,
        Self::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Channels => "Channels",
            Self::Devices => "Devices",
            Self::Profiles => "Profiles",
            Self::Settings => "Settings",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Dashboard => "◈",
            Self::Channels => "≋",
            Self::Devices => "◎",
            Self::Profiles => "✦",
            Self::Settings => "⚙",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Dashboard => "Your mixer at a glance",
            Self::Channels => "Volume, output route, and EQ for every channel",
            Self::Devices => "Physical outputs, microphones, and preview",
            Self::Profiles => "One-click EQ and automatic focus profiles",
            Self::Settings => "Shortcuts, local control, and host status",
        }
    }
}

#[derive(Clone, Copy)]
enum ButtonKind {
    Primary,
    Secondary,
    Warn,
    Danger,
    Ghost,
}

struct AppView {
    core: Core,
    audio: Arc<AudioEngine>,
    page: Page,
    devices: Vec<AudioDevice>,
    notice: Option<String>,
}

impl AppView {
    fn new(core: Core, audio: Arc<AudioEngine>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        })
        .detach();
        let devices = audio.devices().unwrap_or_default();
        Self {
            core,
            audio,
            page: Page::Dashboard,
            devices,
            notice: None,
        }
    }

    fn default_output_name(&self) -> String {
        self.devices
            .iter()
            .find(|device| device.direction == "output" && device.is_default)
            .map(|device| device.name.clone())
            .unwrap_or_else(|| "No output detected".into())
    }

    fn device_label(&self, id: Option<&str>) -> String {
        match id {
            None => format!("System default · {}", self.default_output_name()),
            Some(id) => self
                .devices
                .iter()
                .find(|device| device.id == id)
                .map(|device| device.name.clone())
                .unwrap_or_else(|| "Unavailable device".into()),
        }
    }

    fn apply_sound_preset(&mut self, name: &str, low: f32, mid: f32, high: f32) {
        let snapshot = self.core.snapshot();
        let Some(channel) = snapshot.settings.channels.get("sound") else {
            return;
        };
        let mut eq = channel.eq.clone();
        eq.enabled = true;
        eq.low_gain_db = low;
        eq.mid_gain_db = mid;
        eq.high_gain_db = high;
        match self.core.set_eq("sound", eq) {
            Ok(()) => self.notice = Some(format!("Applied “{name}” EQ to Sound.")),
            Err(error) => self.notice = Some(format!("Could not apply preset: {error}")),
        }
    }

    fn save_focus_profile(&mut self) {
        let snapshot = self.core.snapshot();
        let Some(exe) = snapshot.runtime.focused_process.clone() else {
            self.notice =
                Some("Focus an application window first, then click Save focus profile.".into());
            return;
        };
        let stem = exe
            .strip_suffix(".exe")
            .or_else(|| exe.strip_suffix(".EXE"))
            .unwrap_or(&exe);
        let slug: String = stem
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let slug = slug.trim_matches('-');
        if slug.is_empty() {
            self.notice = Some("Could not derive a profile id from the focused process.".into());
            return;
        }
        let id = format!("{slug}-focus");
        let Some(sound) = snapshot.settings.channels.get("sound") else {
            return;
        };
        let mut channels = BTreeMap::new();
        channels.insert(
            "sound".to_string(),
            ChannelSettings {
                volume: sound.volume,
                muted: sound.muted,
                eq: sound.eq.clone(),
                output: sound.output.clone(),
            },
        );
        let profile = Profile {
            id: id.clone(),
            name: format!("{} Focus", capitalize(stem)),
            executable: Some(exe.clone()),
            priority: 10,
            enabled: true,
            channels,
        };
        match self.core.set_profile(profile) {
            Ok(()) => {
                let _ = self.core.activate_profile(&id);
                self.notice = Some(format!(
                    "Saved focus profile for {exe} using the current Sound settings."
                ));
            }
            Err(error) => self.notice = Some(format!("Could not save profile: {error}")),
        }
    }

    fn route_all_to(&mut self, output: Option<String>, label: &str) {
        let ids: Vec<String> = self
            .core
            .snapshot()
            .settings
            .channels
            .keys()
            .cloned()
            .collect();
        let mut failure = None;
        for id in ids {
            if let Err(error) = self.core.set_output(&id, output.clone()) {
                failure = Some(error);
            }
        }
        self.notice = Some(match failure {
            Some(error) => format!("Could not route all channels: {error}"),
            None => format!("All channels now route to {label}."),
        });
    }

    fn sidebar(&self, snapshot: &Snapshot, cx: &mut Context<Self>) -> Div {
        let (status_text, status_color) = if snapshot.runtime.full_off {
            ("Full off — audio paused", theme::WARN)
        } else if snapshot.runtime.full_mute {
            ("All channels muted", theme::WARN)
        } else if snapshot.runtime.audio_available {
            ("Audio engine live", theme::ACCENT)
        } else {
            ("Audio engine offline", theme::WARN)
        };
        div()
            .w(px(232.))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::SIDEBAR))
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_4()
                    .child(
                        div()
                            .w(px(36.))
                            .h(px(36.))
                            .rounded_lg()
                            .bg(rgb(theme::ACCENT))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(theme::ACCENT_DARK))
                                    .child("CC"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child("CleanChannel"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(theme::FAINT))
                                    .child("Native audio mixer"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_3()
                    .children(Page::ALL.into_iter().map(|page| {
                        let active = self.page == page;
                        div()
                            .id(SharedString::from(format!("nav-{}", page.label())))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .bg(rgb(if active {
                                theme::SURFACE_ALT
                            } else {
                                theme::SIDEBAR
                            }))
                            .hover(|style| style.bg(rgb(theme::SURFACE)))
                            .cursor_pointer()
                            .child(div().w(px(4.)).h(px(16.)).rounded_full().bg(rgb(if active {
                                theme::ACCENT
                            } else {
                                theme::SIDEBAR
                            })))
                            .child(
                                div()
                                    .w(px(18.))
                                    .text_sm()
                                    .text_color(rgb(if active {
                                        theme::ACCENT
                                    } else {
                                        theme::MUTED
                                    }))
                                    .child(page.icon()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(if active {
                                        gpui::FontWeight::SEMIBOLD
                                    } else {
                                        gpui::FontWeight::NORMAL
                                    })
                                    .text_color(rgb(if active {
                                        theme::TEXT
                                    } else {
                                        theme::MUTED
                                    }))
                                    .child(page.label()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.page = page;
                                cx.notify();
                            }))
                    })),
            )
            .child(div().flex_1())
            .child(
                div().px_3().pb_4().child(
                    div()
                        .p_4()
                        .rounded_lg()
                        .bg(rgb(theme::SURFACE))
                        .border_1()
                        .border_color(rgb(theme::BORDER))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(8.))
                                        .h(px(8.))
                                        .rounded_full()
                                        .bg(rgb(status_color)),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child(status_text),
                                ),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(theme::MUTED))
                                .child(format!("Out: {}", self.default_output_name())),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(theme::FAINT))
                                .child("Lite mode · physical endpoints"),
                        ),
                ),
            )
    }

    fn top_bar(&self, snapshot: &Snapshot, cx: &mut Context<Self>) -> Div {
        let (status_label, status_fg, status_bg) = if snapshot.runtime.full_off {
            ("FULL OFF", theme::WARN, theme::WARN_SOFT)
        } else if snapshot.runtime.full_mute {
            ("ALL MUTED", theme::WARN, theme::WARN_SOFT)
        } else if snapshot.runtime.audio_available {
            ("AUDIO LIVE", theme::ACCENT, theme::ACCENT_SOFT)
        } else {
            ("AUDIO OFFLINE", theme::WARN, theme::WARN_SOFT)
        };
        let full_mute = snapshot.runtime.full_mute;
        let full_off = snapshot.runtime.full_off;
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_4()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.page.label()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(theme::MUTED))
                            .child(self.page.subtitle()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(rgb(status_bg))
                            .text_color(rgb(status_fg))
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(status_label),
                    )
                    .child(button(
                        "master-mute".into(),
                        if full_mute { "Unmute all" } else { "Mute all" },
                        if full_mute {
                            ButtonKind::Warn
                        } else {
                            ButtonKind::Secondary
                        },
                        cx.listener(move |this, _, _, cx| {
                            let _ = this.core.set_full_mute(!full_mute);
                            cx.notify();
                        }),
                    ))
                    .child(button(
                        "master-off".into(),
                        if full_off {
                            "Restore audio"
                        } else {
                            "Full off"
                        },
                        if full_off {
                            ButtonKind::Danger
                        } else {
                            ButtonKind::Secondary
                        },
                        cx.listener(move |this, _, _, cx| {
                            let _ = this.core.set_full_off(!full_off);
                            cx.notify();
                        }),
                    )),
            )
    }

    fn dashboard_card(
        &self,
        channel: &Channel,
        snapshot: &Snapshot,
        cx: &mut Context<Self>,
    ) -> Div {
        let accent = theme::channel_accent(&channel.id);
        let muted = channel.muted;
        let muted_id = channel.id.clone();
        let tune_id = channel.id.clone();
        let tone_id = channel.id.clone();
        let is_mic = channel.id == "mic";
        let tone_active = snapshot.settings.test_channel.as_deref() == Some(channel.id.as_str());
        let preview_on = snapshot.settings.preview_mic;
        let dim = muted || snapshot.runtime.full_mute || snapshot.runtime.full_off;
        let volume_id = channel.id.clone();
        let eq = channel.eq.clone();
        let volume_text = format!("{:.0}%", channel.volume * 100.0);
        let output_text = self.device_label(channel.output.as_deref());

        div()
            .w(px(420.))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(theme::SURFACE))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(avatar(&channel.id))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(if dim {
                                                theme::MUTED
                                            } else {
                                                theme::TEXT
                                            }))
                                            .child(channel.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(theme::MUTED))
                                            .child(format!("Output · {output_text}")),
                                    ),
                            ),
                    )
                    .child(button(
                        SharedString::from(format!("dash-mute-{}", channel.id)),
                        if muted { "Unmute" } else { "Mute" },
                        if muted {
                            ButtonKind::Warn
                        } else {
                            ButtonKind::Secondary
                        },
                        cx.listener(move |this, _, _, cx| {
                            let _ = this.core.set_mute(&muted_id, !muted);
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(theme::MUTED))
                                    .child("Volume"),
                            )
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(if dim { theme::MUTED } else { accent }))
                                    .child(volume_text),
                            ),
                    )
                    .child(slider(
                        channel.volume,
                        accent,
                        move |view, pct| {
                            let _ = view
                                .core
                                .set_volume_live(&volume_id, (pct * 100.0).round() / 100.0);
                        },
                        |view| {
                            let _ = view.core.commit();
                        },
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(eq_pill("Low", eq.low_gain_db))
                            .child(eq_pill("Mid", eq.mid_gain_db))
                            .child(eq_pill("High", eq.high_gain_db)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(button(
                                SharedString::from(format!("dash-tune-{}", channel.id)),
                                "Tune EQ",
                                ButtonKind::Ghost,
                                cx.listener(move |this, _, _, cx| {
                                    let _ = &tune_id;
                                    this.page = Page::Channels;
                                    cx.notify();
                                }),
                            ))
                            .child(if is_mic {
                                button(
                                    "dash-mic-preview".into(),
                                    if preview_on {
                                        "Preview on"
                                    } else {
                                        "Mic preview"
                                    },
                                    if preview_on {
                                        ButtonKind::Primary
                                    } else {
                                        ButtonKind::Secondary
                                    },
                                    cx.listener(|this, _, _, cx| {
                                        let next = !this.core.snapshot().settings.preview_mic;
                                        let _ = this.core.set_preview_mic(next);
                                        this.notice = Some(if next {
                                            "Microphone preview enabled.".into()
                                        } else {
                                            "Microphone preview disabled.".into()
                                        });
                                        cx.notify();
                                    }),
                                )
                            } else {
                                button(
                                    SharedString::from(format!("dash-tone-{}", channel.id)),
                                    if tone_active {
                                        "Stop tone"
                                    } else {
                                        "Test tone"
                                    },
                                    if tone_active {
                                        ButtonKind::Primary
                                    } else {
                                        ButtonKind::Secondary
                                    },
                                    cx.listener(move |this, _, _, cx| {
                                        let result = if tone_active {
                                            this.audio.stop_test_tone()
                                        } else {
                                            this.audio.play_test_tone(&tone_id)
                                        };
                                        if let Err(error) = result {
                                            this.notice =
                                                Some(format!("Test tone unavailable: {error}"));
                                        }
                                        cx.notify();
                                    }),
                                )
                            }),
                    ),
            )
    }

    fn dashboard(&self, snapshot: &Snapshot, cx: &mut Context<Self>) -> Div {
        let channels = ordered_channels(snapshot);
        let active_profile = snapshot
            .settings
            .active_profile
            .as_ref()
            .and_then(|id| snapshot.settings.profiles.get(id))
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| "None".into());
        let muted_count = channels.iter().filter(|channel| channel.muted).count();

        div()
            .flex()
            .flex_col()
            .gap_4()
            .children(if snapshot.runtime.full_off {
                Some(banner(
                    "Full off is active. Every channel is silent until you restore audio.",
                    theme::WARN,
                    theme::WARN_SOFT,
                ))
            } else if snapshot.runtime.full_mute {
                Some(banner(
                    "All channels are muted. Use Unmute all in the top bar to restore them.",
                    theme::WARN,
                    theme::WARN_SOFT,
                ))
            } else {
                None
            })
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(stat_card(
                        "Channels",
                        format!("{} active", channels.len()),
                        format!("{muted_count} muted"),
                        theme::ACCENT,
                    ))
                    .child(stat_card(
                        "Default output",
                        self.default_output_name(),
                        "Physical WASAPI device".into(),
                        theme::SOUND,
                    ))
                    .child(stat_card(
                        "Active profile",
                        active_profile,
                        if snapshot.settings.automation {
                            "Focus automation on".into()
                        } else {
                            "Focus automation off".into()
                        },
                        theme::GAME,
                    )),
            )
            .child(section_header(
                "Channel mixer",
                "Drag the volume sliders, mute a channel, or play a test tone to hear its sound.",
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .children(channels.into_iter().map(|channel| {
                        self.dashboard_card(channel, snapshot, cx)
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(theme::SURFACE))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Automatic game EQ"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(theme::MUTED))
                                    .child("Save your current Sound settings as a focus profile, then CleanChannel switches to them when that app is in front."),
                            ),
                    )
                    .child(button(
                        "dashboard-open-profiles".into(),
                        "Open profiles",
                        ButtonKind::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.page = Page::Profiles;
                            cx.notify();
                        }),
                    )),
            )
    }

    fn eq_column(
        &self,
        label: &'static str,
        id: String,
        eq: EqSettings,
        band: u8,
        accent: u32,
        cx: &mut Context<Self>,
    ) -> Div {
        let gain = band_gain(&eq, band);
        let value01 = ((gain + 24.0) / 48.0).clamp(0.0, 1.0);
        let base_eq = eq.clone();
        let change_id = id.clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().text_color(rgb(theme::MUTED)).child(label))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(accent))
                            .child(format!("{gain:+.1} dB")),
                    ),
            )
            .child(slider(
                value01,
                accent,
                move |view, pct| {
                    let mut next = base_eq.clone();
                    next.enabled = true;
                    let gain = ((pct * 48.0 - 24.0) * 2.0).round() / 2.0;
                    match band {
                        0 => next.low_gain_db = gain,
                        1 => next.mid_gain_db = gain,
                        _ => next.high_gain_db = gain,
                    }
                    let _ = view.core.set_eq_live(&change_id, next);
                },
                |view| {
                    let _ = view.core.commit();
                },
                cx,
            ))
    }

    fn mixer_card(&self, channel: &Channel, snapshot: &Snapshot, cx: &mut Context<Self>) -> Div {
        let accent = theme::channel_accent(&channel.id);
        let muted = channel.muted;
        let muted_id = channel.id.clone();
        let volume_id = channel.id.clone();
        let tone_id = channel.id.clone();
        let is_mic = channel.id == "mic";
        let tone_active = snapshot.settings.test_channel.as_deref() == Some(channel.id.as_str());
        let preview_on = snapshot.settings.preview_mic;
        let volume_text = format!("{:.0}%", channel.volume * 100.0);
        let output_text = self.device_label(channel.output.as_deref());
        let eq = channel.eq.clone();
        let eq_toggle_id = channel.id.clone();
        let eq_toggle = channel.eq.clone();
        let eq_reset_id = channel.id.clone();
        let eq_reset = channel.eq.clone();

        let output_chips = {
            let channel_id = channel.id.clone();
            let mut chips = Vec::new();
            chips.push(chip(
                SharedString::from(format!("route-{}-default", channel.id)),
                "System default".to_string(),
                channel.output.is_none(),
                accent,
                cx.listener({
                    let channel_id = channel_id.clone();
                    move |this, _, _, cx| {
                        let _ = this.core.set_output(&channel_id, None);
                        cx.notify();
                    }
                }),
            ));
            for device in self
                .devices
                .iter()
                .filter(|device| device.direction == "output")
            {
                let selected = channel.output.as_deref() == Some(device.id.as_str());
                let device_id = device.id.clone();
                let channel_id = channel_id.clone();
                chips.push(chip(
                    SharedString::from(format!("route-{}-{}", channel.id, device.id)),
                    device.name.clone(),
                    selected,
                    accent,
                    cx.listener(move |this, _, _, cx| {
                        let _ = this.core.set_output(&channel_id, Some(device_id.clone()));
                        cx.notify();
                    }),
                ));
            }
            chips
        };

        div()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .rounded_lg()
            .bg(rgb(theme::SURFACE))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(avatar(&channel.id))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child(channel.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(theme::MUTED))
                                            .child(format!("Output · {output_text}")),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(button(
                                SharedString::from(format!("mixer-mute-{}", channel.id)),
                                if muted { "Unmute" } else { "Mute" },
                                if muted {
                                    ButtonKind::Warn
                                } else {
                                    ButtonKind::Secondary
                                },
                                cx.listener(move |this, _, _, cx| {
                                    let _ = this.core.set_mute(&muted_id, !muted);
                                    cx.notify();
                                }),
                            ))
                            .child(if is_mic {
                                button(
                                    "mixer-mic-preview".into(),
                                    if preview_on {
                                        "Disable mic preview"
                                    } else {
                                        "Enable mic preview"
                                    },
                                    if preview_on {
                                        ButtonKind::Primary
                                    } else {
                                        ButtonKind::Secondary
                                    },
                                    cx.listener(|this, _, _, cx| {
                                        let next = !this.core.snapshot().settings.preview_mic;
                                        let _ = this.core.set_preview_mic(next);
                                        cx.notify();
                                    }),
                                )
                            } else {
                                button(
                                    SharedString::from(format!("mixer-tone-{}", channel.id)),
                                    if tone_active {
                                        "Stop test tone"
                                    } else {
                                        "Test tone"
                                    },
                                    if tone_active {
                                        ButtonKind::Primary
                                    } else {
                                        ButtonKind::Secondary
                                    },
                                    cx.listener(move |this, _, _, cx| {
                                        let result = if tone_active {
                                            this.audio.stop_test_tone()
                                        } else {
                                            this.audio.play_test_tone(&tone_id)
                                        };
                                        if let Err(error) = result {
                                            this.notice =
                                                Some(format!("Test tone unavailable: {error}"));
                                        }
                                        cx.notify();
                                    }),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(56.))
                            .text_sm()
                            .text_color(rgb(theme::MUTED))
                            .child("Volume"),
                    )
                    .child(div().flex_1().child(slider(
                        channel.volume,
                        accent,
                        move |view, pct| {
                            let _ = view
                                .core
                                .set_volume_live(&volume_id, (pct * 100.0).round() / 100.0);
                        },
                        |view| {
                            let _ = view.core.commit();
                        },
                        cx,
                    )))
                    .child(
                        div()
                            .w(px(52.))
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(accent))
                            .child(volume_text),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(button(
                        SharedString::from(format!("eq-toggle-{}", channel.id)),
                        if channel.eq.enabled {
                            "EQ on"
                        } else {
                            "EQ off"
                        },
                        if channel.eq.enabled {
                            ButtonKind::Primary
                        } else {
                            ButtonKind::Secondary
                        },
                        cx.listener(move |this, _, _, cx| {
                            let mut next = eq_toggle.clone();
                            next.enabled = !next.enabled;
                            let _ = this.core.set_eq(&eq_toggle_id, next);
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .flex_1()
                            .child(self.eq_column(
                                "Low",
                                channel.id.clone(),
                                eq.clone(),
                                0,
                                accent,
                                cx,
                            ))
                            .child(self.eq_column(
                                "Mid",
                                channel.id.clone(),
                                eq.clone(),
                                1,
                                accent,
                                cx,
                            ))
                            .child(self.eq_column(
                                "High",
                                channel.id.clone(),
                                eq.clone(),
                                2,
                                accent,
                                cx,
                            )),
                    )
                    .child(button(
                        SharedString::from(format!("eq-reset-{}", channel.id)),
                        "Reset",
                        ButtonKind::Ghost,
                        cx.listener(move |this, _, _, cx| {
                            let mut next = eq_reset.clone();
                            next.enabled = true;
                            next.low_gain_db = 0.0;
                            next.mid_gain_db = 0.0;
                            next.high_gain_db = 0.0;
                            let _ = this.core.set_eq(&eq_reset_id, next);
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(
                        div()
                            .w(px(56.))
                            .pt(px(6.))
                            .text_sm()
                            .text_color(rgb(theme::MUTED))
                            .child("Output"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .flex_1()
                            .children(output_chips),
                    ),
            )
    }

    fn channels_page(&self, snapshot: &Snapshot, cx: &mut Context<Self>) -> Div {
        let channels = ordered_channels(snapshot);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(section_header(
                "Channel mixer",
                "Every control below changes the live host immediately and saves to your local settings.",
            ))
            .children(
                channels
                    .into_iter()
                    .map(|channel| self.mixer_card(channel, snapshot, cx)),
            )
    }

    fn device_row(&self, device: &AudioDevice, cx: &mut Context<Self>) -> Div {
        let is_output = device.direction == "output";
        let device_id = device.id.clone();
        let device_name = device.name.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(theme::SURFACE))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(36.))
                            .h(px(36.))
                            .rounded_lg()
                            .bg(rgb(if is_output {
                                theme::SURFACE_ALT
                            } else {
                                theme::MIC
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(if is_output {
                                        theme::TEXT
                                    } else {
                                        theme::ACCENT_DARK
                                    }))
                                    .child(if is_output { "OUT" } else { "IN" }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(device.name.clone()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(theme::FAINT))
                                    .child(device.id.clone()),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(device.is_default.then(|| {
                        pill(
                            if is_output {
                                "SYSTEM DEFAULT"
                            } else {
                                "DEFAULT INPUT"
                            },
                            theme::ACCENT,
                            theme::ACCENT_SOFT,
                        )
                    }))
                    .children(is_output.then(|| {
                        button(
                            SharedString::from(format!("route-all-{}", device.id)),
                            "Use for all",
                            ButtonKind::Secondary,
                            cx.listener(move |this, _, _, cx| {
                                this.route_all_to(
                                    Some(device_id.clone()),
                                    &format!("“{}”", device_name),
                                );
                                cx.notify();
                            }),
                        )
                    })),
            )
    }

    fn devices_page(&self, snapshot: &Snapshot, cx: &mut Context<Self>) -> Div {
        let outputs: Vec<&AudioDevice> = self
            .devices
            .iter()
            .filter(|device| device.direction == "output")
            .collect();
        let inputs: Vec<&AudioDevice> = self
            .devices
            .iter()
            .filter(|device| device.direction == "input")
            .collect();
        let preview_on = snapshot.settings.preview_mic;
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_header(
                        "Microphone preview",
                        "Opt-in: send the default microphone through the Mic channel so you can hear its volume and EQ.",
                    ))
                    .child(button(
                        "devices-mic-preview".into(),
                        if preview_on {
                            "Disable preview"
                        } else {
                            "Enable preview"
                        },
                        if preview_on {
                            ButtonKind::Primary
                        } else {
                            ButtonKind::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            let next = !this.core.snapshot().settings.preview_mic;
                            let _ = this.core.set_preview_mic(next);
                            this.notice = Some(if next {
                                "Microphone preview enabled on the Mic channel.".into()
                            } else {
                                "Microphone preview disabled.".into()
                            });
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_header(
                        "Output devices",
                        "Pick a device for individual channels on the Channels page, or route everything here.",
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(button(
                                "devices-refresh".into(),
                                "Refresh",
                                ButtonKind::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    this.devices = this.audio.devices().unwrap_or_default();
                                    this.notice = Some(format!(
                                        "Found {} physical audio devices.",
                                        this.devices.len()
                                    ));
                                    cx.notify();
                                }),
                            ))
                            .child(button(
                                "devices-reset-default".into(),
                                "Reset to default",
                                ButtonKind::Ghost,
                                cx.listener(|this, _, _, cx| {
                                    this.route_all_to(None, "the system default output");
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(outputs.into_iter().map(|device| self.device_row(device, cx))),
            )
            .child(section_header(
                "Input devices",
                "The default input is used for opt-in microphone preview.",
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(inputs.into_iter().map(|device| self.device_row(device, cx))),
            )
    }

    fn profiles_page(&self, snapshot: &Snapshot, cx: &mut Context<Self>) -> Div {
        let focused = snapshot.runtime.focused_process.clone();
        let active_profile = snapshot.settings.active_profile.clone();
        let mut profiles: Vec<Profile> = snapshot.settings.profiles.values().cloned().collect();
        profiles.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| a.name.cmp(&b.name))
        });

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(section_header(
                "One-click Sound EQ",
                "Instantly shape the Sound channel. You can fine-tune it afterwards on the Channels page.",
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .children(PRESETS.iter().map(|(name, description, low, mid, high)| {
                        let name_string = name.to_string();
                        let (l, m, h) = (*low, *mid, *high);
                        div()
                            .w(px(212.))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_4()
                            .rounded_lg()
                            .bg(rgb(theme::SURFACE))
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(name_string.clone()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(theme::MUTED))
                                    .child(description.to_string()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(theme::SOUND))
                                    .child(format!(
                                        "Low {l:+.0} · Mid {m:+.0} · High {h:+.0} dB"
                                    )),
                            )
                            .child(
                                div().pt(px(4.)).child(button(
                                    SharedString::from(format!("preset-{name}")),
                                    "Apply to Sound",
                                    ButtonKind::Primary,
                                    cx.listener(move |this, _, _, cx| {
                                        this.apply_sound_preset(&name_string, l, m, h);
                                        cx.notify();
                                    }),
                                )),
                            )
                    })),
            )
            .child(section_header(
                "Focus profiles",
                "CleanChannel watches the foreground app and swaps the Sound channel to the matching profile.",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(theme::SURFACE))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Save the current Sound mix for the focused app"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(theme::MUTED))
                                    .child(match &focused {
                                        Some(exe) => format!(
                                            "Focused now: {exe}. Saving creates a profile that activates whenever it returns to the foreground."
                                        ),
                                        None => "Focus an application window, then click save. CleanChannel will detect it automatically.".into(),
                                    }),
                            ),
                    )
                    .child(button(
                        "save-focus-profile".into(),
                        "Save focus profile",
                        ButtonKind::Primary,
                        cx.listener(|this, _, _, cx| {
                            this.save_focus_profile();
                            cx.notify();
                        }),
                    )),
            )
            .child(if profiles.is_empty() {
                div()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(theme::SURFACE))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("No saved profiles yet"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(theme::MUTED))
                            .child("Use “Save focus profile” above, or run: cleanchannel profile save game --executable game.exe --channel sound --low 6 --mid -2 --high 3"),
                    )
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(profiles.into_iter().map(|profile| {
                        let is_active = active_profile.as_deref() == Some(profile.id.as_str());
                        let activate_id = profile.id.clone();
                        let activate_name = profile.name.clone();
                        let delete_id = profile.id.clone();
                        let delete_name = profile.name.clone();
                        let summary = if profile.channels.is_empty() {
                            "No channel overrides".to_string()
                        } else {
                            profile
                                .channels
                                .iter()
                                .map(|(channel, settings)| {
                                    format!(
                                        "{channel}: {:.0}% · EQ {:.0}/{:+.0}/{:+.0} dB",
                                        settings.volume * 100.0,
                                        settings.eq.low_gain_db,
                                        settings.eq.mid_gain_db,
                                        settings.eq.high_gain_db
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(" · ")
                        };
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .p_4()
                            .rounded_lg()
                            .bg(rgb(theme::SURFACE))
                            .border_1()
                            .border_color(rgb(if is_active {
                                theme::ACCENT
                            } else {
                                theme::BORDER
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .flex_1()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_lg()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .child(profile.name.clone()),
                                            )
                                            .children(is_active.then(|| {
                                                pill("ACTIVE", theme::ACCENT, theme::ACCENT_SOFT)
                                            })),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(theme::MUTED))
                                            .child(format!(
                                                "Trigger: {} · Priority {}",
                                                profile
                                                    .executable
                                                    .clone()
                                                    .unwrap_or_else(|| "Manual only".into()),
                                                profile.priority
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(theme::FAINT))
                                            .child(summary),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(button(
                                        SharedString::from(format!("profile-activate-{}", profile.id)),
                                        "Activate",
                                        if is_active {
                                            ButtonKind::Secondary
                                        } else {
                                            ButtonKind::Primary
                                        },
                                        cx.listener(move |this, _, _, cx| {
                                            match this.core.activate_profile(&activate_id) {
                                                Ok(()) => {
                                                    this.notice = Some(format!(
                                                        "Activated “{activate_name}”."
                                                    ))
                                                }
                                                Err(error) => {
                                                    this.notice =
                                                        Some(format!("Could not activate: {error}"))
                                                }
                                            }
                                            cx.notify();
                                        }),
                                    ))
                                    .child(button(
                                        SharedString::from(format!("profile-delete-{}", profile.id)),
                                        "Delete",
                                        ButtonKind::Danger,
                                        cx.listener(move |this, _, _, cx| {
                                            match this.core.remove_profile(&delete_id) {
                                                Ok(()) => {
                                                    this.notice = Some(format!(
                                                        "Deleted “{delete_name}”."
                                                    ))
                                                }
                                                Err(error) => {
                                                    this.notice =
                                                        Some(format!("Could not delete: {error}"))
                                                }
                                            }
                                            cx.notify();
                                        }),
                                    )),
                            )
                    }))
            })
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(theme::FAINT))
                    .child("Lite-mode note: a focus profile changes the whole Sound channel bus, so every app using Sound shares that EQ."),
            )
    }

    fn settings_page(&self, snapshot: &Snapshot, cx: &mut Context<Self>) -> Div {
        let status = if snapshot.runtime.status.is_empty() {
            "Audio has not reported a status yet.".to_string()
        } else {
            snapshot.runtime.status.clone()
        };
        let mute_shortcut = snapshot
            .settings
            .shortcuts
            .get("full_mute")
            .cloned()
            .unwrap_or_else(|| "Not set".into());
        let off_shortcut = snapshot
            .settings
            .shortcuts
            .get("full_off")
            .cloned()
            .unwrap_or_else(|| "Not set".into());
        let active_profile = snapshot
            .settings
            .active_profile
            .as_ref()
            .and_then(|id| snapshot.settings.profiles.get(id))
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| "None".into());

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(info_card(
                        "Audio host",
                        vec![
                            format!(
                                "Engine: {}",
                                if snapshot.runtime.audio_available {
                                    "running"
                                } else {
                                    "offline"
                                }
                            ),
                            format!("Default output: {}", self.default_output_name()),
                            "Mode: physical endpoints (Lite)".to_string(),
                            status,
                        ],
                    ))
                    .child(info_card(
                        "Automation",
                        vec![
                            format!(
                                "Focus automation: {}",
                                if snapshot.settings.automation {
                                    "enabled"
                                } else {
                                    "disabled"
                                }
                            ),
                            format!(
                                "Focused app: {}",
                                snapshot
                                    .runtime
                                    .focused_process
                                    .as_deref()
                                    .unwrap_or("none")
                            ),
                            format!("Active profile: {active_profile}"),
                            format!("Saved profiles: {}", snapshot.settings.profiles.len()),
                        ],
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(theme::SURFACE))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Global shortcuts"),
                    )
                    .child(shortcut_row(
                        "Mute / unmute every channel",
                        &mute_shortcut,
                    ))
                    .child(shortcut_row("Full off / restore audio", &off_shortcut))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(theme::MUTED))
                            .child("Shortcuts work system-wide while CleanChannel is running. If another app owns a shortcut, CleanChannel keeps running and logs the conflict."),
                    ),
            )
            .child(
                div()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(theme::SURFACE))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Local control & agents"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(theme::MUTED))
                            .child(format!(
                                "Loopback API: http://127.0.0.1:{} (health, state, devices, channels, EQ, profiles, tone, mic preview)",
                                snapshot.settings.api_port
                            )),
                    )
                    .child(code_line("cleanchannel mcp"))
                    .child(code_line(
                        "cleanchannel profile save game --executable game.exe --channel sound --low 6 --mid -2 --high 3",
                    ))
                    .child(code_line("cleanchannel tone sound"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(theme::FAINT))
                            .child("The API listens on 127.0.0.1 only. No account or cloud connection is required."),
                    ),
            )
            .child(
                div()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(theme::SURFACE))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("MVP boundary"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(theme::MUTED))
                            .child("This build processes a per-channel test tone and an opt-in microphone preview through physical WASAPI outputs. It does not create virtual audio devices or capture arbitrary app/system audio yet."),
                    )
                    .child(
                        div()
                            .pt(px(4.))
                            .child(button(
                                "settings-test-tone".into(),
                                if snapshot.settings.test_channel.is_some() {
                                    "Stop test tone"
                                } else {
                                    "Play Sound test tone"
                                },
                                ButtonKind::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    let result = if this.core.snapshot().settings.test_channel.is_some() {
                                        this.audio.stop_test_tone()
                                    } else {
                                        this.audio.play_test_tone("sound")
                                    };
                                    if let Err(error) = result {
                                        this.notice =
                                            Some(format!("Test tone unavailable: {error}"));
                                    }
                                    cx.notify();
                                }),
                            )),
                    ),
            )
    }
}

const PRESETS: [(&str, &str, f32, f32, f32); 4] = [
    ("Flat", "Neutral reference tuning", 0.0, 0.0, 0.0),
    (
        "Competitive",
        "Footsteps and directional cues",
        5.0,
        1.0,
        4.0,
    ),
    ("Music", "Warm lows with crisp highs", 2.0, 0.0, 3.0),
    ("Voice", "Clear speech and calls", -2.0, 3.0, 1.0),
];

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.core.snapshot();
        let content = match self.page {
            Page::Dashboard => self.dashboard(&snapshot, cx),
            Page::Channels => self.channels_page(&snapshot, cx),
            Page::Devices => self.devices_page(&snapshot, cx),
            Page::Profiles => self.profiles_page(&snapshot, cx),
            Page::Settings => self.settings_page(&snapshot, cx),
        };
        let notice = self.notice.clone();
        div()
            .flex()
            .size_full()
            .bg(rgb(theme::BACKGROUND))
            .text_color(rgb(theme::TEXT))
            .child(self.sidebar(&snapshot, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h_full()
                    .child(self.top_bar(&snapshot, cx))
                    .child(
                        div()
                            .id("content-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .p_4()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_4()
                                    .children(notice.map(|text| notice_banner(text, cx)))
                                    .child(content),
                            ),
                    ),
            )
    }
}

fn ordered_channels(snapshot: &Snapshot) -> Vec<&Channel> {
    theme::CHANNEL_ORDER
        .iter()
        .filter_map(|id| snapshot.settings.channels.get(*id))
        .collect()
}

fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

fn band_gain(eq: &EqSettings, band: u8) -> f32 {
    match band {
        0 => eq.low_gain_db,
        1 => eq.mid_gain_db,
        _ => eq.high_gain_db,
    }
}

fn button(
    id: SharedString,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let (bg, fg, border, hover) = match kind {
        ButtonKind::Primary => (theme::ACCENT, theme::ACCENT_DARK, theme::ACCENT, 0x66EBB0),
        ButtonKind::Secondary => (
            theme::SURFACE_ALT,
            theme::TEXT,
            theme::BORDER,
            theme::SURFACE_HOVER,
        ),
        ButtonKind::Warn => (theme::WARN_SOFT, theme::WARN, 0x6A4A1E, 0x4A3820),
        ButtonKind::Danger => (
            theme::DANGER_SOFT,
            theme::DANGER,
            theme::DANGER_BORDER,
            0x4B2433,
        ),
        ButtonKind::Ghost => (
            theme::SURFACE,
            theme::MUTED,
            theme::BORDER_SOFT,
            theme::SURFACE_ALT,
        ),
    };
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .border_1()
        .border_color(rgb(border))
        .cursor_pointer()
        .hover(move |style| style.bg(rgb(hover)))
        .child(label.into())
        .on_click(listener)
        .into_any_element()
}

fn chip(
    id: SharedString,
    label: String,
    active: bool,
    accent: u32,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_full()
        .bg(rgb(if active { accent } else { theme::SURFACE_ALT }))
        .border_1()
        .border_color(rgb(if active { accent } else { theme::BORDER }))
        .text_sm()
        .text_color(rgb(if active {
            theme::ACCENT_DARK
        } else {
            theme::MUTED
        }))
        .cursor_pointer()
        .hover(|style| style.bg(rgb(theme::SURFACE_HOVER)))
        .child(label)
        .on_click(listener)
        .into_any_element()
}

fn pill(label: impl Into<SharedString>, fg: u32, bg: u32) -> Div {
    div()
        .px_2()
        .py_1()
        .rounded_full()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_sm()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(label.into())
}

fn avatar(id: &str) -> Div {
    let accent = theme::channel_accent(id);
    div()
        .w(px(36.))
        .h(px(36.))
        .rounded_lg()
        .bg(rgb(accent))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_lg()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(theme::ACCENT_DARK))
                .child(theme::channel_letter(id)),
        )
}

fn eq_pill(label: &'static str, gain: f32) -> Div {
    div()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(theme::SURFACE_ALT))
        .border_1()
        .border_color(rgb(theme::BORDER_SOFT))
        .child(
            div()
                .text_sm()
                .text_color(rgb(theme::MUTED))
                .child(format!("{label} {gain:+.0}")),
        )
}

fn section_header(title: impl Into<SharedString>, subtitle: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_lg()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(theme::MUTED))
                .child(subtitle.into()),
        )
}

fn banner(text: &'static str, fg: u32, bg: u32) -> Div {
    div()
        .p_4()
        .rounded_lg()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(fg))
        .child(div().text_sm().text_color(rgb(fg)).child(text))
}

fn notice_banner(text: String, cx: &mut Context<AppView>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .px_4()
        .py_3()
        .rounded_lg()
        .bg(rgb(theme::ACCENT_SOFT))
        .border_1()
        .border_color(rgb(0x1E6B57))
        .child(div().text_sm().text_color(rgb(theme::TEXT)).child(text))
        .child(button(
            "notice-dismiss".into(),
            "Dismiss",
            ButtonKind::Ghost,
            cx.listener(|this, _, _, cx| {
                this.notice = None;
                cx.notify();
            }),
        ))
}

fn stat_card(label: &'static str, value: String, hint: String, accent: u32) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap_1()
        .p_4()
        .rounded_lg()
        .bg(rgb(theme::SURFACE))
        .border_1()
        .border_color(rgb(theme::BORDER))
        .child(div().text_sm().text_color(rgb(theme::MUTED)).child(label))
        .child(
            div()
                .text_lg()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(accent))
                .child(value),
        )
        .child(div().text_sm().text_color(rgb(theme::FAINT)).child(hint))
}

fn info_card(title: &'static str, lines: Vec<String>) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap_2()
        .p_4()
        .rounded_lg()
        .bg(rgb(theme::SURFACE))
        .border_1()
        .border_color(rgb(theme::BORDER))
        .child(
            div()
                .text_lg()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
        .children(
            lines
                .into_iter()
                .map(|line| div().text_sm().text_color(rgb(theme::MUTED)).child(line)),
        )
}

fn shortcut_row(label: &'static str, shortcut: &str) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_sm().child(label))
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .children(shortcut.split('+').map(|part| {
                    div()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(theme::SURFACE_ALT))
                        .border_1()
                        .border_color(rgb(theme::BORDER))
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(part.trim().to_string())
                })),
        )
}

fn code_line(text: &'static str) -> Div {
    div()
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(theme::BACKGROUND))
        .border_1()
        .border_color(rgb(theme::BORDER_SOFT))
        .child(div().text_sm().text_color(rgb(theme::ACCENT)).child(text))
}

type ViewChange = Rc<dyn Fn(&mut AppView, f32)>;
type ViewCommit = Rc<dyn Fn(&mut AppView)>;

fn slider(
    value: f32,
    accent: u32,
    on_change: impl Fn(&mut AppView, f32) + 'static,
    on_commit: impl Fn(&mut AppView) + 'static,
    cx: &mut Context<AppView>,
) -> Div {
    let entity = cx.entity();
    let value = value.clamp(0.0, 1.0);
    let change: ViewChange = Rc::new(on_change);
    let commit: ViewCommit = Rc::new(on_commit);
    let dragging = Rc::new(Cell::new(false));

    div().w_full().h(px(26.)).cursor_pointer().child(
        canvas(
            |bounds, _, _| bounds,
            move |bounds, _, window, _cx| {
                let track_height = 6.0;
                let center_y =
                    bounds.origin.y.as_f32() + (bounds.size.height.as_f32() - track_height) / 2.0;
                let width = bounds.size.width.as_f32().max(1.0);
                let track = Bounds::new(
                    point(bounds.origin.x, px(center_y)),
                    size(bounds.size.width, px(track_height)),
                );
                window.paint_quad(quad(
                    track,
                    px(3.),
                    rgb(theme::TRACK),
                    px(0.),
                    transparent_black(),
                    Default::default(),
                ));
                let fill_width = width * value;
                if fill_width > 0.5 {
                    let fill_bounds =
                        Bounds::new(track.origin, size(px(fill_width), px(track_height)));
                    window.paint_quad(quad(
                        fill_bounds,
                        px(3.),
                        rgb(accent),
                        px(0.),
                        transparent_black(),
                        Default::default(),
                    ));
                }
                let thumb_size = 14.0;
                let thumb_x = bounds.origin.x.as_f32()
                    + (width * value - thumb_size / 2.0).clamp(0.0, (width - thumb_size).max(0.0));
                let thumb_bounds = Bounds::new(
                    point(px(thumb_x), px(bounds.origin.y.as_f32() + 6.0)),
                    size(px(thumb_size), px(thumb_size)),
                );
                window.paint_quad(quad(
                    thumb_bounds,
                    px(7.),
                    rgb(0xFFFFFF),
                    px(0.),
                    transparent_black(),
                    Default::default(),
                ));

                let down_entity = entity.clone();
                let down_change = change.clone();
                let down_dragging = dragging.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, _phase, _window, cx| {
                    if event.button != MouseButton::Left || !bounds.contains(&event.position) {
                        return;
                    }
                    down_dragging.set(true);
                    let pct = ((event.position.x.as_f32() - bounds.origin.x.as_f32()) / width)
                        .clamp(0.0, 1.0);
                    down_entity.update(cx, |view, cx| {
                        down_change(view, pct);
                        cx.notify();
                    });
                });

                let move_entity = entity.clone();
                let move_change = change.clone();
                let move_dragging = dragging.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, _phase, _window, cx| {
                    if !move_dragging.get() || !event.dragging() {
                        return;
                    }
                    let pct = ((event.position.x.as_f32() - bounds.origin.x.as_f32()) / width)
                        .clamp(0.0, 1.0);
                    move_entity.update(cx, |view, cx| {
                        move_change(view, pct);
                        cx.notify();
                    });
                });

                let up_entity = entity.clone();
                let up_commit = commit.clone();
                let up_dragging = dragging.clone();
                window.on_mouse_event(move |_event: &MouseUpEvent, _phase, _window, cx| {
                    if !up_dragging.replace(false) {
                        return;
                    }
                    up_entity.update(cx, |view, cx| {
                        up_commit(view);
                        cx.notify();
                    });
                });
            },
        )
        .size_full(),
    )
}

fn main() {
    let core = Core::load().unwrap_or_else(|error| {
        eprintln!("Could not load settings: {error}");
        Core::new(Default::default(), None)
    });
    let audio = AudioEngine::new(core.clone());
    if let Err(error) = audio.start() {
        eprintln!("Audio engine unavailable: {error}");
        core.set_audio_state(false, format!("Audio unavailable: {error}"));
    }
    let automation = Automation::new(core.clone());
    if let Err(error) = automation.start() {
        eprintln!("Automation unavailable: {error}");
    }

    let api_core = core.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("cleanchannel-api".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    eprintln!("Could not start API runtime: {error}");
                    return;
                }
            };
            if let Err(error) = runtime.block_on(cleanchannel_control::api::serve(api_core)) {
                eprintln!("Control API unavailable: {error}");
            }
        })
    {
        eprintln!("Could not spawn API thread: {error}");
    }

    let app_core = core.clone();
    let app_audio = audio.clone();
    let keep_audio = audio.clone();
    let keep_automation = automation.clone();
    gpui_platform::application().run(move |cx: &mut App| {
        let _keep_alive = (&keep_audio, &keep_automation);
        let bounds = Bounds::centered(None, size(px(1220.), px(880.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1040.), px(700.))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("CleanChannel".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |_, cx| {
                let core = app_core.clone();
                let audio = app_audio.clone();
                cx.new(|cx| AppView::new(core, audio, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    automation.stop();
    audio.stop();
}
