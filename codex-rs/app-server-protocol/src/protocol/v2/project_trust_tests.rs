use super::ConfigReadResponse;
use serde_json::json;

#[test]
fn project_trust_hint_is_optional_and_round_trips_outside_config() {
    for hint in [None, Some(false), Some(true)] {
        let mut wire = json!({"config": {"hasProjectTrustInputs": false}, "origins": {}});
        if let Some(value) = hint {
            wire["hasProjectTrustInputs"] = json!(value);
        }
        let response: ConfigReadResponse = serde_json::from_value(wire).unwrap();
        assert_eq!(response.has_project_trust_inputs, hint);
        let encoded = serde_json::to_value(response).unwrap();
        assert_eq!(
            encoded.get("hasProjectTrustInputs"),
            hint.map(|value| json!(value)).as_ref()
        );
    }
}
