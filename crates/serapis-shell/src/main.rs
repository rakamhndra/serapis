//! The `serapis-shell` binary: open the management window and any requested task windows.

fn main() -> eframe::Result<()> {
    let parsed = match serapis_shell::launcher::parse_shell_args(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    let data_dir = parsed
        .data_dir
        .unwrap_or_else(serapis_cli::commands::default_data_dir);
    eprintln!(
        "shell starting with {} initial launch(es) from {}",
        parsed.launches.len(),
        data_dir.display()
    );
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([420.0, 720.0])
            .with_min_inner_size([320.0, 480.0])
            .with_icon(serapis_shell::brand::icon_data())
            .with_visible(false),
        ..Default::default()
    };
    let launches = parsed.launches;
    let install_apk = parsed.install_apk;

    eframe::run_native(
        serapis_shell::launcher::LAUNCHER_WINDOW_TITLE,
        options,
        Box::new(move |_cc| {
            Ok(Box::new(serapis_shell::window::App::with_launches_and_apk(
                data_dir,
                launches,
                install_apk,
            )))
        }),
    )
}
