//! Combat creates a second appearance for a dragonstone attack using "<PID>_竜化".
//! Only the two playable Fell Child classes have a matching dragon rig.
use engage_ap_campaign_core::catalogue::catalogue;

pub fn fallback(requested: &str, job: &str) -> Option<&'static str> {
    let form = match job {
        "JID_裏邪竜ノ娘" => "PID_エル_竜化",
        "JID_裏邪竜ノ子" => "PID_ラファール_竜化",
        _ => return None,
    };
    let pid = requested.strip_suffix("_竜化")?;
    (requested != form && catalogue().playable().any(|c| c.id == pid)).then_some(form)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reclassed_units_use_their_current_jobs_dragon() {
        for unit in catalogue().playable() {
            let request = format!("{}_竜化", unit.id);
            for (job, form) in [
                ("JID_裏邪竜ノ娘", "PID_エル_竜化"),
                ("JID_裏邪竜ノ子", "PID_ラファール_竜化"),
            ] {
                assert_eq!(fallback(&request, job), (request != form).then_some(form));
            }
        }
        assert_eq!(
            fallback("PID_リュール_竜化", "JID_裏邪竜ノ娘"),
            Some("PID_エル_竜化")
        );
    }

    #[test]
    fn ordinary_actors_and_scripted_transformations_stay_native() {
        for id in [
            "PID_リュール",
            "PID_闘技場_チキ",
            "PID_E001_エル_竜化",
            "PID_E006_Hide8_竜化",
        ] {
            assert_eq!(fallback(id, "JID_裏邪竜ノ娘"), None);
        }
        for job in ["JID_邪竜ノ娘", "JID_神竜ノ子", "JID_神竜ノ王"] {
            assert_eq!(fallback("PID_リュール_竜化", job), None);
        }
    }
}
