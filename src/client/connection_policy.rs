use base::config::keys;
use hbb_common::config::{self, LocalConfig};
use std::{
    collections::HashSet,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

pub const CONNECTION_MODE_AUTO: &str = "auto";
pub const CONNECTION_MODE_PREFER_DIRECT: &str = "prefer-direct";
pub const CONNECTION_MODE_DIRECT_ONLY: &str = "direct-only";
pub const CONNECTION_MODE_RELAY_ONLY: &str = "relay-only";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionMode {
    #[default]
    Auto,
    PreferDirect,
    DirectOnly,
    RelayOnly,
}

impl ConnectionMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" => None,
            CONNECTION_MODE_AUTO => Some(Self::Auto),
            CONNECTION_MODE_PREFER_DIRECT => Some(Self::PreferDirect),
            CONNECTION_MODE_DIRECT_ONLY => Some(Self::DirectOnly),
            CONNECTION_MODE_RELAY_ONLY => Some(Self::RelayOnly),
            _ => None,
        }
    }

    pub fn is_direct_only(self) -> bool {
        matches!(self, Self::DirectOnly)
    }

    pub fn is_relay_only(self) -> bool {
        matches!(self, Self::RelayOnly)
    }
}

pub fn resolve_connection_mode(
    peer_mode: &str,
    global_mode: &str,
    peer_force_always_relay: bool,
    explicit_force_relay: bool,
) -> ConnectionMode {
    if explicit_force_relay {
        return ConnectionMode::RelayOnly;
    }
    if let Some(mode) = ConnectionMode::parse(peer_mode) {
        return mode;
    }
    if peer_force_always_relay {
        return ConnectionMode::RelayOnly;
    }
    ConnectionMode::parse(global_mode).unwrap_or(ConnectionMode::Auto)
}

pub fn prefer_lan_enabled(peer_opt: &str, global_opt: &str) -> bool {
    let raw = if !peer_opt.trim().is_empty() {
        peer_opt.trim()
    } else {
        global_opt.trim()
    };
    if raw.is_empty() {
        true
    } else {
        !raw.eq_ignore_ascii_case("N") && !raw.eq_ignore_ascii_case("false") && raw != "0"
    }
}

pub fn parse_direct_timeout_secs(peer_opt: &str, global_opt: &str) -> Option<u64> {
    let raw = if !peer_opt.trim().is_empty() {
        peer_opt.trim()
    } else {
        global_opt.trim()
    };
    raw.parse::<u64>()
        .ok()
        .filter(|&v| v > 0)
        .map(|v| v.clamp(1, 30))
}

pub fn effective_direct_timeout_ms(
    base_ms: u64,
    mode: ConnectionMode,
    custom_timeout_secs: Option<u64>,
) -> u64 {
    if let Some(secs) = custom_timeout_secs {
        return secs.saturating_mul(1000);
    }
    match mode {
        ConnectionMode::PreferDirect | ConnectionMode::DirectOnly => base_ms.max(5000),
        ConnectionMode::Auto | ConnectionMode::RelayOnly => base_ms,
    }
}

pub fn is_cgnat_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (o[1] & 0b1100_0000) == 64
}

pub fn is_ula_ipv6(ip: Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xfe00) == 0xfc00
}

pub fn is_link_local_ipv6(ip: Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xffc0) == 0xfe80
}

fn ipv4_mapped(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = ip.segments();
    if s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0xffff {
        Some(Ipv4Addr::new(
            (s[6] >> 8) as u8,
            (s[6] & 0xff) as u8,
            (s[7] >> 8) as u8,
            (s[7] & 0xff) as u8,
        ))
    } else {
        None
    }
}

/// Returns true for local/intranet address spaces including RFC 1918,
/// RFC 6598 shared/campus CGNAT (`100.64.0.0/10`), IPv4 link-local, and IPv6 ULA.
pub fn is_local_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            if v4.is_loopback()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
            {
                return false;
            }
            v4.is_private() || is_cgnat_ipv4(v4) || v4.is_link_local()
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                return false;
            }
            if let Some(v4) = ipv4_mapped(v6) {
                return is_local_lan_ip(IpAddr::V4(v4));
            }
            is_ula_ipv6(v6)
        }
    }
}

pub fn collect_local_lan_addrs(port: u16) -> Vec<SocketAddr> {
    if port == 0 {
        return Vec::new();
    }
    #[cfg(target_os = "ios")]
    {
        Vec::new()
    }
    #[cfg(not(target_os = "ios"))]
    {
        let mut primary = Vec::new();
        let mut secondary = Vec::new();
        let mut seen = HashSet::new();
        for iface in default_net::get_interfaces() {
            for v4 in iface.ipv4 {
                let ip = IpAddr::V4(v4.addr);
                if !is_local_lan_ip(ip) || !seen.insert(ip) {
                    continue;
                }
                if v4.addr.is_link_local() {
                    secondary.push(SocketAddr::new(ip, port));
                } else {
                    primary.push(SocketAddr::new(ip, port));
                }
            }
            for v6 in iface.ipv6 {
                let ip = IpAddr::V6(v6.addr);
                if !is_local_lan_ip(ip) || is_link_local_ipv6(v6.addr) || !seen.insert(ip) {
                    continue;
                }
                secondary.push(SocketAddr::new(ip, port));
            }
        }
        primary.extend(secondary);
        primary.truncate(8);
        primary
    }
}

pub fn filter_lan_addr_strings(raw_addrs: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for s in raw_addrs {
        if let Ok(addr) = s.trim().parse::<SocketAddr>() {
            if addr.port() > 0 && is_local_lan_ip(addr.ip()) && seen.insert(addr) {
                out.push(addr.to_string());
                if out.len() >= 8 {
                    break;
                }
            }
        }
    }
    out
}

pub fn collect_peer_lan_candidates(
    cached_lan_addrs: &str,
    peer_id: &str,
    default_secure_lan_port: u16,
) -> Vec<SocketAddr> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    let push_addr = |addr: SocketAddr, out: &mut Vec<SocketAddr>, seen: &mut HashSet<SocketAddr>| {
        if addr.port() > 0 && is_local_lan_ip(addr.ip()) && seen.insert(addr) {
            out.push(addr);
        }
    };

    let trimmed = cached_lan_addrs.trim();
    if !trimmed.is_empty() {
        if let Ok(list) = serde_json::from_str::<Vec<String>>(trimmed) {
            for item in list {
                if let Ok(addr) = item.trim().parse::<SocketAddr>() {
                    push_addr(addr, &mut out, &mut seen);
                }
            }
        } else {
            for item in trimmed.split(',') {
                if let Ok(addr) = item.trim().parse::<SocketAddr>() {
                    push_addr(addr, &mut out, &mut seen);
                }
            }
        }
    }

    if default_secure_lan_port > 0 && !peer_id.is_empty() {
        for peer in config::LanPeers::load().peers {
            if peer.id == peer_id {
                for (ip_str, _) in peer.ip_mac {
                    if let Ok(ip) = ip_str.parse::<IpAddr>() {
                        push_addr(
                            SocketAddr::new(ip, default_secure_lan_port),
                            &mut out,
                            &mut seen,
                        );
                    }
                }
            }
        }
    }

    out.truncate(8);
    out
}

pub fn classify_connection_path(
    peer_addr: Option<SocketAddr>,
    direct: bool,
    is_local: bool,
    stream_type: &str,
) -> &'static str {
    if !direct {
        return match stream_type {
            "WebSocket" => "WebSocket",
            "WebRTC" | "WebRTC/IPv6" => "WebRTC/TURN",
            _ => "Relay",
        };
    }
    if stream_type.starts_with("WebRTC") {
        return if stream_type == "WebRTC/IPv6" {
            "WebRTC/IPv6"
        } else {
            "WebRTC"
        };
    }
    let lan = is_local || peer_addr.is_some_and(|a| is_local_lan_ip(a.ip()));
    let is_v6 = stream_type == "IPv6"
        || peer_addr.is_some_and(|a| matches!(a.ip(), IpAddr::V6(v6) if ipv4_mapped(v6).is_none()));
    let is_udp = stream_type == "UDP" || stream_type == "IPv6";
    match (lan, is_v6, is_udp) {
        (true, false, false) => "LAN IPv4/TCP",
        (true, false, true) => "LAN IPv4/UDP",
        (true, true, false) => "LAN IPv6/TCP",
        (true, true, true) => "LAN IPv6/UDP",
        (false, false, false) => "WAN IPv4/TCP",
        (false, false, true) => "WAN IPv4/UDP",
        (false, true, false) => "WAN IPv6/TCP",
        (false, true, true) => "WAN IPv6/UDP",
    }
}

pub fn global_connection_mode() -> String {
    LocalConfig::get_option(keys::OPTION_CONNECTION_MODE)
}

pub fn global_prefer_lan() -> String {
    LocalConfig::get_option(keys::OPTION_PREFER_LAN)
}

pub fn global_direct_timeout() -> String {
    LocalConfig::get_option(keys::OPTION_DIRECT_CONNECT_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lan_ip_classification_covers_private_cgnat_and_ula() {
        assert!(is_local_lan_ip("10.0.0.1".parse().unwrap()));
        assert!(is_local_lan_ip("172.16.5.4".parse().unwrap()));
        assert!(is_local_lan_ip("192.168.1.20".parse().unwrap()));
        assert!(is_local_lan_ip("100.64.0.1".parse().unwrap()));
        assert!(is_local_lan_ip("100.127.255.254".parse().unwrap()));
        assert!(is_local_lan_ip("fd12:3456:789a::1".parse().unwrap()));

        assert!(!is_local_lan_ip("100.63.255.255".parse().unwrap()));
        assert!(!is_local_lan_ip("100.128.0.1".parse().unwrap()));
        assert!(!is_local_lan_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_local_lan_ip("127.0.0.1".parse().unwrap()));
        assert!(!is_local_lan_ip("::1".parse().unwrap()));
        assert!(!is_local_lan_ip("2408:8207::1".parse().unwrap()));
    }

    #[test]
    fn connection_mode_resolution_respects_precedence() {
        assert_eq!(
            resolve_connection_mode("", "", false, false),
            ConnectionMode::Auto
        );
        assert_eq!(
            resolve_connection_mode("direct-only", "relay-only", true, false),
            ConnectionMode::DirectOnly
        );
        assert_eq!(
            resolve_connection_mode("", "direct-only", true, false),
            ConnectionMode::RelayOnly
        );
        assert_eq!(
            resolve_connection_mode("", "direct-only", false, false),
            ConnectionMode::DirectOnly
        );
        assert_eq!(
            resolve_connection_mode("direct-only", "", false, true),
            ConnectionMode::RelayOnly
        );
    }

    #[test]
    fn path_classification_distinguishes_lan_wan_and_relay() {
        let lan_v4: SocketAddr = "100.64.12.34:21120".parse().unwrap();
        let wan_v4: SocketAddr = "43.162.96.195:21116".parse().unwrap();
        let lan_v6: SocketAddr = "[fd00::1]:21120".parse().unwrap();

        assert_eq!(
            classify_connection_path(Some(lan_v4), true, false, "TCP"),
            "LAN IPv4/TCP"
        );
        assert_eq!(
            classify_connection_path(Some(wan_v4), true, false, "TCP"),
            "WAN IPv4/TCP"
        );
        assert_eq!(
            classify_connection_path(Some(lan_v6), true, false, "TCP"),
            "LAN IPv6/TCP"
        );
        assert_eq!(
            classify_connection_path(Some(wan_v4), false, false, "Relay"),
            "Relay"
        );
        assert_eq!(
            classify_connection_path(None, false, false, "WebRTC"),
            "WebRTC/TURN"
        );
    }

    #[test]
    fn direct_timeout_scales_for_prefer_direct_and_custom_setting() {
        assert_eq!(
            effective_direct_timeout_ms(1000, ConnectionMode::Auto, None),
            1000
        );
        assert_eq!(
            effective_direct_timeout_ms(1000, ConnectionMode::PreferDirect, None),
            5000
        );
        assert_eq!(
            effective_direct_timeout_ms(1000, ConnectionMode::DirectOnly, None),
            5000
        );
        assert_eq!(
            effective_direct_timeout_ms(1000, ConnectionMode::Auto, Some(8)),
            8000
        );
    }

    #[test]
    fn prefer_lan_defaults_enabled_unless_explicitly_disabled() {
        assert!(prefer_lan_enabled("", ""));
        assert!(prefer_lan_enabled("", "Y"));
        assert!(!prefer_lan_enabled("", "N"));
        assert!(prefer_lan_enabled("Y", "N"));
        assert!(!prefer_lan_enabled("N", "Y"));
    }

    #[test]
    fn lan_candidates_parse_json_and_filter_non_lan_tun_ips() {
        let raw = r#"["100.65.228.168:21120","172.31.249.48:21120","198.18.0.1:21120","8.8.8.8:21120"]"#;
        let out = collect_peer_lan_candidates(raw, "", 21120);
        assert_eq!(
            out,
            vec![
                "100.65.228.168:21120".parse::<SocketAddr>().unwrap(),
                "172.31.249.48:21120".parse::<SocketAddr>().unwrap(),
            ]
        );
    }
}
