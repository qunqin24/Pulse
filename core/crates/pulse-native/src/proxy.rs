//! The proxy choice, shared by requests and by the tools Pulse starts.
use serde::{Deserialize, Serialize};

/// Swift's `NetworkProxyMode`, spelled the same on disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProxyMode {
    Direct,
    #[default]
    System,
    /// The system proxy, or no connection at all when there is none.
    SystemRequired,
    Manual,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyKind {
    #[default]
    Http,
    Socks5,
}

/// Swift's `NetworkProxySettings`. Holds no user name or password.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxySettings {
    pub mode: ProxyMode,
    pub kind: ProxyKind,
    pub host: String,
    pub port: Option<u16>,
}
