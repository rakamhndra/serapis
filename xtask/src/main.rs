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
  installer  build the per-user Windows installer setup exe under dist/ (needs SERAPIS_CROSVM and makensis)
  help   print this message";

const INSTALLER_SCRIPT: &str = "tools/windows/serapis.nsi";

const PACKAGE_DOCS: [&str; 4] = [
    "quickstart.md",
    "limitations.md",
    "troubleshooting.md",
    "uninstall.md",
];

const PACKAGE_TOP_LEVEL_FILES: [&str; 15] = [
    "serapis.exe",
    "serapis-supervisor.exe",
    "serapis-shell.exe",
    "crosvm.exe",
    "libslirp-0.dll",
    "r8Brain.dll",
    "Microsoft.WindowsAppRuntime.dll",
    "Microsoft.ui.xaml.dll",
    "Microsoft.Web.WebView2.Core.dll",
    "launcher.ps1",
    "preflight-windows.ps1",
    "README.txt",
    "LICENSE",
    "NOTICE",
    "ATTRIBUTION.md",
];

/// Cargo profile directories that are never part of the Windows App SDK runtime payload.
const CARGO_PROFILE_DIRS: [&str; 5] = ["build", "deps", "examples", "incremental", "doc"];

/// DLLs staged explicitly from the crosvm directory instead of taken from the release dir.
const EXPLICIT_RUNTIME_DLLS: [&str; 2] = ["libslirp-0.dll", "r8Brain.dll"];

/// True for release-root files staged by `windows-reactor-setup`: runtime DLLs and PRI files,
/// excluding the crosvm DLLs that `stage_release` copies explicitly.
fn is_windows_runtime_file(name: &str) -> bool {
    let has_runtime_extension = name.rsplit_once('.').is_some_and(|(_, extension)| {
        extension.eq_ignore_ascii_case("dll") || extension.eq_ignore_ascii_case("pri")
    });
    has_runtime_extension
        && !EXPLICIT_RUNTIME_DLLS
            .iter()
            .any(|dll| dll.eq_ignore_ascii_case(name))
}

/// True for release-root directories staged by `windows-reactor-setup`: `Microsoft.UI.Xaml`
/// resources and per-locale `.mui` resource directories. Cargo directories are excluded.
fn is_windows_runtime_dir(name: &str) -> bool {
    if CARGO_PROFILE_DIRS
        .iter()
        .any(|dir| dir.eq_ignore_ascii_case(name))
    {
        return false;
    }
    if name.eq_ignore_ascii_case("Microsoft.UI.Xaml") {
        return true;
    }
    let mut parts = name.split('-');
    let Some(language) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&language.len())
        || !language
            .chars()
            .all(|character| character.is_ascii_alphabetic())
    {
        return false;
    }
    let tags: Vec<&str> = parts.collect();
    !tags.is_empty()
        && tags.iter().all(|part| {
            (2..=8).contains(&part.len())
                && part
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric())
        })
}

fn copy_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Copies the self-contained Windows App SDK runtime staged beside `serapis-shell.exe` into the
/// shared stage: runtime DLL/PRI files at the release root and the UI/locale resource directories.
fn copy_windows_runtime(release: &Path, stage: &Path) -> Result<(), String> {
    let entries = fs::read_dir(release)
        .map_err(|error| std::format!("cannot list {}: {error}", release.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| std::format!("cannot read {}: {error}", release.display()))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| std::format!("cannot inspect {}: {error}", path.display()))?;
        if file_type.is_file() && is_windows_runtime_file(name) {
            fs::copy(&path, stage.join(name))
                .map_err(|error| std::format!("cannot copy {}: {error}", path.display()))?;
        } else if file_type.is_dir() && is_windows_runtime_dir(name) {
            copy_tree(&path, &stage.join(name))
                .map_err(|error| std::format!("cannot copy {}: {error}", path.display()))?;
        }
    }
    Ok(())
}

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
        "installer" => run_installer(),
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

/// The shared package staging directory, reused as the installer payload.
///
/// Needs the patched `crosvm.exe` at `SERAPIS_CROSVM`. Ships the three Serapis binaries, crosvm
/// and the two runtime DLLs it loads from its own directory, the launcher and preflight, the
/// licence files, a short README, the alpha docs, and a `SHA256SUMS` covering every packed file.
/// The packaged crosvm is started once (`version`) so a missing runtime library fails the package
/// instead of the user.
fn stage_release(root: &Path, version: &str, name: &str) -> Result<PathBuf, String> {
    let stage = root.join("dist").join(name);
    let Some(crosvm) = env::var_os("SERAPIS_CROSVM").map(PathBuf::from) else {
        return Err("set SERAPIS_CROSVM to the pinned crosvm.exe".to_owned());
    };
    if !crosvm.is_file() {
        return Err(std::format!("crosvm not found at {}", crosvm.display()));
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
        return Err("release build failed".to_owned());
    }

    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage)
        .map_err(|error| std::format!("cannot create {}: {error}", stage.display()))?;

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
        fs::copy(source, stage.join(file))
            .map_err(|error| std::format!("cannot copy {}: {error}", source.display()))?;
    }
    fs::copy(root.join("ATTRIBUTION.md"), stage.join("ATTRIBUTION.md"))
        .map_err(|error| std::format!("cannot copy ATTRIBUTION.md: {error}"))?;

    // The self-contained Windows App SDK runtime staged beside serapis-shell.exe by
    // windows-reactor-setup; the shell cannot start without it.
    copy_windows_runtime(&release, &stage)?;

    // crosvm loads these two libraries from its own directory; without them Windows fails it with
    // STATUS_DLL_NOT_FOUND before it prints anything. Copy them, then prove the packaged crosvm
    // starts, so a missing library cannot ship unnoticed.
    for dll in ["libslirp-0.dll", "r8Brain.dll"] {
        let source = crosvm_dir.join(dll);
        if !source.is_file() {
            return Err(std::format!(
                "crosvm runtime {dll} is missing next to {}",
                crosvm_dir.display()
            ));
        }
        fs::copy(&source, stage.join(dll))
            .map_err(|error| std::format!("cannot copy {}: {error}", source.display()))?;
    }
    let packaged_crosvm = stage.join("crosvm.exe").display().to_string();
    if run(&packaged_crosvm, &["version"]) != 0 {
        return Err("the packaged crosvm does not start; check its runtime libraries".to_owned());
    }

    // Ship the alpha user docs beside the README.
    let docs_stage = stage.join("docs");
    fs::create_dir_all(&docs_stage)
        .map_err(|error| std::format!("cannot create {}: {error}", docs_stage.display()))?;
    for file in PACKAGE_DOCS {
        let source = root.join("docs/alpha").join(file);
        fs::copy(&source, docs_stage.join(file))
            .map_err(|error| std::format!("cannot copy {}: {error}", source.display()))?;
    }

    let readme = std::format!(
        "Serapis {version} (Windows x64, unsigned)\n\n\
This is an early alpha. The installer offers two setup choices: AOSP (recommended) or ADB-scrcpy.\n\
The shell runs in the tray on sign-in and opens the launcher window from the tray icon; the portable zip runs launcher.ps1 or serapis-shell.exe.\n\
The launcher also collects diagnostics, opens the data folder, lists apps, and installs APKs; per-app windows are hosted by the shell.\n\
The guest image is provided separately: `serapis init --channel <url>` (or --vendor <image-dir>).\n\
No Play Services, no ARM, no Widevine; Windows audio is playback-only with a launcher host volume control (microphone/capture and device picker are not implemented); see docs/limitations.md and docs/quickstart.md.\n"
    );
    fs::write(stage.join("README.txt"), readme)
        .map_err(|error| std::format!("cannot write README.txt: {error}"))?;

    let missing = missing_package_files(&stage);
    if !missing.is_empty() {
        return Err(std::format!(
            "packaged file(s) missing: {}",
            missing.join(", ")
        ));
    }

    let mut files = Vec::new();
    collect_files(&stage, "", &mut files)
        .map_err(|error| std::format!("cannot list {}: {error}", stage.display()))?;
    files.sort();
    let mut lines = String::new();
    for file in &files {
        let hash = sha256(&stage.join(file))
            .map_err(|error| std::format!("cannot hash {file}: {error}"))?;
        lines.push_str(&std::format!("{hash}  {file}\n"));
    }
    fs::write(stage.join("SHA256SUMS"), lines)
        .map_err(|error| std::format!("cannot write SHA256SUMS: {error}"))?;
    Ok(stage)
}

/// Build the portable Windows alpha zip under `dist/`.
fn run_package() -> ExitCode {
    let root = root();
    let version = env!("CARGO_PKG_VERSION");
    let name = package_stage_name(version);
    let dist = root.join("dist");
    let stage = match stage_release(&root, version, &name) {
        Ok(stage) => stage,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };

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

#[cfg(test)]
fn installer_script() -> PathBuf {
    root().join(INSTALLER_SCRIPT)
}

fn package_stage_name(version: &str) -> String {
    std::format!("serapis-{version}-win-x64")
}

fn installer_output_name(version: &str) -> String {
    std::format!("{}-setup.exe", package_stage_name(version))
}

#[derive(Debug, PartialEq, Eq)]
struct CommandSpec {
    program: PathBuf,
    args: Vec<String>,
}

fn nsis_numeric_version(version: &str) -> String {
    let mut parts = version
        .split(['-', '+'])
        .next()
        .unwrap_or(version)
        .split('.');
    let major = parts.next().unwrap_or("0");
    let minor = parts.next().unwrap_or("0");
    let patch = parts.next().unwrap_or("0");
    let build = parts.next().unwrap_or("0");
    std::format!("{major}.{minor}.{patch}.{build}")
}

fn installer_command_spec(
    makensis: &Path,
    root: &Path,
    stage: &Path,
    version: &str,
    output: &Path,
) -> CommandSpec {
    CommandSpec {
        program: makensis.to_path_buf(),
        args: vec![
            std::format!("/DVERSION={version}"),
            std::format!("/DVERSION_NUMERIC={}", nsis_numeric_version(version)),
            std::format!("/DSTAGE_DIR={}", stage.display()),
            std::format!("/DOUT_FILE={}", output.display()),
            std::format!("/DREPO_ROOT={}", root.display()),
            root.join(INSTALLER_SCRIPT).display().to_string(),
        ],
    }
}

fn find_makensis() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("MAKENSIS").map(PathBuf::from) {
        if path.is_file() {
            return Ok(path);
        }
        return Err(std::format!(
            "MAKENSIS={} does not point to makensis.exe",
            path.display()
        ));
    }
    if let Ok(output) = Command::new("makensis").arg("/VERSION").output()
        && output.status.success()
        && String::from_utf8_lossy(&output.stdout)
            .trim()
            .starts_with('v')
    {
        return Ok(PathBuf::from("makensis"));
    }
    for variable in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = env::var_os(variable) {
            let candidate = PathBuf::from(base).join("NSIS").join("makensis.exe");
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err("makensis not found; install pinned NSIS 3.x or set MAKENSIS to makensis.exe, then rerun `cargo xtask installer`".to_owned())
}

/// Build the per-user Windows installer under `dist/` from the shared package stage.
fn run_installer() -> ExitCode {
    let makensis = match find_makensis() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let root = root();
    let version = env!("CARGO_PKG_VERSION");
    let name = package_stage_name(version);
    let output = root.join("dist").join(installer_output_name(version));
    let stage = match stage_release(&root, version, &name) {
        Ok(stage) => stage,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let spec = installer_command_spec(&makensis, &root, &stage, version, &output);
    let _ = fs::remove_file(&output);
    println!("$ {} {}", spec.program.display(), spec.args.join(" "));
    match Command::new(&spec.program)
        .args(&spec.args)
        .current_dir(&root)
        .status()
    {
        Ok(status) if status.success() && output.is_file() => {
            println!("built {}", output.display());
            ExitCode::SUCCESS
        }
        Ok(status) if status.success() => {
            eprintln!(
                "makensis succeeded but {} was not written",
                output.display()
            );
            ExitCode::FAILURE
        }
        Ok(status) => {
            eprintln!("makensis exited {status}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("cannot run makensis: {error}");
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

    use super::{
        collect_files, copy_windows_runtime, installer_command_spec, installer_output_name,
        installer_script, is_windows_runtime_dir, is_windows_runtime_file, missing_package_files,
        required_package_files,
    };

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
            "Microsoft.WindowsAppRuntime.dll",
            "Microsoft.ui.xaml.dll",
            "Microsoft.Web.WebView2.Core.dll",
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

    #[test]
    fn the_windows_runtime_filter_selects_only_the_app_sdk_payload() {
        for name in [
            "Microsoft.WindowsAppRuntime.dll",
            "Microsoft.ui.xaml.dll",
            "Microsoft.Web.WebView2.Core.dll",
            "DWriteCore.dll",
            "Microsoft.UI.pri",
            "resources.pri",
        ] {
            assert!(is_windows_runtime_file(name), "{name} must be packaged");
        }
        for name in [
            "libslirp-0.dll",
            "r8Brain.dll",
            "serapis-shell.exe",
            "serapis-shell.d",
            "serapis.pdb",
            "libserapis_shell.rlib",
            ".windows-reactor-setup.lock",
        ] {
            assert!(!is_windows_runtime_file(name), "{name} must be excluded");
        }
        for name in [
            "Microsoft.UI.Xaml",
            "en-us",
            "zh-CN",
            "ca-Es-VALENCIA",
            "sr-Cyrl-RS",
            "fil-PH",
            "az-Latn-AZ",
        ] {
            assert!(is_windows_runtime_dir(name), "{name} must be packaged");
        }
        for name in [
            "build",
            "deps",
            "examples",
            "incremental",
            "doc",
            ".fingerprint",
            "Assets",
            "serapis-shell.exe",
        ] {
            assert!(!is_windows_runtime_dir(name), "{name} must be excluded");
        }
    }

    fn temp_stage(label: &str) -> TempStage {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        TempStage(std::env::temp_dir().join(std::format!(
            "serapis-xtask-{label}-{}-{unique}",
            std::process::id()
        )))
    }

    fn write_file(path: &std::path::Path, contents: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    #[test]
    fn copy_windows_runtime_packages_the_payload_and_skips_cargo_artifacts() {
        let release = temp_stage("release");
        let stage = temp_stage("stage");
        fs::create_dir_all(&stage.0).unwrap();
        for file in [
            "Microsoft.WindowsAppRuntime.dll",
            "Microsoft.ui.xaml.dll",
            "Microsoft.Web.WebView2.Core.dll",
            "Microsoft.UI.pri",
            "resources.pri",
            "libslirp-0.dll",
            "r8Brain.dll",
            "serapis-shell.exe",
            "serapis-shell.d",
            "serapis.pdb",
            "libserapis_shell.rlib",
            ".windows-reactor-setup.lock",
        ] {
            write_file(&release.0.join(file), file.as_bytes());
        }
        write_file(&release.0.join("Microsoft.UI.Xaml/Assets/map.html"), b"ui");
        write_file(
            &release.0.join("en-us/Microsoft.ui.xaml.dll.mui"),
            b"locale",
        );
        write_file(&release.0.join("ca-Es-VALENCIA/resource.mui"), b"locale");
        for dir in [
            "build",
            "deps",
            "examples",
            "incremental",
            "doc",
            ".fingerprint",
        ] {
            write_file(&release.0.join(dir).join("stray.dll"), b"cargo");
        }

        copy_windows_runtime(&release.0, &stage.0).unwrap();

        let mut packaged = Vec::new();
        collect_files(&stage.0, "", &mut packaged).unwrap();
        packaged.sort();
        assert_eq!(
            packaged,
            vec![
                "Microsoft.UI.Xaml/Assets/map.html".to_owned(),
                "Microsoft.UI.pri".to_owned(),
                "Microsoft.Web.WebView2.Core.dll".to_owned(),
                "Microsoft.WindowsAppRuntime.dll".to_owned(),
                "Microsoft.ui.xaml.dll".to_owned(),
                "ca-Es-VALENCIA/resource.mui".to_owned(),
                "en-us/Microsoft.ui.xaml.dll.mui".to_owned(),
                "resources.pri".to_owned(),
            ]
        );
        for excluded in [
            "libslirp-0.dll",
            "r8Brain.dll",
            "serapis-shell.exe",
            "serapis-shell.d",
            "serapis.pdb",
        ] {
            assert!(!stage.0.join(excluded).exists(), "{excluded} leaked");
        }
        for dir in [
            "build",
            "deps",
            "examples",
            "incremental",
            "doc",
            ".fingerprint",
        ] {
            assert!(!stage.0.join(dir).exists(), "{dir} leaked");
        }
    }

    fn read_serapis_nsi() -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tools/windows/serapis.nsi");
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    #[test]
    fn installer_output_name_is_the_setup_exe_beside_the_zip() {
        assert_eq!(
            installer_output_name("0.2.0-alpha"),
            "serapis-0.2.0-alpha-win-x64-setup.exe"
        );
    }

    #[test]
    fn installer_command_spec_passes_stage_version_and_output_to_makensis() {
        let root = std::path::Path::new("repo-root");
        let stage = root.join("dist/serapis-0.2.0-alpha-win-x64");
        let output = root.join("dist/serapis-0.2.0-alpha-win-x64-setup.exe");
        let spec = installer_command_spec(
            std::path::Path::new("makensis"),
            root,
            &stage,
            "0.2.0-alpha",
            &output,
        );
        assert_eq!(spec.program, std::path::PathBuf::from("makensis"));
        assert!(spec.args.contains(&"/DVERSION=0.2.0-alpha".to_owned()));
        assert!(spec.args.contains(&"/DVERSION_NUMERIC=0.2.0.0".to_owned()));
        assert!(
            spec.args
                .contains(&format!("/DSTAGE_DIR={}", stage.display()))
        );
        assert!(
            spec.args
                .contains(&format!("/DOUT_FILE={}", output.display()))
        );
        assert!(
            spec.args
                .contains(&format!("/DREPO_ROOT={}", root.display()))
        );
        assert_eq!(
            spec.args.last().map(String::as_str),
            Some(
                root.join("tools/windows/serapis.nsi")
                    .display()
                    .to_string()
                    .as_str()
            )
        );
        assert!(installer_script().ends_with("tools/windows/serapis.nsi"));
    }

    #[test]
    fn the_installer_script_is_per_user_and_consumes_the_shared_stage() {
        let script = read_serapis_nsi();
        for required in [
            "RequestExecutionLevel user",
            "InstallDir \"$LOCALAPPDATA\\Programs\\Serapis\"",
            "InstallDirRegKey HKCU \"Software\\Serapis\" \"InstallDir\"",
            "ReadRegStr $0 HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Serapis\" \"InstallLocation\"",
            "File /r \"${STAGE_DIR}\\*\"",
            "HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Serapis\"",
        ] {
            assert!(script.contains(required), "missing {required:?}");
        }
        for line in script.lines() {
            let code = line.trim_start();
            if code.starts_with(';') || code.starts_with('#') {
                continue;
            }
            assert!(
                !code.contains("$PROGRAMFILES") && !code.contains("HKLM"),
                "installer must stay per-user and touch no HKLM: {line}"
            );
            assert!(
                !code.contains("RequestExecutionLevel admin"),
                "installer must not request elevation"
            );
        }
    }

    #[test]
    fn the_installer_preserves_data_and_uninstall_data_is_opt_in() {
        let script = read_serapis_nsi();
        assert!(!script.contains("SetOutPath \"$LOCALAPPDATA\\Serapis\""));
        assert!(
            !script.contains("Delete \"$LOCALAPPDATA\\Serapis\""),
            "installer must never delete the data directory"
        );
        let removals: Vec<&str> = script
            .lines()
            .filter(|line| line.contains("RMDir") && line.contains("$LOCALAPPDATA\\Serapis"))
            .collect();
        assert_eq!(removals.len(), 1, "exactly one guarded data removal");
        assert!(removals[0].contains("RMDir /r \"$LOCALAPPDATA\\Serapis\""));
        assert!(
            script.contains("Also remove Serapis data and Android images"),
            "uninstall checkbox label is missing"
        );
        assert!(
            script.contains("${NSD_SetState} $RemoveDataCheckbox ${BST_UNCHECKED}"),
            "uninstall checkbox must default to unchecked"
        );
        assert!(
            script.contains("StrCmp $RemoveData \"1\""),
            "data removal must be guarded by the unchecked-by-default checkbox"
        );
    }

    #[test]
    fn the_installer_declares_numeric_and_release_version_metadata() {
        let script = read_serapis_nsi();
        for required in [
            "VIProductVersion \"${VERSION_NUMERIC}\"",
            "VIAddVersionKey /LANG=${LANG_ENGLISH} \"FileVersion\" \"${VERSION}\"",
            "VIAddVersionKey /LANG=${LANG_ENGLISH} \"ProductVersion\" \"${VERSION}\"",
        ] {
            assert!(script.contains(required), "missing {required:?}");
        }
        let section = script
            .find("Section \"Associate .apk files with Serapis\" SEC_APK")
            .unwrap();
        let on_init = script.find("Function .onInit").unwrap();
        assert!(
            section < on_init,
            "Function .onInit must follow the section declaration so ${{SEC_APK}} is defined"
        );
    }

    #[test]
    fn the_installer_creates_the_start_menu_shortcut_with_the_launcher_aumid() {
        let script = read_serapis_nsi();
        assert!(
            script.contains("CreateDirectory \"$SMPROGRAMS\\Serapis\""),
            "the launcher shortcut must live in the dedicated Serapis folder"
        );
        assert!(script.contains(
            "CreateShortcut \"$SMPROGRAMS\\Serapis\\Serapis.lnk\" \"$INSTDIR\\serapis-shell.exe\""
        ));
        assert!(
            script.contains(
                "CreateShortcut \"$DESKTOP\\Serapis.lnk\" \"$INSTDIR\\serapis-shell.exe\""
            )
        );
        assert!(script.contains("\"Serapis.Launcher\""));
        assert!(script.contains("set-shortcut-aumid.ps1"));
        assert!(script.contains("\"$SMPROGRAMS\\Serapis\\Serapis.lnk\" \"Serapis.Launcher\""));
        assert!(script.contains("\"$DESKTOP\\Serapis.lnk\" \"Serapis.Launcher\""));
        assert!(
            script.contains("RMDir /r \"$SMPROGRAMS\\Serapis\""),
            "uninstall must clean the dedicated Serapis Start Menu folder"
        );
        assert!(
            !script.contains("CreateShortcut \"$SMPROGRAMS\\Serapis.lnk\""),
            "the legacy Start Menu shortcut path must no longer be created"
        );
        let uninstall_start = script.find("Section \"Uninstall\"").unwrap();
        let install_start = script.find("Section \"Serapis\" SEC_MAIN").unwrap();
        let install_section = &script[install_start..uninstall_start];
        let uninstall_section = &script[uninstall_start..];
        assert!(
            install_section.contains("Delete \"$SMPROGRAMS\\Serapis.lnk\""),
            "install upgrade must remove the legacy Start Menu shortcut path"
        );
        assert!(
            uninstall_section.contains("Delete \"$SMPROGRAMS\\Serapis.lnk\""),
            "uninstall must remove the legacy Start Menu shortcut path"
        );
    }

    #[test]
    fn the_installer_uses_branded_pages_asks_for_the_setup_mode_and_launches_it_interactively() {
        let script = read_serapis_nsi();
        for required in [
            "MUI_ICON \"${REPO_ROOT}\\assets\\brand\\serapis.ico\"",
            "MUI_UNICON \"${REPO_ROOT}\\assets\\brand\\serapis.ico\"",
            "MUI_PAGE_WELCOME",
            "Page custom SetupPage SetupPageLeave",
            "MUI_PAGE_INSTFILES",
            "MUI_PAGE_FINISH",
            "MUI_FINISHPAGE_RUN_FUNCTION LaunchSerapisSetup",
            "AOSP (recommended)",
            "ADB-scrcpy",
            "StrCpy $SetupMode \"custom_aosp\"",
            "StrCpy $SetupMode \"my_phone\"",
            "${NSD_Check} $SetupModeAosp",
        ] {
            assert!(script.contains(required), "missing {required:?}");
        }
        let welcome = script.find("MUI_PAGE_WELCOME").unwrap();
        let setup_page = script.find("Page custom SetupPage SetupPageLeave").unwrap();
        let instfiles = script.find("MUI_PAGE_INSTFILES").unwrap();
        assert!(
            welcome < setup_page && setup_page < instfiles,
            "the setup page must sit between Welcome and InstFiles"
        );
        assert!(
            script.contains(
                "${IfNot} ${Silent}\n    Exec '\"$INSTDIR\\serapis-shell.exe\" --setup --setup-mode $SetupMode'\n  ${EndIf}"
            ),
            "setup launch must pass the selected mode and stay guarded by the silent check"
        );
        assert!(!script.contains("MUI_PAGE_COMPONENTS"));
    }

    #[test]
    fn the_installer_writes_the_setup_mode_and_tray_autostart_per_user() {
        let script = read_serapis_nsi();
        assert!(
            script.contains("WriteRegStr HKCU \"Software\\Serapis\" \"SetupMode\" \"$SetupMode\"")
        );
        assert!(script.contains(
            "WriteRegStr HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Run\" \"Serapis\" '\"$INSTDIR\\serapis-shell.exe\" --tray'"
        ));
        assert!(script.contains(
            "DeleteRegValue HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Run\" \"Serapis\""
        ));
        let uninstall_start = script.find("Section \"Uninstall\"").unwrap();
        let uninstall_section = &script[uninstall_start..];
        assert!(
            uninstall_section.contains(
                "DeleteRegValue HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Run\" \"Serapis\""
            ),
            "uninstall must remove only the Serapis tray autostart value"
        );
        assert!(
            !uninstall_section.contains(
                "DeleteRegKey HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Run\""
            ),
            "uninstall must not remove the whole Run key"
        );
    }

    #[test]
    fn the_apk_association_is_automatic_for_clean_installs_and_hkcu_only() {
        let script = read_serapis_nsi();
        assert!(
            !script.contains("Section /o "),
            "the .apk association section must not be optional"
        );
        assert!(script.contains("Section \"Associate .apk files with Serapis\" SEC_APK"));
        assert!(!script.contains("Associate .apk files?"));
        assert!(!script.contains("SectionSetFlags ${SEC_APK} ${SF_SELECTED}"));
        assert!(script.contains("HKCU \"Software\\Classes\\.apk\""));
        assert!(script.contains("HKCU \"Software\\Classes\\Serapis.APK\\shell\\open\\command\""));
        assert!(script.contains("--install-apk \"%1\""));
        assert!(script.contains("ReadRegStr $0 HKCR \".apk\""));
        assert!(script.contains("ReadRegStr $0 HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\.apk\\UserChoice\" \"ProgId\""));
        assert!(script.contains("StrCmp $0 \"Serapis.APK\" check_user_choice"));
        assert!(script.contains("StrCmp $0 \"Serapis.APK\" register_apk"));
        assert!(script.contains("Leaving it unchanged") || script.contains("leaving it unchanged"));
        let uninstall_start = script.find("Section \"Uninstall\"").unwrap();
        let uninstall_section = &script[uninstall_start..];
        assert!(uninstall_section.contains("ReadRegStr $0 HKCU \"Software\\Classes\\.apk\" \"\""));
        assert!(uninstall_section.contains("${If} $0 == \"Serapis.APK\""));
        assert!(uninstall_section.contains("DeleteRegValue HKCU \"Software\\Classes\\.apk\" \"\""));
        assert!(uninstall_section.contains("DeleteRegKey HKCU \"Software\\Classes\\Serapis.APK\""));
        assert!(
            uninstall_section
                .contains("${EndIf}\n  DeleteRegKey HKCU \"Software\\Classes\\Serapis.APK\""),
            "uninstall must remove the .apk default only inside the Serapis-owned guard"
        );
        for deferred in [".apks", ".apkm", ".xapk"] {
            assert!(
                !script.contains(deferred),
                "deferred extension {deferred} present"
            );
        }
    }
}
