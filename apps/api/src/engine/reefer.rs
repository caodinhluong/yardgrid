use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReeferEvaluation {
    pub is_excursion: bool,
    pub delta_c: f64,
    pub severity: String, // OK | WARNING | CRITICAL
}

/// Evaluates a reefer temperature & power telemetry reading against its cargo setpoint.
/// Maritime Cold-Chain Rules:
/// - Power failure OR |actual - setpoint| > 4.0°C -> CRITICAL excursion
/// - |actual - setpoint| > 2.0°C -> WARNING excursion
/// - Otherwise -> OK
pub fn evaluate_reefer_reading(
    setpoint_c: f64,
    actual_c: f64,
    power_ok: bool,
) -> ReeferEvaluation {
    let delta_c = ((actual_c - setpoint_c) * 10.0).round() / 10.0;
    let abs_delta = delta_c.abs();

    if !power_ok || abs_delta > 4.0 {
        ReeferEvaluation {
            is_excursion: true,
            delta_c,
            severity: "CRITICAL".to_string(),
        }
    } else if abs_delta > 2.0 {
        ReeferEvaluation {
            is_excursion: true,
            delta_c,
            severity: "WARNING".to_string(),
        }
    } else {
        ReeferEvaluation {
            is_excursion: false,
            delta_c,
            severity: "OK".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_ok_warning_critical_and_power_loss() {
        let ok = evaluate_reefer_reading(-18.0, -17.2, true);
        assert!(!ok.is_excursion);
        assert_eq!(ok.severity, "OK");
        assert_eq!(ok.delta_c, 0.8);

        let warn = evaluate_reefer_reading(-18.0, -15.4, true);
        assert!(warn.is_excursion);
        assert_eq!(warn.severity, "WARNING");

        let crit = evaluate_reefer_reading(-18.0, -12.0, true);
        assert!(crit.is_excursion);
        assert_eq!(crit.severity, "CRITICAL");

        let power_out = evaluate_reefer_reading(-18.0, -18.0, false);
        assert!(power_out.is_excursion);
        assert_eq!(power_out.severity, "CRITICAL");
    }
}
