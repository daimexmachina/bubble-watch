//! Canonical JSON output. Stable key order, pretty or compact.

use crate::model::Report;

/// Canonical JSON output. Stable key order, pretty or compact.
///
/// With a `BuildInfo`, a `build` object is added to the top level. It is inserted as a JSON value
/// rather than as a `Report` field on purpose: `Report` is the measurement, and the build block is
/// provenance ABOUT the measurement. Adding it to the struct would put it inside every fixture
/// literal in the test suite, where it would be copied forward by `Default` and quietly stop being
/// true. Here it is supplied by the process that is emitting, and a `Report` read back from disk
/// still parses (unknown fields are ignored), which is what keeps `emit_pair`'s inversion working.
pub fn to_json_with_build(r: &Report, build: Option<&crate::build_info::BuildInfo>, pretty: bool) -> String {
    let mut value = match serde_json::to_value(r) {
        Ok(v) => v,
        Err(e) => return format!("{{\"error\":\"{}\"}}", e),
    };
    if let Some(b) = build {
        if let serde_json::Value::Object(ref mut map) = value {
            if let Ok(block) = serde_json::to_value(b) {
                map.insert("build".to_string(), block);
            }
        }
    }
    if pretty {
        serde_json::to_string_pretty(&value).unwrap_or_else(|e| format!("{{\"error\":\"{}\"}}", e))
    } else {
        serde_json::to_string(&value).unwrap_or_else(|e| format!("{{\"error\":\"{}\"}}", e))
    }
}

pub fn to_json(r: &Report, pretty: bool) -> String {
    to_json_with_build(r, None, pretty)
}
