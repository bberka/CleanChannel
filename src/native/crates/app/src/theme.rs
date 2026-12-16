pub const BACKGROUND: u32 = 0x080E17;
pub const SIDEBAR: u32 = 0x0C1421;
pub const SURFACE: u32 = 0x111C2D;
pub const SURFACE_ALT: u32 = 0x17263B;
pub const SURFACE_HOVER: u32 = 0x1E314A;
pub const BORDER: u32 = 0x21334B;
pub const BORDER_SOFT: u32 = 0x1A2A3F;
pub const TRACK: u32 = 0x253850;
pub const TEXT: u32 = 0xF1F6FC;
pub const MUTED: u32 = 0x8FA3BD;
pub const FAINT: u32 = 0x60748F;
pub const ACCENT: u32 = 0x3DDC97;
pub const ACCENT_DARK: u32 = 0x06261C;
pub const ACCENT_SOFT: u32 = 0x123B32;
pub const WARN: u32 = 0xFFB454;
pub const WARN_SOFT: u32 = 0x3A2B17;
pub const DANGER: u32 = 0xFF7389;
pub const DANGER_SOFT: u32 = 0x3A1D29;
pub const DANGER_BORDER: u32 = 0x5B2B3C;

pub const SOUND: u32 = 0x4CC9F0;
pub const CHAT: u32 = 0xB388FF;
pub const GAME: u32 = 0xFFB454;
pub const MIC: u32 = 0xFF7A90;

pub const CHANNEL_ORDER: [&str; 4] = ["sound", "chat", "game", "mic"];

pub fn channel_accent(id: &str) -> u32 {
    match id {
        "sound" => SOUND,
        "chat" => CHAT,
        "game" => GAME,
        "mic" => MIC,
        _ => ACCENT,
    }
}

pub fn channel_letter(id: &str) -> &'static str {
    match id {
        "sound" => "S",
        "chat" => "C",
        "game" => "G",
        "mic" => "M",
        _ => "•",
    }
}
