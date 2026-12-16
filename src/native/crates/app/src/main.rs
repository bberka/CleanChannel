use cleanchannel_core::{Channel, Core, EqSettings};
use gpui::{
    div, prelude::*, px, rgb, size, App, Bounds, Context, SharedString, Window, WindowBounds,
    WindowOptions,
};

const BACKGROUND: u32 = 0x090d14;
const PANEL: u32 = 0x111a27;
const BORDER: u32 = 0x233247;
const TEXT: u32 = 0xe5edf7;
const MUTED: u32 = 0x8293ab;
const ACCENT: u32 = 0x47d7ae;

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
}

struct AppView {
    core: Core,
    page: Page,
}
impl AppView {
    fn new(core: Core) -> Self {
        Self {
            core,
            page: Page::Dashboard,
        }
    }
    fn heading(&self, title: &'static str, detail: &'static str) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_2xl()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().text_sm().text_color(rgb(MUTED)).child(detail))
    }
    fn channel_card(
        &self,
        channel: &Channel,
        expanded: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let volume_id = channel.id.clone();
        let mute_id = channel.id.clone();
        let muted = channel.muted;
        let eq_low = channel.eq.clone();
        let eq_mid = channel.eq.clone();
        let eq_high = channel.eq.clone();
        let volume_down_id = channel.id.clone();
        let volume_label = format!("{:.0}%", channel.volume * 100.0);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(BORDER))
            .rounded_lg()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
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
                                    .text_color(rgb(MUTED))
                                    .child(if channel.muted { "Muted" } else { "Active" }),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("mute-{mute_id}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(if channel.muted { 0x693849 } else { BORDER }))
                            .cursor_pointer()
                            .child("Mute")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let _ = this.core.set_mute(&mute_id, !muted);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(44.))
                            .text_sm()
                            .text_color(rgb(MUTED))
                            .child("Volume"),
                    )
                    .child(
                        div()
                            .h(px(8.))
                            .flex_1()
                            .bg(rgb(BORDER))
                            .rounded_full()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(channel.volume))
                                    .bg(rgb(ACCENT))
                                    .rounded_full(),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("volume-down-{volume_down_id}")))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(BORDER))
                            .cursor_pointer()
                            .child("-10%")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let current = this
                                    .core
                                    .snapshot()
                                    .settings
                                    .channels
                                    .get(&volume_down_id)
                                    .map(|channel| channel.volume)
                                    .unwrap_or_default();
                                let _ = this
                                    .core
                                    .set_volume(&volume_down_id, (current - 0.1).max(0.));
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("volume-{volume_id}")))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(BORDER))
                            .cursor_pointer()
                            .child("+10%")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let current = this
                                    .core
                                    .snapshot()
                                    .settings
                                    .channels
                                    .get(&volume_id)
                                    .map(|channel| channel.volume)
                                    .unwrap_or_default();
                                let _ = this.core.set_volume(&volume_id, (current + 0.1).min(1.));
                                cx.notify();
                            })),
                    )
                    .child(div().w(px(44.)).text_sm().child(volume_label)),
            )
            .children(expanded.then(|| {
                div()
                    .flex()
                    .gap_4()
                    .child(eq_slider("Low", channel.id.clone(), eq_low, 0, cx))
                    .child(eq_slider("Mid", channel.id.clone(), eq_mid, 1, cx))
                    .child(eq_slider("High", channel.id.clone(), eq_high, 2, cx))
            }))
    }
}

fn eq_slider(
    label: &'static str,
    id: String,
    eq: EqSettings,
    band: u8,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let gain = match band {
        0 => eq.low_gain_db,
        1 => eq.mid_gain_db,
        _ => eq.high_gain_db,
    };
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(36.))
                .text_sm()
                .text_color(rgb(MUTED))
                .child(label),
        )
        .child(div().text_sm().child(format!("{gain:+.1} dB")))
        .child(
            div()
                .id(SharedString::from(format!("eq-{id}-{band}")))
                .px_2()
                .py_1()
                .rounded_md()
                .bg(rgb(BORDER))
                .cursor_pointer()
                .child("Reset")
                .on_click(cx.listener(move |this, _, _, cx| {
                    let mut eq = eq.clone();
                    match band {
                        0 => eq.low_gain_db = 0.,
                        1 => eq.mid_gain_db = 0.,
                        _ => eq.high_gain_db = 0.,
                    };
                    let _ = this.core.set_eq(&id, eq);
                    cx.notify();
                })),
        )
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.core.snapshot();
        let sidebar = div()
            .w(px(220.))
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .text_xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(ACCENT))
                    .child("CleanChannel"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .pb_4()
                    .child("Your sound. Your rules."),
            )
            .children(Page::ALL.into_iter().map(|page| {
                div()
                    .id(SharedString::from(format!("page-{}", page.label())))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(rgb(if self.page == page { BORDER } else { PANEL }))
                    .text_color(rgb(if self.page == page { TEXT } else { MUTED }))
                    .child(page.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = page;
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(if snapshot.runtime.audio_available {
                        ACCENT
                    } else {
                        0xf1bc65
                    }))
                    .child(if snapshot.runtime.audio_available {
                        "Audio engine ready"
                    } else {
                        "Audio engine not connected"
                    }),
            );
        let content = match self.page {
            Page::Dashboard | Page::Channels => div().flex().flex_col().gap_4().child(self.heading("Sound, under control", "Physical WASAPI endpoints · Lite mode")).child(div().flex().gap_3()
                .child(action_button("full-mute", if snapshot.runtime.full_mute { "Unmute all" } else { "Mute all" }, cx.listener(|this, _, _, cx| { let value = !this.core.snapshot().runtime.full_mute; let _ = this.core.set_full_mute(value); cx.notify(); })))
                .child(action_button("full-off", if snapshot.runtime.full_off { "Restore audio" } else { "Full off" }, cx.listener(|this, _, _, cx| { let value = !this.core.snapshot().runtime.full_off; let _ = this.core.set_full_off(value); cx.notify(); }))))
                .children(snapshot.settings.channels.values().map(|channel| self.channel_card(channel, self.page == Page::Channels, cx))),
            Page::Devices => div().flex().flex_col().gap_4().child(self.heading("Devices", "Choose a physical output for each channel")).child(div().p_4().bg(rgb(PANEL)).rounded_lg().text_color(rgb(MUTED)).child("Default Windows output is selected. Per-device selection is available through the CLI and local API.")),
            Page::Profiles => div().flex().flex_col().gap_4().child(self.heading("Profiles", "EQ that follows your focus")).children(snapshot.settings.profiles.values().map(|profile| { let id = profile.id.clone(); div().id(SharedString::from(format!("profile-{id}"))).p_4().bg(rgb(PANEL)).rounded_lg().cursor_pointer().child(profile.name.clone()).child(div().text_sm().text_color(rgb(MUTED)).child(profile.executable.clone().unwrap_or_else(|| "Manual activation".into()))).on_click(cx.listener(move |this, _, _, cx| { let _ = this.core.activate_profile(&id); cx.notify(); })) })).child(div().text_sm().text_color(rgb(MUTED)).child(format!("{} saved profiles · Automation {}", snapshot.settings.profiles.len(), if snapshot.settings.automation { "enabled" } else { "disabled" }))),
            Page::Settings => div().flex().flex_col().gap_4().child(self.heading("Settings", "Local by design")).child(div().p_4().bg(rgb(PANEL)).rounded_lg().child(format!("Shortcuts: {} / {}", snapshot.settings.shortcuts.get("full_mute").map(String::as_str).unwrap_or("Not set"), snapshot.settings.shortcuts.get("full_off").map(String::as_str).unwrap_or("Not set")))).child(div().text_sm().text_color(rgb(MUTED)).child(format!("Loopback API: 127.0.0.1:{} · No account required", snapshot.settings.api_port))),
        };
        div()
            .flex()
            .size_full()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .child(sidebar)
            .child(div().flex_1().h_full().p_4().child(content))
    }
}

fn action_button(
    id: &'static str,
    label: &'static str,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_4()
        .py_2()
        .rounded_md()
        .bg(rgb(BORDER))
        .cursor_pointer()
        .child(label)
        .on_click(listener)
}

fn main() {
    let core = Core::load().unwrap_or_else(|error| {
        eprintln!("Could not load settings: {error}");
        Core::new(Default::default(), None)
    });
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("CleanChannel".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |_, cx| cx.new(|_| AppView::new(core.clone())),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
