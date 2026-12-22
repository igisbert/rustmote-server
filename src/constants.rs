pub const APP_NAME: &str = "Rustmote";

pub const DEFAULT_PORT: u16 = 48173;

pub const MIN_PORT: u16 = 1024;

pub const MAX_NAME_LEN: usize = 60;
pub const MAX_VALUE_LEN: usize = 500;

pub const MIN_TOKEN_LEN: usize = 4;
pub const MAX_TOKEN_LEN: usize = 128;
pub const PLACEHOLDER_TOKEN_PREFIX: &str = "pon-aqui";

pub const EVENTS_CHANNEL_CAPACITY: usize = 16;

pub const SEARCH_RESULTS_LIMIT: usize = 8;
pub const YOUTUBE_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";
pub const YOUTUBE_ACCEPT_LANGUAGE: &str = "es-ES,es;q=0.9,en;q=0.8";

pub const SCREEN_CHANNEL_CAPACITY: usize = 2;
pub const SCREEN_DEFAULT_WIDTH: u32 = 1920;
pub const SCREEN_MIN_WIDTH: u32 = 640;
pub const SCREEN_MAX_WIDTH: u32 = 3840;
pub const SCREEN_JPEG_QUALITY: u8 = 70;
pub const SCREEN_JPEG_BUFFER_CAPACITY: usize = 128 * 1024;
pub const SCREEN_FRAME_INTERVAL_MS: u64 = 30;
