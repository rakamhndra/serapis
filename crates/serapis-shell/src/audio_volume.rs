//! Host playback volume for the Audio control, using Windows Core Audio through PowerShell.
//!
//! No Rust crate or unsafe block is added: the module starts the system PowerShell with a fixed
//! script and a numeric environment variable, and bounds the child process lifetime.

use std::fmt;

/// Maximum wait for one PowerShell volume script.
pub const AUDIO_VOLUME_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Why a host volume query or update failed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AudioVolumeError {
    Unsupported,
    Timeout,
    Unavailable,
    Failed(String),
}

impl fmt::Display for AudioVolumeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => formatter.write_str("host volume is available on Windows only"),
            Self::Timeout => formatter.write_str("host volume command timed out"),
            Self::Unavailable => formatter.write_str("PowerShell is not available"),
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for AudioVolumeError {}

/// Parse the integer percent printed by the PowerShell volume query.
pub fn parse_percent_output(output: &str) -> Result<u8, AudioVolumeError> {
    let line = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .ok_or_else(|| AudioVolumeError::Failed("empty volume output".to_owned()))?;
    let percent = line
        .parse::<u8>()
        .map_err(|_| AudioVolumeError::Failed(format!("invalid volume output: {line}")))?;
    if percent > 100 {
        return Err(AudioVolumeError::Failed(format!(
            "volume output out of range: {line}"
        )));
    }
    Ok(percent)
}

/// Read the current Windows master playback volume as `0..=100`.
pub fn current_volume() -> Result<u8, AudioVolumeError> {
    run_script(None).and_then(|output| parse_percent_output(&output))
}

/// Set the Windows master playback volume to `0..=100`.
pub fn set_volume(percent: u8) -> Result<(), AudioVolumeError> {
    run_script(Some(percent.min(100).to_string())).map(|_| ())
}

#[cfg(windows)]
const VOLUME_SCRIPT: &str = r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;

[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
public class MMDeviceEnumeratorComObject { }

[Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IMMDeviceEnumerator {
    [PreserveSig] int EnumAudioEndpoints(int dataFlow, int stateMask, out IntPtr devices);
    [PreserveSig] int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice endpoint);
}

[Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IMMDevice {
    [PreserveSig] int Activate(ref Guid iid, int clsCtx, IntPtr activationParams, [MarshalAs(UnmanagedType.IUnknown)] out object interfacePointer);
}

[Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IAudioEndpointVolume {
    [PreserveSig] int RegisterControlChangeNotify(IntPtr notify);
    [PreserveSig] int UnregisterControlChangeNotify(IntPtr notify);
    [PreserveSig] int GetChannelCount(out uint count);
    [PreserveSig] int SetMasterVolumeLevel(float levelDb, ref Guid context);
    [PreserveSig] int SetMasterVolumeLevelScalar(float level, ref Guid context);
    [PreserveSig] int GetMasterVolumeLevel(out float levelDb);
    [PreserveSig] int GetMasterVolumeLevelScalar(out float level);
}

public static class HostVolume {
    private static IAudioEndpointVolume Open() {
        var enumerator = (IMMDeviceEnumerator)(new MMDeviceEnumeratorComObject());
        IMMDevice device;
        Marshal.ThrowExceptionForHR(enumerator.GetDefaultAudioEndpoint(0, 0, out device));
        Guid iid = typeof(IAudioEndpointVolume).GUID;
        object obj;
        Marshal.ThrowExceptionForHR(device.Activate(ref iid, 23, IntPtr.Zero, out obj));
        return (IAudioEndpointVolume)obj;
    }
    public static int GetPercent() {
        float level;
        Marshal.ThrowExceptionForHR(Open().GetMasterVolumeLevelScalar(out level));
        return (int)Math.Round(level * 100.0f);
    }
    public static void SetPercent(int percent) {
        float level = Math.Max(0, Math.Min(100, percent)) / 100.0f;
        Guid context = Guid.Empty;
        Marshal.ThrowExceptionForHR(Open().SetMasterVolumeLevelScalar(level, ref context));
    }
}
"@
if ($null -ne $env:SERAPIS_VOLUME_PERCENT) {
    [HostVolume]::SetPercent([int]$env:SERAPIS_VOLUME_PERCENT)
} else {
    [HostVolume]::GetPercent()
}
"#;

#[cfg(windows)]
fn run_script(percent: Option<String>) -> Result<String, AudioVolumeError> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    let Some(powershell) = crate::phone_tools::resolve_windows_system_tool("powershell.exe") else {
        return Err(AudioVolumeError::Unavailable);
    };
    let mut command = Command::new(powershell);
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            VOLUME_SCRIPT,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(percent) = percent {
        command.env("SERAPIS_VOLUME_PERCENT", percent);
    }
    hide_console(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| AudioVolumeError::Failed(error.to_string()))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = String::new();
                if let Some(mut pipe) = child.stdout.take() {
                    pipe.read_to_string(&mut stdout)
                        .map_err(|error| AudioVolumeError::Failed(error.to_string()))?;
                }
                let mut stderr = String::new();
                if let Some(mut pipe) = child.stderr.take() {
                    pipe.read_to_string(&mut stderr)
                        .map_err(|error| AudioVolumeError::Failed(error.to_string()))?;
                }
                if status.success() {
                    return Ok(stdout);
                }
                let detail = if stderr.trim().is_empty() {
                    format!("PowerShell exited with {status}")
                } else {
                    stderr.trim().to_owned()
                };
                return Err(AudioVolumeError::Failed(detail));
            }
            Ok(None) => {
                if started.elapsed() >= AUDIO_VOLUME_TIMEOUT {
                    return match terminate_child(&mut child) {
                        Ok(()) => Err(AudioVolumeError::Timeout),
                        Err(error) => Err(AudioVolumeError::Failed(error)),
                    };
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(error) => {
                let original = AudioVolumeError::Failed(error.to_string());
                return Err(match terminate_child(&mut child) {
                    Ok(()) => original,
                    Err(cleanup) => AudioVolumeError::Failed(format!(
                        "{original}; cannot stop PowerShell: {cleanup}"
                    )),
                });
            }
        }
    }
}

#[cfg(windows)]
fn terminate_child(child: &mut std::process::Child) -> Result<(), String> {
    match child.kill() {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {}
        Err(error) => return Err(error.to_string()),
    }
    child.wait().map(|_| ()).map_err(|error| error.to_string())
}

#[cfg(windows)]
fn hide_console(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn run_script(_percent: Option<String>) -> Result<String, AudioVolumeError> {
    Err(AudioVolumeError::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_output_accepts_one_integer_line() {
        assert_eq!(parse_percent_output("42\n").unwrap(), 42);
        assert_eq!(parse_percent_output("\r\n  0 \r\n").unwrap(), 0);
        assert_eq!(parse_percent_output("100").unwrap(), 100);
    }

    #[test]
    fn percent_output_rejects_empty_invalid_and_out_of_range_values() {
        assert!(parse_percent_output("").is_err());
        assert!(parse_percent_output("abc").is_err());
        assert!(parse_percent_output("101").is_err());
        assert!(parse_percent_output("-1").is_err());
    }
}
