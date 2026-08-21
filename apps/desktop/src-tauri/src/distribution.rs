#[cfg(all(feature = "portable-build", feature = "installed-build"))]
compile_error!("portable-build and installed-build cannot be enabled together");

#[cfg(not(any(feature = "portable-build", feature = "installed-build")))]
compile_error!("one BitQuarry distribution feature must be enabled");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
#[allow(dead_code)]
pub enum DistributionKind {
    Portable,
    Installed,
}

pub const fn current() -> DistributionKind {
    #[cfg(all(feature = "installed-build", not(feature = "portable-build")))]
    {
        DistributionKind::Installed
    }
    #[cfg(all(feature = "portable-build", not(feature = "installed-build")))]
    {
        DistributionKind::Portable
    }
    #[cfg(any(
        all(feature = "portable-build", feature = "installed-build"),
        not(any(feature = "portable-build", feature = "installed-build"))
    ))]
    {
        DistributionKind::Portable
    }
}

#[cfg(all(test, feature = "portable-build"))]
mod tests {
    use super::{DistributionKind, current};

    #[test]
    fn default_test_build_is_portable() {
        assert_eq!(current(), DistributionKind::Portable);
    }
}
