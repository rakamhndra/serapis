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

const PACKAGE_DOCS: [&str; 4] = [
    "quickstart.md",
    "limitations.md",
    "troubleshooting.md",
    "uninstall.md",
];

const PACKAGE_TOP_LEVEL_FILES: [&str; 12] = [
    "serapis.exe",
    "serapis-supervisor.exe",
    "serapis-shell.exe",
    "crosvm.exe",
    "libslirp-0.dll",
    "r8Brain.dll",
    "launcher.ps1",
    "preflight-windows.ps1",
    "README.txt",
    "LICENSE",
    "NOTICE",
    "ATTRIBUTION.md",
];

fn required_package_files() -> Vec<String> {
    let mut files: Vec<String> = PACKAGE_TOP_LEVEL_FILES
        .iter()
        .map(|file| (*file).to_owned())
        .collect();
    files.extend(PACKAGE_DOCS.iter().map(|file| std::format!("docs/{file}")));
    files
}

fn missing_package_files(stage: &Path) -> Vec<String> {
    required_package_files()
        .into_iter()
        .filter(|file| !stage.join(file).is_file())
        .collect()
}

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
/// Needs the patched `crosvm.exe` at `SERAPIS_CROSVM`. Ships the three Serapis binaries, crosvm
/// and the two runtime DLLs it loads from its own directory, the launcher and preflight, the
/// licence files, a short README, the alpha docs, and a `SHA256SUMS` covering every packed file.
/// The packaged crosvm is started once (`version`) so a missing runtime library fails the package
/// instead of the user.
fn run_package() -> ExitCode {
    let root = root();
    let version = env!("CARGO_PKG_VERSION");
    let name = std::format!("serapis-{version}-win-x64");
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
            "--bin",
            "serapis-shell",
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
        (release.join("serapis-shell.exe"), "serapis-shell.exe"),
        (crosvm, "crosvm.exe"),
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
    if let Err(error) = fs::copy(root.join("ATTRIBUTION.md"), stage.join("ATTRIBUTION.md")) {
        eprintln!("cannot copy ATTRIBUTION.md: {error}");
        return ExitCode::FAILURE;
    }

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
    if let Err(error) = fs::create_dir_all(&docs_stage) {
        eprintln!("cannot create {}: {error}", docs_stage.display());
        return ExitCode::FAILURE;
    }
    for file in PACKAGE_DOCS {
        let source = root.join("docs/alpha").join(file);
        if let Err(error) = fs::copy(&source, docs_stage.join(file)) {
            eprintln!("cannot copy {}: {error}", source.display());
            return ExitCode::FAILURE;
        }
    }

    let readme = std::format!(
        "Serapis {version} (Windows x64, unsigned)\n\n\
This is an early alpha. Run launcher.ps1 (or serapis-shell.exe) to open the GUI launcher, then use Start Serapis.\n\
The launcher also collects diagnostics, opens the data folder, lists apps, and installs APKs; per-app windows are hosted by the shell.\n\
The guest image is provided separately: `serapis init --channel <url>` (or --vendor <image-dir>).\n\
No Play Services, no ARM, no Widevine, no audio playback; see docs/limitations.md and docs/quickstart.md.\n"
    );
    if let Err(error) = fs::write(stage.join("README.txt"), readme) {
        eprintln!("cannot write README.txt: {error}");
        return ExitCode::FAILURE;
    }

    let missing = missing_package_files(&stage);
    if !missing.is_empty() {
        eprintln!("packaged file(s) missing: {}", missing.join(", "));
        return ExitCode::FAILURE;
    }

    let mut files = Vec::new();
    if let Err(error) = collect_files(&stage, "", &mut files) {
        eprintln!("cannot list {}: {error}", stage.display());
        return ExitCode::FAILURE;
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

fn collect_files(dir: &Path, prefix: &str, files: &mut Vec<String>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = if prefix.is_empty() {
            name
        } else {
            std::format!("{prefix}/{name}")
        };
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect_files(&entry.path(), &relative, files)?;
        } else if kind.is_file() && relative != "SHA256SUMS" {
            files.push(relative);
        }
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::{collect_files, missing_package_files, required_package_files};

    struct TempStage(PathBuf);

    impl Drop for TempStage {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_package_manifest_lists_every_required_file() {
        let files = required_package_files();
        for required in [
            "serapis.exe",
            "serapis-supervisor.exe",
            "serapis-shell.exe",
            "crosvm.exe",
            "libslirp-0.dll",
            "r8Brain.dll",
            "launcher.ps1",
            "preflight-windows.ps1",
            "README.txt",
            "LICENSE",
            "NOTICE",
            "ATTRIBUTION.md",
            "docs/quickstart.md",
            "docs/limitations.md",
            "docs/troubleshooting.md",
            "docs/uninstall.md",
        ] {
            assert!(
                files.iter().any(|file| file == required),
                "missing package file {required}"
            );
        }
        let mut deduped = files.clone();
        deduped.sort();
        deduped.dedup();
        assert_eq!(deduped.len(), files.len(), "duplicate package entries");
    }

    #[test]
    fn missing_package_files_detects_an_incomplete_stage() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let stage = TempStage(std::env::temp_dir().join(std::format!(
            "serapis-xtask-package-test-{}-{unique}",
            std::process::id()
        )));
        for file in required_package_files() {
            let path = stage.0.join(&file);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, b"x").unwrap();
        }
        assert!(missing_package_files(&stage.0).is_empty());

        let mut collected = Vec::new();
        collect_files(&stage.0, "", &mut collected).unwrap();
        assert!(collected.iter().any(|file| file == "docs/quickstart.md"));

        fs::write(stage.0.join("SHA256SUMS"), b"x").unwrap();
        collected.clear();
        collect_files(&stage.0, "", &mut collected).unwrap();
        assert!(!collected.iter().any(|file| file == "SHA256SUMS"));

        fs::remove_file(stage.0.join("serapis-shell.exe")).unwrap();
        assert_eq!(
            missing_package_files(&stage.0),
            vec!["serapis-shell.exe".to_owned()]
        );
    }
}
