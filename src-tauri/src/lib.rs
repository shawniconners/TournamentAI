mod background;
mod installation;
mod monitor;
use tauri::Emitter;

pub fn entry() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Err(error) = installation::apply_test_scope() {
        if args.is_empty() || args == ["--monitor"] {
            background::show_error(&error);
        }
        std::process::exit(1);
    }
    if args == ["--monitor"] {
        run();
    } else {
        let result = match args.first().map(String::as_str) {
            Some("--prepare-update") => background::prepare_update(),
            Some("--configure-test") if args.len() == 3 => {
                installation::write_test_scope(&args[1], args[2].clone().into())
            }
            Some("--remove-startup-if-owned") => installation::remove_startup_if_owned(),
            Some("--set-startup") if args.len() == 2 => match args[1].as_str() {
                "true" => installation::startup_set(true),
                "false" => installation::startup_set(false),
                _ => Err("Invalid startup preference".into()),
            },
            Some("--background") if args.len() == 1 => background::run(false),
            Some("--tray-attach") if args.len() == 1 => background::attach(),
            None => background::run(true),
            _ => Err("Unsupported TournamentAI launcher arguments".into()),
        };
        if let Err(error) = result {
            eprintln!("{error}");
            // Installer/silent commands communicate by exit status; no blocking UI.
            if args.is_empty() {
                background::show_error(&error);
            }
            std::process::exit(if error.contains("runtime_busy") {
                42
            } else {
                1
            });
        }
    }
}

pub fn run() {
    tauri::Builder::default()
        .manage(monitor::Monitor::default())
        .on_window_event(|window, event| {
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_)
            ) {
                let visible =
                    window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true);
                let _ = window.emit("monitor-visibility", visible);
            }
        })
        .invoke_handler(tauri::generate_handler![
            monitor::monitor_observe,
            monitor::monitor_control,
            monitor::monitor_launch,
            monitor::monitor_owner_tools,
            monitor::monitor_installation
        ])
        .run(tauri::generate_context!())
        .expect("Unable to start TournamentAI");
}
