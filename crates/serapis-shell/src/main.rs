//! The `serapis-shell` binary: open the management window and any requested task windows.

fn main() -> eframe::Result<()> {
    let mut launches = Vec::new();
    let mut data_dir = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(argument) = args.next() {
        match argument.to_string_lossy().as_ref() {
            "--launch" => {
                if let Some(package) = args.next() {
                    launches.push(package.to_string_lossy().into_owned());
                }
            }
            "--data-dir" => data_dir = args.next().map(std::path::PathBuf::from),
            _ => {}
        }
    }
    let data_dir = data_dir.unwrap_or_else(serapis_cli::commands::default_data_dir);
    eprintln!(
        "shell starting with {} initial launch(es) from {}",
        launches.len(),
        data_dir.display()
    );
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([420.0, 720.0])
            .with_min_inner_size([320.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Serapis",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(serapis_shell::window::App::with_launches(
                data_dir, launches,
            )))
        }),
    )
}
