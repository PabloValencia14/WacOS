//! Tags públicas do WacOS. Um espelho atrasado nunca deve oferecer um downgrade.
pub fn build(tag: &str) -> Option<u64> {
    let n = tag.trim().strip_prefix("build-")?;
    if !n.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// compilação feita neste PC ("71.260", ou "rust-<commit>" das antigas): não segue a numeração das releases, e uma
/// release publicada nunca a substitui sozinha
pub fn propria(tag: &str) -> bool {
    !tag.trim().is_empty() && build(tag).is_none()
}

pub fn newer(candidate: &str, installed: &str) -> bool {
    matches!((build(candidate), build(installed)), (Some(next), Some(now)) if next > now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_builds_numerically() {
        assert!(newer("build-100", "build-99"));
        assert!(!newer("build-69", "build-70"));
        assert!(!newer("build-70", "build-70"));
        assert!(!newer("build-070", "build-70"));
    }

    #[test]
    fn local_builds_are_never_replaced_by_releases() {
        for tag in ["71.260", "rust-6e2c32e"] {
            assert!(propria(tag));
            assert!(!newer("build-999", tag));
        }
        assert!(!propria("build-71") && !propria(""));
    }

    #[test]
    fn malformed_versions_are_not_updates() {
        for tag in ["", "70", "build-", "build-+1", "build-80rc", "build-18446744073709551616"] {
            assert!(!newer(tag, "build-70"));
            assert!(!newer("build-70", tag));
        }
    }
}
