//! The M0 driver.
//!
//! Just two jobs: print a launch plan a human can check, and judge the evidence from one
//! attempt. It does not run crosvm, the commands that run are still typed or called from a
//! script, so every M0 step can be repeated by hand.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use serapis_hypervisor::probe::{self, Evidence};
use serapis_hypervisor::{Backend, GpuMode, LaunchSpec, image};

const USAGE: &str = "\
serapis-m0 - feasibility spike driver

  serapis-m0 plan --backend <kvm|whpx> --root <dir> [--mem <mb>] [--profile <name>]
                  [--gpu host|guest|none]
  serapis-m0 assess --log <file> [--booted] [--screencap] [--frames <n>] [--fps <n>]
  serapis-m0 image build --vendor <dir> --out <dir> [--bootconfig <file>]

plan    prints the crosvm arguments and writes plan.json under --root
assess  classifies one attempt into hypothesis A/B/C/D
image   assembles the kernel, ramdisk and raw disk for a direct kernel boot

Exit codes: 0 pass, 1 fail, 2 wrong usage, 3 prerequisites not met.";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("plan") => run_plan(&args[1..]),
        Some("assess") => run_assess(&args[1..]),
        Some("image") => run_image(&args[1..]),
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("unknown command: {other}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn run_plan(args: &[String]) -> ExitCode {
    let mut backend = None;
    let mut root = None;
    let mut memory_mb = 3072;
    let mut profile = "phone".to_owned();
    let mut gpu = GpuMode::None;

    let mut index = 0;
    while index < args.len() {
        let Some(value) = args.get(index + 1) else {
            eprintln!("option {} needs a value", args[index]);
            return ExitCode::from(2);
        };
        match args[index].as_str() {
            "--backend" => backend = Backend::from_name(value),
            "--root" => root = Some(PathBuf::from(value)),
            "--mem" => {
                memory_mb = match value.parse() {
                    Ok(megabytes) => megabytes,
                    Err(_) => {
                        eprintln!("--mem needs a number: {value}");
                        return ExitCode::from(2);
                    }
                }
            }
            "--profile" => profile.clone_from(value),
            "--gpu" => {
                gpu = match GpuMode::from_name(value) {
                    Some(mode) => mode,
                    None => {
                        eprintln!("--gpu must be host, guest or none: {value}");
                        return ExitCode::from(2);
                    }
                }
            }
            other => {
                eprintln!("unknown option: {other}");
                return ExitCode::from(2);
            }
        }
        index += 2;
    }

    let (Some(backend), Some(root)) = (backend, root) else {
        eprintln!("--backend and --root are required\n\n{USAGE}");
        return ExitCode::from(2);
    };
    if !backend.is_crosvm() {
        eprintln!("the qemu backend uses its own argument path; M0 only runs crosvm");
        return ExitCode::from(3);
    }

    let spec = LaunchSpec::headless_m0(backend, &root, memory_mb, &profile).with_gpu(gpu);
    let violations = spec.validate();
    if !violations.is_empty() {
        for violation in &violations {
            eprintln!("violation: {violation:?}");
        }
        return ExitCode::from(3);
    }

    println!("crosvm {}", shell_join(&spec.argv_display()));
    println!(
        "\n# VMM control: crosvm_control at {}",
        spec.control_socket.display()
    );
    println!(
        "# graphics mode: {} (no --gpu means no GPU device)",
        spec.gpu
    );

    if let Err(error) = fs::create_dir_all(&root) {
        eprintln!("cannot create {}: {error}", root.display());
        return ExitCode::from(1);
    }

    let argv = spec.argv_display();
    if let Err(error) = fs::write(root.join("argv.txt"), argv.join("\n") + "\n") {
        eprintln!("cannot write argv.txt: {error}");
        return ExitCode::from(1);
    }
    let plan = format!(
        "{{\n  \"backend\": \"{}\",\n  \"gpu\": \"{}\",\n  \"memory_mb\": {},\n  \"vcpus\": {},\n  \"net\": \"{}\",\n  \"argv\": {}\n}}\n",
        backend,
        spec.gpu,
        spec.memory_mb,
        spec.vcpus,
        spec.net.as_str(),
        json_array(&spec.argv_display())
    );
    if let Err(error) = fs::write(root.join("plan.json"), plan) {
        eprintln!("cannot write plan.json: {error}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

fn run_image(args: &[String]) -> ExitCode {
    let mut vendor: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut bootconfig: Option<PathBuf> = None;

    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "build" => {}
            "--vendor" | "--out" | "--bootconfig" => {
                let Some(value) = args.get(index + 1) else {
                    eprintln!("option {} needs a value", args[index]);
                    return ExitCode::from(2);
                };
                match args[index].as_str() {
                    "--vendor" => vendor = Some(PathBuf::from(value)),
                    "--out" => out = Some(PathBuf::from(value)),
                    _ => bootconfig = Some(PathBuf::from(value)),
                }
                index += 1;
            }
            other => {
                eprintln!("unknown option: {other}\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
        index += 1;
    }

    let (Some(vendor), Some(out)) = (vendor, out) else {
        eprintln!("--vendor and --out are required\n\n{USAGE}");
        return ExitCode::from(2);
    };

    // Without --bootconfig, the build uses the compiled-in data/bootconfig.txt.
    let override_text = match bootconfig {
        Some(path) => match fs::read(&path) {
            Ok(text) => Some(text),
            Err(error) => {
                eprintln!("cannot read {}: {error}", path.display());
                return ExitCode::from(1);
            }
        },
        None => None,
    };

    match image::build(&vendor, &out, override_text.as_deref()) {
        Ok(artifacts) => {
            for artifact in artifacts {
                println!(
                    "{:<24} {:>12}  {}",
                    artifact.name, artifact.bytes, artifact.note
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("image build failed: {error}");
            ExitCode::from(1)
        }
    }
}

fn run_assess(args: &[String]) -> ExitCode {
    let mut log_path = None;
    let mut evidence = Evidence::default();
    let mut boot_claimed = false;
    let mut screencap_claimed = false;

    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--booted" => boot_claimed = true,
            "--screencap" => screencap_claimed = true,
            "--frames" | "--fps" | "--log" => {
                let Some(value) = args.get(index + 1) else {
                    eprintln!("option {} needs a value", args[index]);
                    return ExitCode::from(2);
                };
                match args[index].as_str() {
                    "--log" => log_path = Some(PathBuf::from(value)),
                    "--frames" => {
                        evidence.window_frames = match value.parse() {
                            Ok(count) => count,
                            Err(_) => {
                                eprintln!("--frames needs a number: {value}");
                                return ExitCode::from(2);
                            }
                        }
                    }
                    "--fps" => {
                        evidence.fps = match value.parse() {
                            Ok(fps) => Some(fps),
                            Err(_) => {
                                eprintln!("--fps needs a number: {value}");
                                return ExitCode::from(2);
                            }
                        }
                    }
                    _ => {}
                }
                index += 1;
            }
            other => {
                eprintln!("unknown option: {other}");
                return ExitCode::from(2);
            }
        }
        index += 1;
    }

    let Some(path) = log_path else {
        eprintln!("--log is required\n\n{USAGE}");
        return ExitCode::from(2);
    };
    let log = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("cannot read {}: {error}", path.display());
            return ExitCode::from(1);
        }
    };

    // The caller's claim has to be provable from the given file. Without this gate,
    // `--booted --screencap --frames 1` prints `pass` for a run that never booted.
    if evidence.window_frames > 0 && !screencap_claimed {
        eprintln!(
            "--frames {} without --screencap is meaningless",
            evidence.window_frames
        );
        return ExitCode::from(2);
    }
    if boot_claimed && !probe::log_shows_boot(&log) {
        eprintln!(
            "--booted was given, but {} does not contain a boot marker \
             (boot_completed or a finished SurfaceFlinger read); \
             rerun without --booted or use another guest log",
            path.display()
        );
        return ExitCode::from(2);
    }
    if boot_claimed && !log.contains("zygote") {
        eprintln!(
            "{} contains a boot marker without a zygote trace; not a complete guest log",
            path.display()
        );
        return ExitCode::from(2);
    }

    evidence.log = &log;
    // Match the strength of the `--booted` gate above: a bare marker is not enough, because
    // SurfaceFlinger appears in a non-booting comparison log. The inferred boot state must also
    // see the zygote trace, or omitting `--booted` would reach the same false pass.
    evidence.guest_booted = probe::log_shows_boot(&log) && log.contains("zygote");
    evidence.screenshot_nonblank = screencap_claimed;

    let verdict = probe::assess(&evidence);
    println!("hypothesis: {}", verdict.hypothesis);
    for line in &verdict.evidence {
        println!("evidence:   {line}");
    }
    println!("action:     {}", verdict.hypothesis.advice());

    if verdict.is_pass() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn shell_join(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.contains(' ') {
                format!("\"{arg}\"")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn json_array(items: &[String]) -> String {
    let body = items
        .iter()
        .map(|item| format!("\"{}\"", item.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{body}]")
}
