#![cfg_attr(windows, windows_subsystem = "windows")]

mod animation;
#[cfg(windows)]
mod countdown;
#[cfg(windows)]
mod live_feed;
#[cfg(windows)]
mod live_session;
mod motion;
#[cfg(windows)]
mod native;
mod pack;
#[cfg(windows)]
mod receiver;

use std::{env, fs, path::PathBuf};

const DEMO: &str = include_str!("../scenarios/showcase.json");
const HELP: &str = "eFishient · Rust 桌面版\n\n双击连接本机 Codex，从通知区域选择会话。\n\n--live   实时模式（默认）\n--demo   离线完整动作展演\n--pack <清单.json>   可重复指定，以参数顺序装入动画包\n--scenario <回放.json>   指定离线事件\n--trace <记录.jsonl>   记录状态变化\n--exit-after-ms <毫秒>   定时退出\n--validate-pack <清单.json>   校验动画包后退出";

#[derive(Default)]
struct Options {
    packs: Vec<PathBuf>,
    scenario: Option<PathBuf>,
    trace: Option<PathBuf>,
    exit_after_ms: Option<u64>,
    validate: Option<PathBuf>,
    help: bool,
    live: bool,
    demo: bool,
}

fn arguments() -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = env::args_os().skip(1);
    while let Some(argument) = args.next() {
        let option = argument.to_str().ok_or("参数名称不是有效文本")?;
        if matches!(option, "--help" | "-h") {
            options.help = true;
            continue;
        }
        if option == "--demo" || option == "--live" {
            options.demo |= option == "--demo";
            options.live |= option == "--live";
            continue;
        }
        if !matches!(
            option,
            "--pack" | "--scenario" | "--trace" | "--exit-after-ms" | "--validate-pack"
        ) {
            return Err(format!("未知选项 {option}"));
        }
        let value = args.next().ok_or_else(|| format!("{option} 缺少参数"))?;
        match option {
            "--pack" => options.packs.push(value.into()),
            "--validate-pack" => options.validate = Some(value.into()),
            "--scenario" => options.scenario = Some(value.into()),
            "--trace" => options.trace = Some(value.into()),
            "--exit-after-ms" => {
                options.exit_after_ms = Some(
                    value
                        .to_str()
                        .and_then(|s| s.parse().ok())
                        .filter(|n| *n > 0)
                        .ok_or("退出时间须为正整数毫秒")?,
                );
            }
            _ => unreachable!(),
        }
    }
    if options.live && (options.demo || options.scenario.is_some()) {
        return Err("实时模式与离线展演不能同时选择".into());
    }
    Ok(options)
}

fn default_packs() -> Result<Vec<PathBuf>, String> {
    let exe = env::current_exe().map_err(|error| error.to_string())?;
    let portable = exe.with_file_name("packs");
    let directory = if cfg!(debug_assertions) && !portable.is_dir() {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/packs")
    } else {
        portable
    };
    // The catalog specifies launch order. A character or clip name never selects code.
    let catalog = if directory.join("catalog.txt").is_file() {
        fs::read_to_string(directory.join("catalog.txt")).map_err(|error| error.to_string())?
    } else {
        include_str!("../../assets/packs/catalog.txt").to_owned()
    };
    let files: Vec<_> = catalog
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|name| directory.join(name))
        .collect();
    if files.is_empty() {
        return Err("动画包目录为空，请检查 packs/catalog.txt".into());
    }
    Ok(files)
}

#[cfg(windows)]
fn run() -> Result<(), String> {
    let options = arguments()?;
    if options.help {
        println!("{HELP}");
        return Ok(());
    }
    if let Some(path) = options.validate {
        let pack = pack::Pack::load(&path)?;
        println!("OK {} ({})", pack.name, pack.id);
        return Ok(());
    }
    let live = !options.demo && options.scenario.is_none();
    let _instance = if live {
        match native::live_tray::acquire_instance()? {
            Some(guard) => Some(guard),
            None => return Ok(()),
        }
    } else {
        None
    };
    let paths = if options.packs.is_empty() {
        default_packs()?
    } else {
        options.packs
    };
    let mut packs = Vec::with_capacity(paths.len());
    for path in paths {
        let pack =
            pack::Pack::load(&path).map_err(|error| format!("{}\n{error}", path.display()))?;
        if packs
            .iter()
            .any(|existing: &pack::Pack| existing.id == pack.id)
        {
            return Err(format!("动画包 ID 重复：{}", pack.id));
        }
        packs.push(pack);
    }
    let native_options = native::NativeOptions {
        trace: options.trace,
        exit_after_ms: options.exit_after_ms,
    };
    if live {
        return native::run_live(packs, native_options);
    }
    let scenario = match options.scenario {
        Some(path) => fs::read_to_string(&path)
            .map_err(|error| format!("读回放文件 {} 失败：{error}", path.display()))?,
        None => DEMO.to_owned(),
    };
    native::run(packs, motion::Scenario::parse(&scenario)?, native_options)
}

#[cfg(windows)]
fn main() {
    use windows::{
        Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
        core::HSTRING,
    };
    if let Err(error) = run() {
        eprintln!("{error}");
        if env::args_os().len() == 1 {
            unsafe {
                MessageBoxW(
                    None,
                    &HSTRING::from(error),
                    &HSTRING::from("eFishient"),
                    MB_ICONERROR | MB_OK,
                )
            };
        }
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("桌面角色需要 Windows。");
    std::process::exit(1);
}
