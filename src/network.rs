use local_ip_address::list_afinet_netifas;
use serde::Serialize;
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NetworkInterface {
    pub name: String,
    pub ip: String,
    pub score: i32,
}

const VIRTUAL_KEYWORDS: &[&str] = &[
    "vethernet",
    "wsl",
    "docker",
    "hyper-v",
    "vmware",
    "virtualbox",
    "vbox",
    "tailscale",
    "zerotier",
    "loopback",
    "pseudo",
    "hamachi",
    "radmin",
    "tap",
    "tun",
    "utun",
    "awdl",
    "llw",
    "virbr",
    "veth",
    "br-",
];

fn score_interface(name: &str, ip: Ipv4Addr) -> i32 {
    let lower = name.to_lowercase();
    let mut score: i32 = 0;

    if VIRTUAL_KEYWORDS.iter().any(|kw| lower.contains(kw)) {
        score -= 1000;
    }

    if lower.contains("wi-fi")
        || lower.contains("wifi")
        || lower.contains("wlan")
        || lower.starts_with("wlp")
        || lower.starts_with("wlx")
    {
        score += 120;
    } else if lower.contains("ethernet")
        || lower.contains("lan")
        || lower.contains("eth")
        || lower.starts_with("enp")
        || lower.starts_with("eno")
        || lower.starts_with("ens")
        || lower == "en0"
        || lower == "en1"
    {
        score += 100;
    }

    let octets = ip.octets();
    match octets {
        [192, 168, ..] => score += 300,
        [10, ..] => score += 200,
        [172, b, ..] if (16..=31).contains(&b) => score += 150,
        _ => score += 10,
    }

    score
}

pub fn filter_and_rank_interfaces<I>(raw: I) -> Vec<NetworkInterface>
where
    I: IntoIterator<Item = (String, IpAddr)>,
{
    let mut seen_ips = HashSet::new();
    let mut list = Vec::new();

    for (name, addr) in raw {
        let IpAddr::V4(v4) = addr else {
            continue;
        };
        if v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() {
            continue;
        }
        let ip_str = v4.to_string();
        if !seen_ips.insert(ip_str.clone()) {
            continue;
        }
        let score = score_interface(&name, v4);
        list.push(NetworkInterface {
            name,
            ip: ip_str,
            score,
        });
    }

    list.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.ip.cmp(&b.ip)));
    list
}

/// Discovers local non-loopback, non-link-local IPv4 interfaces ranked with physical LAN/Wi-Fi first.
pub fn discover_lan_interfaces() -> Vec<NetworkInterface> {
    match list_afinet_netifas() {
        Ok(raw) => filter_and_rank_interfaces(raw),
        Err(err) => {
            tracing::warn!("Failed to enumerate network interfaces: {err}");
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_loopback_apipa_and_ipv6() {
        let raw = vec![
            ("Loopback".to_string(), "127.0.0.1".parse().unwrap()),
            ("APIPA".to_string(), "169.254.10.20".parse().unwrap()),
            ("IPv6".to_string(), "fe80::1".parse().unwrap()),
            ("Wi-Fi".to_string(), "192.168.1.45".parse().unwrap()),
        ];

        let ranked = filter_and_rank_interfaces(raw);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].ip, "192.168.1.45");
    }

    #[test]
    fn prioritizes_physical_lan_over_virtual_adapters() {
        let raw = vec![
            ("vEthernet (WSL)".to_string(), "172.25.112.1".parse().unwrap()),
            (
                "VMware Network Adapter VMnet8".to_string(),
                "192.168.136.1".parse().unwrap(),
            ),
            ("Ethernet".to_string(), "10.10.5.22".parse().unwrap()),
            ("Wi-Fi".to_string(), "192.168.1.10".parse().unwrap()),
            ("Wi-Fi-Dup".to_string(), "192.168.1.10".parse().unwrap()),
        ];

        let ranked = filter_and_rank_interfaces(raw);
        assert_eq!(ranked.len(), 4);
        assert_eq!(ranked[0].ip, "192.168.1.10");
        assert_eq!(ranked[1].ip, "10.10.5.22");
        assert!(ranked[2].score < 0);
        assert!(ranked[3].score < 0);
    }

    #[test]
    fn ranks_linux_and_macos_interfaces_above_virtual() {
        let linux_raw = vec![
            ("docker0".to_string(), "172.17.0.1".parse().unwrap()),
            ("br-deadbeef".to_string(), "172.18.0.1".parse().unwrap()),
            ("veth9f12".to_string(), "172.19.0.1".parse().unwrap()),
            ("enp3s0".to_string(), "192.168.1.30".parse().unwrap()),
            ("wlp2s0".to_string(), "192.168.1.40".parse().unwrap()),
        ];
        let linux_ranked = filter_and_rank_interfaces(linux_raw);
        assert_eq!(linux_ranked[0].name, "wlp2s0");
        assert_eq!(linux_ranked[1].name, "enp3s0");
        assert!(linux_ranked[2].score < 0);
        assert!(linux_ranked[3].score < 0);
        assert!(linux_ranked[4].score < 0);

        let mac_raw = vec![
            ("utun3".to_string(), "10.8.0.1".parse().unwrap()),
            ("awdl0".to_string(), "172.20.1.5".parse().unwrap()),
            ("en0".to_string(), "192.168.1.55".parse().unwrap()),
        ];
        let mac_ranked = filter_and_rank_interfaces(mac_raw);
        assert_eq!(mac_ranked[0].name, "en0");
        assert!(mac_ranked[1].score < 0);
        assert!(mac_ranked[2].score < 0);
    }
}
