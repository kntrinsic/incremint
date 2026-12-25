use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use unicode_width::UnicodeWidthChar;

pub const DEFAULT_MINI_SHAPES: &[char] = &['■', '◆', '▲', '●', '★', '▼'];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiMode {
    Auto,
    Line,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[serde(alias = "original")]
    TrueColor,
    #[serde(alias = "256")]
    Ansi256,
    #[serde(alias = "terminal", alias = "16")]
    Ansi16,
}

impl Theme {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "truecolor" | "original" => Ok(Theme::TrueColor),
            "ansi256" | "256" => Ok(Theme::Ansi256),
            "ansi16" | "terminal" | "16" => Ok(Theme::Ansi16),
            _ => Err(format!(
                "invalid --theme value: {s} (expected truecolor|ansi256|ansi16)"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SizeMode {
    Auto,
    Full,
    Mini,
}

impl SizeMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "auto" => Ok(SizeMode::Auto),
            "full" => Ok(SizeMode::Full),
            "mini" => Ok(SizeMode::Mini),
            _ => Err(format!(
                "invalid --size value: {s} (expected auto|full|mini)"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    fn parse_arg(args: &[String], i: &mut usize) -> Result<Self, String> {
        *i += 1;
        let value = args.get(*i).ok_or("--align requires left|center|right")?;
        match value.to_ascii_lowercase().as_str() {
            "left" => Ok(Self::Left),
            "center" => Ok(Self::Center),
            "right" => Ok(Self::Right),
            _ => Err(format!("invalid --align value: {value} (expected left|center|right)")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    Eshop,
    Raw,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub ui_mode: UiMode,
    pub theme: Theme,
    pub rainbow: bool,
    pub size_mode: SizeMode,
    pub align: Align,
    pub mini_shapes: Vec<char>,
    pub initial_view: ViewMode,
    pub click_to_open: bool,
    pub auto_open_seconds: f64,
    pub no_final_animation: bool,
    pub fast_finish_max_secs: f64,
    pub sfx_enabled: bool,
    pub sfx_volume: f32,
    pub sfx_dir: Option<PathBuf>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ui_mode: UiMode::Auto,
            theme: Theme::TrueColor,
            rainbow: false,
            size_mode: SizeMode::Auto,
            align: Align::Left,
            mini_shapes: DEFAULT_MINI_SHAPES.to_vec(),
            initial_view: ViewMode::Eshop,
            click_to_open: true,
            auto_open_seconds: 0.0,
            no_final_animation: false,
            fast_finish_max_secs: 1.8,
            sfx_enabled: false,
            sfx_volume: 0.8,
            sfx_dir: None,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct FileConfig {
    ui: Option<UiFileConfig>,
    mini: Option<MiniFileConfig>,
    audio: Option<AudioFileConfig>,
}

#[derive(Debug, Deserialize)]
struct MiniFileConfig {
    shapes: Option<Vec<String>>,
}

fn parse_mini_shapes(values: Vec<String>) -> Result<Vec<char>, String> {
    let mut shapes = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, value) in values.into_iter().enumerate() {
        let mut chars = value.chars();
        let ch = chars.next().filter(|c| {
            chars.next().is_none() && !c.is_whitespace() && c.width() == Some(1)
        }).ok_or_else(|| format!(
            "mini.shapes[{i}] must be a single non-space character one terminal cell wide"
        ))?;
        if seen.insert(ch) {
            shapes.push(ch);
        }
    }
    if shapes.is_empty() {
        return Err("mini.shapes must contain at least one character".into());
    }
    Ok(shapes)
}

#[derive(Debug, Default, Deserialize)]
struct UiFileConfig {
    mode: Option<UiMode>,
    theme: Option<Theme>,
    rainbow: Option<bool>,
    size: Option<SizeMode>,
    align: Option<Align>,
    initial_view: Option<ViewMode>,
    click_to_open: Option<bool>,
    auto_open_seconds: Option<f64>,
    no_final_animation: Option<bool>,
    fast_finish_max_secs: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct AudioFileConfig {
    enabled: Option<bool>,
    volume: Option<f32>,
    sfx_dir: Option<String>,
}

#[derive(Debug, Clone)]
pub enum CommandKind {
    Wrap { program: String, args: Vec<String> },
    Pipe { total: Option<u64> },
    Demo { loop_mode: bool, duration: f64 },
    Help,
}

#[derive(Debug, Clone)]
pub struct ParsedCli {
    pub config: AppConfig,
    pub command: CommandKind,
}

fn default_config_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    paths.push(PathBuf::from("incremint.toml"));
    if let Ok(appdata) = env::var("APPDATA") {
        paths.push(PathBuf::from(appdata).join("incremint").join("config.toml"));
    }
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        paths.push(PathBuf::from(xdg).join("incremint").join("config.toml"));
    } else if let Ok(home) = env::var("HOME") {
        paths.push(
            PathBuf::from(home)
                .join(".config")
                .join("incremint")
                .join("config.toml"),
        );
    }
    paths
}

fn load_file_config(explicit: Option<&Path>) -> Result<Option<FileConfig>, String> {
    let path = if let Some(p) = explicit {
        if !p.exists() {
            return Err(format!("config file not found: {}", p.display()));
        }
        Some(p.to_path_buf())
    } else {
        default_config_paths().into_iter().find(|p| p.is_file())
    };
    let Some(path) = path else {
        return Ok(None);
    };
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
    let parsed: FileConfig = toml::from_str(&text)
        .map_err(|e| format!("invalid TOML in {}: {}", path.display(), e))?;
    Ok(Some(parsed))
}

fn apply_file_config(cfg: &mut AppConfig, fc: FileConfig) -> Result<(), String> {
    if let Some(shapes) = fc.mini.and_then(|mini| mini.shapes) {
        cfg.mini_shapes = parse_mini_shapes(shapes)?;
    }
    if let Some(ui) = fc.ui {
        if let Some(v) = ui.mode {
            cfg.ui_mode = v;
        }
        if let Some(v) = ui.theme {
            cfg.theme = v;
        }
        if let Some(v) = ui.rainbow {
            cfg.rainbow = v;
        }
        if let Some(v) = ui.size {
            cfg.size_mode = v;
        }
        if let Some(v) = ui.align {
            cfg.align = v;
        }
        if let Some(v) = ui.initial_view {
            cfg.initial_view = v;
        }
        if let Some(v) = ui.click_to_open {
            cfg.click_to_open = v;
        }
        if let Some(v) = ui.auto_open_seconds {
            cfg.auto_open_seconds = v.max(0.0);
        }
        if let Some(v) = ui.no_final_animation {
            cfg.no_final_animation = v;
        }
        if let Some(v) = ui.fast_finish_max_secs {
            cfg.fast_finish_max_secs = v.max(0.0);
        }
    }
    if let Some(audio) = fc.audio {
        if let Some(v) = audio.enabled {
            cfg.sfx_enabled = v;
        }
        if let Some(v) = audio.volume {
            cfg.sfx_volume = v.clamp(0.0, 1.0);
        }
        if let Some(v) = audio.sfx_dir {
            if !v.trim().is_empty() {
                cfg.sfx_dir = Some(PathBuf::from(v));
            }
        }
    }
    Ok(())
}

pub fn parse_cli(args: &[String]) -> Result<ParsedCli, String> {
    let mut explicit_config: Option<PathBuf> = None;
    let mut ui_mode: Option<UiMode> = None;
    let mut theme: Option<Theme> = None;
    let mut rainbow = None;
    let mut size_mode: Option<SizeMode> = None;
    let mut align = None;
    let mut initial_view: Option<ViewMode> = None;
    let mut click_to_open: Option<bool> = None;
    let mut auto_open_seconds: Option<f64> = None;
    let mut no_final_animation: Option<bool> = None;
    let mut sfx_dir: Option<PathBuf> = None;
    let mut no_sfx = false;

    let mut i = 0;
    let mut command: Option<CommandKind> = None;

    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--align" => align = Some(Align::parse_arg(args, &mut i)?),
            "--rainbow" | "--no-rainbow" => rainbow = Some(a == "--rainbow"),
            "-h" | "--help" => {
                command = Some(CommandKind::Help);
                break;
            }
            "--config" => {
                i += 1;
                let v = args.get(i).ok_or("--config requires a path")?;
                explicit_config = Some(PathBuf::from(v));
            }
            "--ui" => {
                i += 1;
                let v = args.get(i).ok_or("--ui requires auto|line|off")?;
                ui_mode = Some(match v.as_str() {
                    "auto" => UiMode::Auto,
                    "line" => UiMode::Line,
                    "off" => UiMode::Off,
                    _ => return Err(format!("invalid --ui value: {v}")),
                });
            }
            "--theme" => {
                i += 1;
                let v = args.get(i).ok_or("--theme requires truecolor|ansi256|ansi16")?;
                theme = Some(Theme::parse(v)?);
            }
            "--size" => {
                i += 1;
                let v = args.get(i).ok_or("--size requires auto|full|mini")?;
                size_mode = Some(SizeMode::parse(v)?);
            }
            "--view" => {
                i += 1;
                let v = args.get(i).ok_or("--view requires eshop|raw")?;
                initial_view = Some(match v.as_str() {
                    "eshop" => ViewMode::Eshop,
                    "raw" => ViewMode::Raw,
                    _ => return Err(format!("invalid --view value: {v}")),
                });
            }
            "--click-to-open" => click_to_open = Some(true),
            "--no-wait-click" => click_to_open = Some(false),
            "--auto-open" => {
                i += 1;
                let v = args.get(i).ok_or("--auto-open requires seconds")?;
                let secs: f64 = v
                    .parse()
                    .map_err(|_| format!("invalid --auto-open value: {v}"))?;
                if !secs.is_finite() || secs < 0.0 {
                    return Err("--auto-open must be finite and >= 0".into());
                }
                auto_open_seconds = Some(secs);
            }
            "--no-final-animation" => no_final_animation = Some(true),
            "--sfx-dir" => {
                i += 1;
                let v = args.get(i).ok_or("--sfx-dir requires a directory path")?;
                sfx_dir = Some(PathBuf::from(v));
            }
            "--no-sfx" => no_sfx = true,
            "--" => {
                let rest = &args[i + 1..];
                if rest.is_empty() {
                    return Err("missing command after '--'".into());
                }
                command = Some(CommandKind::Wrap {
                    program: rest[0].clone(),
                    args: rest[1..].to_vec(),
                });
                break;
            }
            "pipe" => {
                let mut total: Option<u64> = None;
                i += 1;
                while i < args.len() {
                    match args[i].as_str() {
                        "--align" => align = Some(Align::parse_arg(args, &mut i)?),
                        "--rainbow" | "--no-rainbow" => rainbow = Some(args[i] == "--rainbow"),
                        "--total" => {
                            i += 1;
                            let v = args.get(i).ok_or("--total requires bytes")?;
                            total = Some(
                                v.parse::<u64>()
                                    .map_err(|_| format!("invalid --total bytes: {v}"))?,
                            );
                        }
                        "-h" | "--help" => {
                            command = Some(CommandKind::Help);
                            break;
                        }
                        other => return Err(format!("unknown pipe option: {other}")),
                    }
                    i += 1;
                }
                if command.is_none() {
                    command = Some(CommandKind::Pipe { total });
                }
                break;
            }
            "demo" => {
                let mut loop_mode = false;
                let mut duration = 20.5_f64;
                i += 1;
                while i < args.len() {
                    match args[i].as_str() {
                        "--loop" => loop_mode = true,
                        "--align" => align = Some(Align::parse_arg(args, &mut i)?),
                        "--rainbow" | "--no-rainbow" => rainbow = Some(args[i] == "--rainbow"),
                        "--duration" => {
                            i += 1;
                            let v = args.get(i).ok_or("--duration requires seconds")?;
                            let d: f64 = v
                                .parse()
                                .map_err(|_| format!("invalid --duration value: {v}"))?;
                            if !d.is_finite() || d <= 0.0 {
                                return Err("--duration must be positive and finite".into());
                            }
                            duration = d;
                        }
                        "--theme" => {
                            i += 1;
                            let v = args.get(i).ok_or("--theme requires truecolor|ansi256|ansi16")?;
                            theme = Some(Theme::parse(v)?);
                        }
                        "--size" => {
                            i += 1;
                            let v = args.get(i).ok_or("--size requires auto|full|mini")?;
                            size_mode = Some(SizeMode::parse(v)?);
                        }
                        "--ui" => {
                            i += 1;
                            let v = args.get(i).ok_or("--ui requires auto|line|off")?;
                            ui_mode = Some(match v.as_str() {
                                "auto" => UiMode::Auto,
                                "line" => UiMode::Line,
                                "off" => UiMode::Off,
                                _ => return Err(format!("invalid --ui value: {v}")),
                            });
                        }
                        "--click-to-open" => click_to_open = Some(true),
                        "--no-wait-click" => click_to_open = Some(false),
                        "--no-final-animation" => no_final_animation = Some(true),
                        "--sfx-dir" => {
                            i += 1;
                            let v = args.get(i).ok_or("--sfx-dir requires a directory path")?;
                            sfx_dir = Some(PathBuf::from(v));
                        }
                        "--no-sfx" => no_sfx = true,
                        "-h" | "--help" => {
                            command = Some(CommandKind::Help);
                            break;
                        }
                        other => return Err(format!("unknown demo option: {other}")),
                    }
                    i += 1;
                }
                if command.is_none() {
                    command = Some(CommandKind::Demo {
                        loop_mode,
                        duration,
                    });
                }
                break;
            }
            other => {
                return Err(format!(
                    "unexpected argument '{other}' (use '-- <CMD>' or 'demo' or 'pipe')"
                ));
            }
        }
        i += 1;
    }

    let mut cfg = AppConfig::default();
    if let Some(fc) = load_file_config(explicit_config.as_deref())? {
        apply_file_config(&mut cfg, fc)?;
    }
    if let Some(v) = ui_mode {
        cfg.ui_mode = v;
    }
    if let Some(v) = theme {
        cfg.theme = v;
    }
    if let Some(v) = rainbow {
        cfg.rainbow = v;
    }
    if let Some(v) = size_mode {
        cfg.size_mode = v;
    }
    if let Some(v) = align {
        cfg.align = v;
    }
    if let Some(v) = initial_view {
        cfg.initial_view = v;
    }
    if let Some(v) = click_to_open {
        cfg.click_to_open = v;
    }
    if let Some(v) = auto_open_seconds {
        cfg.auto_open_seconds = v;
    }
    if let Some(v) = no_final_animation {
        cfg.no_final_animation = v;
    }
    if let Some(dir) = sfx_dir {
        cfg.sfx_dir = Some(dir);
        cfg.sfx_enabled = true;
    }
    if no_sfx {
        cfg.sfx_enabled = false;
    }

    Ok(ParsedCli {
        config: cfg,
        command: command.unwrap_or(CommandKind::Help),
    })
}

pub fn usage_text() -> &'static str {
    "IncreMint - 3DS eShop-style download progress wrapper

USAGE:
  incremint [OPTIONS] -- <COMMAND> [ARG ...]
  incremint [OPTIONS] pipe [--total <BYTES>]
  incremint [OPTIONS] demo [--loop] [--duration <SECS>]

OPTIONS:
  --config <PATH>         TOML config file path
  --ui <auto|line|off>    Display mode (default: auto)
  --theme <truecolor|ansi256|ansi16>
                          Color palette (default: truecolor; aliases: original, terminal)
  --rainbow               Vary candy hues while keeping the original shading
  --no-rainbow            Use the original five colors (default)
  --size <auto|full|mini> Display size (default: auto; mini for height < 25)
  --align <left|center|right>
                          Horizontal alignment of the animation (default: left)
  --view <eshop|raw>      Initial view (toggle with Tab or v)
  --click-to-open         Wait for click/Enter/Space on wrapped gift (default)
  --no-wait-click         Do not wait for click after wrapping
  --auto-open <SECS>      Auto-open gift after SECS (0 = disabled)
  --no-final-animation    Skip catch-up and wrap/open animation
  --sfx-dir <DIR>         Enable WAV sound effects from DIR
  --no-sfx                Disable sound effects
  -h, --help              Show this help
"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn parse_wrap_command() {
        let p = parse_cli(&s(&[
            "--theme",
            "terminal",
            "--no-wait-click",
            "--",
            "curl.exe",
            "-fL",
            "https://example.org/a",
        ]))
        .unwrap();
        assert_eq!(p.config.theme, Theme::Ansi16);
        assert!(!p.config.click_to_open);
        match p.command {
            CommandKind::Wrap { program, args } => {
                assert_eq!(program, "curl.exe");
                assert_eq!(args, vec!["-fL", "https://example.org/a"]);
            }
            _ => panic!("expected wrap"),
        }
    }

    #[test]
    fn parse_pipe_and_demo() {
        let p = parse_cli(&s(&["pipe", "--total", "1234"])).unwrap();
        assert!(matches!(p.command, CommandKind::Pipe { total: Some(1234) }));

        let d = parse_cli(&s(&["demo", "--size", "mini", "--duration", "5.5", "--loop"])).unwrap();
        assert_eq!(d.config.size_mode, SizeMode::Mini);
        match d.command {
            CommandKind::Demo {
                loop_mode,
                duration,
            } => {
                assert!(loop_mode);
                assert!((duration - 5.5).abs() < 1e-9);
            }
            _ => panic!("expected demo"),
        }
    }

    #[test]
    fn rainbow_flags_respect_command_boundaries() {
        assert!(!AppConfig::default().rainbow);
        assert!(parse_cli(&s(&["demo", "--rainbow"])).unwrap().config.rainbow);
        assert!(parse_cli(&s(&["pipe", "--rainbow"])).unwrap().config.rainbow);
        let p = parse_cli(&s(&["--rainbow", "--no-rainbow", "--", "curl", "--rainbow"])).unwrap();
        assert!(!p.config.rainbow);
    }

    #[test]
    fn alignment_flags() {
        assert_eq!(AppConfig::default().align, Align::Left);
        for (args, expected) in [
            (s(&["--align", "right", "--", "curl"]), Align::Right),
            (s(&["demo", "--align", "center"]), Align::Center),
            (s(&["pipe", "--align", "left"]), Align::Left),
        ] {
            assert_eq!(parse_cli(&args).unwrap().config.align, expected);
        }
        assert!(parse_cli(&s(&["demo", "--align"])).is_err());
        assert!(parse_cli(&s(&["--align", "bad", "demo"])).is_err());
    }

    #[test]
    fn mini_shapes_are_nonempty_unique_single_cell_characters() {
        assert_eq!(parse_mini_shapes(s(&["●", "+", "●"])).unwrap(), ['●', '+']);
        assert_eq!(parse_mini_shapes(s(&["*"])).unwrap(), ['*']);
        assert!(parse_mini_shapes(vec![]).is_err());
        for value in ["", "ab", " ", "\n", "\x1b", "\u{0301}", "字", "🍬"] {
            assert!(parse_mini_shapes(s(&[value])).is_err(), "{value:?}");
        }
        let example: FileConfig = toml::from_str(include_str!("../config.example.toml")).unwrap();
        let mut cfg = AppConfig::default();
        apply_file_config(&mut cfg, example).unwrap();
        assert_eq!(cfg.mini_shapes, DEFAULT_MINI_SHAPES);
    }

    #[test]
    fn parse_toml_config() {
        let fc: FileConfig = toml::from_str(
            r#"
[ui]
theme = "terminal"
rainbow = true
size = "mini"
align = "right"
click_to_open = false
auto_open_seconds = 2.5

[mini]
shapes = ["a", "b", "c"]

[audio]
enabled = true
volume = 0.5
sfx_dir = "sfx"
"#,
        )
        .unwrap();
        let mut cfg = AppConfig::default();
        apply_file_config(&mut cfg, fc).unwrap();
        assert_eq!(cfg.mini_shapes, ['a', 'b', 'c']);
        assert_eq!(cfg.theme, Theme::Ansi16);
        assert!(cfg.rainbow);
        assert_eq!(cfg.size_mode, SizeMode::Mini);
        assert_eq!(cfg.align, Align::Right);
        assert!(!cfg.click_to_open);
        assert!((cfg.auto_open_seconds - 2.5).abs() < 1e-9);
        assert!(cfg.sfx_enabled);
        assert!((cfg.sfx_volume - 0.5).abs() < 1e-6);
        assert_eq!(cfg.sfx_dir, Some(PathBuf::from("sfx")));
    }
}
