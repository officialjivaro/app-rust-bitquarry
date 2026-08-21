//! Fail-closed compatibility surface for librqbit's unconditional UPnP link.
//!
//! BitQuarry v0.4 does not offer automatic router port forwarding. Keeping the
//! two symbols librqbit references lets Cargo omit the unused network discovery
//! and XML parser dependency tree entirely.

#![forbid(unsafe_code)]

use std::error::Error;
use std::fmt;

pub struct UpnpPortForwarder;

pub struct UpnpPortForwarderOptions;

#[derive(Debug)]
pub struct UpnpDisabled;

impl fmt::Display for UpnpDisabled {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("UPnP port forwarding is disabled in this BitQuarry build")
    }
}

impl Error for UpnpDisabled {}

impl UpnpPortForwarder {
    pub fn new(
        _ports: Vec<u16>,
        _options: Option<UpnpPortForwarderOptions>,
    ) -> Result<Self, UpnpDisabled> {
        Err(UpnpDisabled)
    }

    pub async fn run_forever(self) -> ! {
        std::future::pending().await
    }
}
