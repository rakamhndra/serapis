//! Runtime diagnostics shared by the guest agent, the CLI and the stress probe.

use serde::{Deserialize, Serialize};

/// Largest plausible SurfaceFlinger layer count accepted from the guest.
pub const MAX_SURFACE_LAYERS: u32 = 100_000;
/// Largest plausible guest available-memory reading accepted from the guest, in KiB.
pub const MAX_MEM_AVAIL_KB: u64 = 1024 * 1024 * 1024;

/// One guest runtime snapshot: SurfaceFlinger layer count and available memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeStats {
    pub surface_layers: u32,
    pub mem_avail_kb: u64,
}

/// Parses the agent's runtime stats result, accepting a JSON-string envelope or an object.
///
/// The guest is untrusted input, so both fields are checked for presence, integer type and a
/// sane range before the probe uses them as leak telemetry.
pub fn parse_runtime_stats(result: Option<&str>) -> Result<RuntimeStats, String> {
    let raw = result.ok_or_else(|| "the agent returned no runtime stats".to_owned())?;
    let outer: serde_json::Value =
        serde_json::from_str(raw).map_err(|error| format!("invalid runtime stats: {error}"))?;
    let value = match outer {
        serde_json::Value::String(inner) => serde_json::from_str::<serde_json::Value>(&inner)
            .map_err(|error| format!("invalid runtime stats JSON: {error}"))?,
        other => other,
    };
    let surface_layers = value
        .get("surface_layers")
        .and_then(serde_json::Value::as_u64)
        .filter(|layers| (1..=u64::from(MAX_SURFACE_LAYERS)).contains(layers))
        .and_then(|layers| u32::try_from(layers).ok())
        .ok_or_else(|| {
            format!(
                "runtime stats surface_layers is missing or outside 1..={MAX_SURFACE_LAYERS}"
            )
        })?;
    let mem_avail_kb = value
        .get("mem_avail_kb")
        .and_then(serde_json::Value::as_u64)
        .filter(|kb| *kb > 0 && *kb <= MAX_MEM_AVAIL_KB)
        .ok_or_else(|| {
            format!("runtime stats mem_avail_kb is missing or outside 1..={MAX_MEM_AVAIL_KB}")
        })?;
    Ok(RuntimeStats {
        surface_layers,
        mem_avail_kb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_stats_round_trip_and_parse_the_quoted_envelope() {
        let stats = RuntimeStats {
            surface_layers: 42,
            mem_avail_kb: 900_000,
        };
        let raw = serde_json::to_string(&stats).unwrap();
        assert_eq!(parse_runtime_stats(Some(&raw)).unwrap(), stats);
        let quoted = serde_json::to_string(&raw).unwrap();
        assert_eq!(parse_runtime_stats(Some(&quoted)).unwrap(), stats);
    }

    #[test]
    fn runtime_stats_reject_missing_and_out_of_range_fields() {
        for bad in [
            r#"{"surface_layers":0,"mem_avail_kb":1}"#,
            r#"{"surface_layers":1,"mem_avail_kb":0}"#,
            r#"{"surface_layers":1}"#,
            r#"{"mem_avail_kb":1}"#,
            r#"{"surface_layers":1,"mem_avail_kb":1.5}"#,
            r#"{"surface_layers":true,"mem_avail_kb":1}"#,
            "[]",
            "not json",
        ] {
            assert!(parse_runtime_stats(Some(bad)).is_err(), "must reject {bad}");
        }
        assert!(parse_runtime_stats(None).is_err());
    }
}
