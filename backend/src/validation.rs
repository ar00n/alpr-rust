pub fn validate_confidence(value: f32) -> Result<f32, &'static str> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err("confidence must be between 0 and 1")
    }
}

pub fn validate_delay(value: i64) -> Result<i64, &'static str> {
    if (0..=3600).contains(&value) {
        Ok(value)
    } else {
        Err("delay must be between 0 and 3600 seconds")
    }
}

pub fn validate_snapshot_filename(value: &str) -> Result<&str, &'static str> {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
    {
        Err("snapshot filename must be a single path component")
    } else {
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::{validate_confidence, validate_delay, validate_snapshot_filename};

    #[test]
    fn accepts_confidence_between_zero_and_one() {
        assert_eq!(validate_confidence(0.0), Ok(0.0));
        assert_eq!(validate_confidence(1.0), Ok(1.0));
        assert_eq!(validate_confidence(0.65), Ok(0.65));
    }

    #[test]
    fn rejects_confidence_outside_zero_and_one() {
        assert!(validate_confidence(-0.01).is_err());
        assert!(validate_confidence(1.01).is_err());
        assert!(validate_confidence(f32::NAN).is_err());
    }

    #[test]
    fn accepts_non_negative_action_delay() {
        assert_eq!(validate_delay(0), Ok(0));
        assert_eq!(validate_delay(300), Ok(300));
        assert_eq!(validate_delay(3600), Ok(3600));
    }

    #[test]
    fn rejects_negative_or_excessive_action_delay() {
        assert!(validate_delay(-1).is_err());
        assert!(validate_delay(3601).is_err());
    }

    #[test]
    fn accepts_single_component_snapshot_filename() {
        assert_eq!(
            validate_snapshot_filename("car_123.webp"),
            Ok("car_123.webp")
        );
    }

    #[test]
    fn rejects_snapshot_path_traversal() {
        assert!(validate_snapshot_filename("").is_err());
        assert!(validate_snapshot_filename("..").is_err());
        assert!(validate_snapshot_filename("../secret.webp").is_err());
        assert!(validate_snapshot_filename(r"..\secret.webp").is_err());
        assert!(validate_snapshot_filename("a/b.webp").is_err());
    }
}
