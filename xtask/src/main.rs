//! Development tasks that are not worth a separate shell script per OS.
//!
//! `cargo xtask <task>` runs from anywhere inside the repository.

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use sha2::{Digest, Sha256};

const USAGE: &str = "\
cargo xtask <task>

  docs   check links, encoding, and line endings across the documentation
  fmt    format the whole workspace
  ci     run the same gate as CI: fmt, clippy, test, docs, language
  vm-test  run the CLI acceptance steps against a booted VM (needs a KVM host)
  package  build the portable Windows alpha zip under dist/ (needs SERAPIS_CROSVM)
  help   print this message";

fn main() -> ExitCode {
    let task = env::args().nth(1).unwrap_or_else(|| "help".to_owned());
    match task.as_str() {
        "docs" => run_docs(),
        "fmt" => exit(run("cargo", &["fmt", "--all"])),
        "ci" => run_ci(),
        "vm-test" => run_vm_test(),
        "package" => run_package(),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("unknown task: {other}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is always inside the workspace")
        .to_path_buf()
}

fn exit(code: i32) -> ExitCode {
    if code == 0 {
        ExitCode::SUCCESS
    } else {
        // A gate maps any failure to 1; `code as u8` would truncate a status such as 256 to 0.
        ExitCode::FAILURE
    }
}

fn run_docs() -> ExitCode {
    exit(python_module("tools.check_docs"))
}

/// Runs a Python module from the repository root, trying `python` then `python3`.
///
/// Returns the module exit code, or `3` when no interpreter is found.
fn python_module(module: &str) -> i32 {
    // Windows installs `python`; many Linux distributions only have `python3`. `python` may be a
    // Python 2 interpreter that cannot import these modules, so remember its failure and give
    // `python3` a chance before returning.
    let mut first_failure: Option<i32> = None;
    for candidate in ["python", "python3"] {
        let status = Command::new(candidate)
            .args(["-m", module])
            .current_dir(root())
            .status();

        match status {
            Ok(status) if status.success() => return 0,
            Ok(status) => {
                if first_failure.is_none() {
                    first_failure = Some(status.code().unwrap_or(1));
                }
            }
            Err(_) => continue,
        }
    }

    if let Some(code) = first_failure {
        return code;
    }
    eprintln!("python not found; install Python 3 or run `python -m {module}` yourself");
    3
}

fn run_ci() -> ExitCode {
    let steps: [(&str, &[&str]); 3] = [
        ("cargo", &["fmt", "--all", "--check"]),
        (
            "cargo",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        ),
        ("cargo", &["test", "--workspace"]),
    ];

    for (program, args) in steps {
        let code = run(program, args);
        if code != 0 {
            return ExitCode::FAILURE;
        }
    }
    for module in ["tools.check_docs", "tools.i18n_audit"] {
        let code = python_module(module);
        if code != 0 {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// The L3 acceptance steps of Task 13. It needs a booted VM and the `serapis-cli` binary;
/// it runs each CLI command with `--json` and writes the output into `run/evidence/`.
fn run_vm_test() -> ExitCode {
    let evidence = root().join("run").join("evidence");
    if let Err(error) = std::fs::create_dir_all(&evidence) {
        eprintln!("cannot create {}: {error}", evidence.display());
        return ExitCode::from(3);
    }

    let steps: [(&str, &[&str]); 4] = [
        ("init.json", &["init", "--json"]),
        ("session-start.json", &["session", "start", "--json"]),
        (
            "app-launch.json",
            &["app", "launch", "org.example", "--json"],
        ),
        (
            "app-shot.json",
            &[
                "app",
                "shot",
                "org.example",
                "--json",
                "--output",
                "run/evidence/shot.png",
            ],
        ),
    ];

    for (file, args) in steps {
        println!("$ serapis {}", args.join(" "));
        let output = match Command::new("cargo")
            .args(["run", "--quiet", "-p", "serapis-cli", "--"])
            .args(args)
            .current_dir(root())
            .output()
        {
            Ok(output) => output,
            Err(error) => {
                eprintln!("failed to run serapis {}: {error}", args.join(" "));
                return ExitCode::from(3);
            }
        };

        // Write the output even on failure, so the evidence shows what went wrong.
        if let Err(error) = std::fs::write(evidence.join(file), &output.stdout) {
            eprintln!("cannot write {file}: {error}");
            return ExitCode::from(3);
        }
        if !output.status.success() {
            eprintln!("serapis {} exited with {}", args.join(" "), output.status);
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
            return ExitCode::from(1);
        }
    }

    ExitCode::SUCCESS
}

/// Build the portable Windows alpha zip under `dist/`.
///
/// Needs the pinned `crosvm.exe` at `SERAPIS_CROSVM`. Ships the two Serapis binaries, crosvm and
/// the two runtime DLLs it loads from its own directory, the sensors host script, the launcher and
/// preflight, the licence files, a short README, and a `SHA256SUMS`. The packaged crosvm is
/// started once (`version`) so a missing runtime library fails the package instead of the user.
fn run_package() -> ExitCode {
    let root = root();
    let version = env!("CARGO_PKG_VERSION");
    let name = std::format!("serapis-{version}-alpha-win-x64");
    let dist = root.join("dist");
    let stage = dist.join(&name);

    let Some(crosvm) = env::var_os("SERAPIS_CROSVM").map(PathBuf::from) else {
        eprintln!("set SERAPIS_CROSVM to the pinned crosvm.exe");
        return ExitCode::FAILURE;
    };
    if !crosvm.is_file() {
        eprintln!("crosvm not found at {}", crosvm.display());
        return ExitCode::FAILURE;
    }
    // crosvm loads its runtime libraries from its own directory; remember it before the path is
    // moved into the copy list below.
    let crosvm_dir = crosvm
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    if run(
        "cargo",
        &[
            "build",
            "--release",
            "--bin",
            "serapis",
            "--bin",
            "serapis-supervisor",
        ],
    ) != 0
    {
        return ExitCode::FAILURE;
    }

    let _ = fs::remove_dir_all(&stage);
    if let Err(error) = fs::create_dir_all(&stage) {
        eprintln!("cannot create {}: {error}", stage.display());
        return ExitCode::FAILURE;
    }

    let release = root.join("target").join("release");
    let entries: [(PathBuf, &str); 8] = [
        (release.join("serapis.exe"), "serapis.exe"),
        (
            release.join("serapis-supervisor.exe"),
            "serapis-supervisor.exe",
        ),
        (crosvm, "crosvm.exe"),
        (
            root.join("tools/m0/sensors_host_win.py"),
            "sensors_host_win.py",
        ),
        (root.join("tools/windows/launcher.ps1"), "launcher.ps1"),
        (
            root.join("tools/windows/preflight-windows.ps1"),
            "preflight-windows.ps1",
        ),
        (root.join("LICENSE"), "LICENSE"),
        (root.join("NOTICE"), "NOTICE"),
    ];
    for (source, file) in &entries {
        if let Err(error) = fs::copy(source, stage.join(file)) {
            eprintln!("cannot copy {}: {error}", source.display());
            return ExitCode::FAILURE;
        }
    }
    let _ = fs::copy(root.join("ATTRIBUTION.md"), stage.join("ATTRIBUTION.md"));

    // crosvm loads these two libraries from its own directory; without them Windows fails it with
    // STATUS_DLL_NOT_FOUND before it prints anything. Copy them, then prove the packaged crosvm
    // starts, so a missing library cannot ship unnoticed.
    for dll in ["libslirp-0.dll", "r8Brain.dll"] {
        let source = crosvm_dir.join(dll);
        if !source.is_file() {
            eprintln!(
                "crosvm runtime {dll} is missing next to {}",
                crosvm_dir.display()
            );
            return ExitCode::FAILURE;
        }
        if let Err(error) = fs::copy(&source, stage.join(dll)) {
            eprintln!("cannot copy {}: {error}", source.display());
            return ExitCode::FAILURE;
        }
    }
    let packaged_crosvm = stage.join("crosvm.exe").display().to_string();
    if run(&packaged_crosvm, &["version"]) != 0 {
        eprintln!("the packaged crosvm does not start; check its runtime libraries");
        return ExitCode::FAILURE;
    }

    // Ship the alpha user docs beside the README.
    let docs_stage = stage.join("docs");
    let _ = fs::create_dir_all(&docs_stage);
    for file in [
        "quickstart.md",
        "limitations.md",
        "troubleshooting.md",
        "uninstall.md",
    ] {
        let source = root.join("docs/alpha").join(file);
        if let Err(error) = fs::copy(&source, docs_stage.join(file)) {
            eprintln!("cannot copy {}: {error}", source.display());
            return ExitCode::FAILURE;
        }
    }

    let readme = std::format!(
        "Serapis {version}-alpha (Windows x64, unsigned)\n\n\
This is an early alpha. Run preflight-windows.ps1 first, then launcher.ps1.\n\
The guest image is provided separately: `serapis init --channel <url>` (or --vendor <image-dir>).\n\
Python 3 is required: the sensors responder is a Python script.\n\
No Play Services, no ARM, no Widevine, no audio playback; see docs/limitations.md and docs/quickstart.md.\n"
    );
    if let Err(error) = fs::write(stage.join("README.txt"), readme) {
        eprintln!("cannot write README.txt: {error}");
        return ExitCode::FAILURE;
    }

    let mut files: Vec<String> = Vec::new();
    if let Ok(read) = fs::read_dir(&stage) {
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry
                .file_type()
                .map(|kind| kind.is_file())
                .unwrap_or(false)
                && name != "SHA256SUMS"
            {
                files.push(name);
            }
        }
    }
    files.sort();
    let mut lines = String::new();
    for file in &files {
        match sha256(&stage.join(file)) {
            Ok(hash) => lines.push_str(&std::format!("{hash}  {file}\n")),
            Err(error) => {
                eprintln!("cannot hash {file}: {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    if let Err(error) = fs::write(stage.join("SHA256SUMS"), lines) {
        eprintln!("cannot write SHA256SUMS: {error}");
        return ExitCode::FAILURE;
    }

    let zip = dist.join(std::format!("{name}.zip"));
    let _ = fs::remove_file(&zip);
    match Command::new("tar")
        .args(["-a", "-c", "-f"])
        .arg(&zip)
        .arg("-C")
        .arg(&dist)
        .arg(&name)
        .status()
    {
        Ok(status) if status.success() => {
            println!("packaged {}", zip.display());
            ExitCode::SUCCESS
        }
        Ok(status) => {
            eprintln!("tar exited {status}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!(
                "cannot run tar: {error}; compress {} yourself",
                stage.display()
            );
            ExitCode::FAILURE
        }
    }
}

fn sha256(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(std::format!("{:x}", hasher.finalize()))
}

/// Returns the child process exit code; `0` means pass.
fn run(program: &str, args: &[&str]) -> i32 {
    println!("$ {program} {}", args.join(" "));
    match Command::new(program)
        .args(args)
        .current_dir(root())
        .status()
    {
        Ok(status) if status.success() => 0,
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("failed to run {program}: {error}");
            3
        }
    }
}
