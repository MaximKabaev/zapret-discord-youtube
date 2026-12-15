//! HTTP helpers (upstream data files, dynamic preset sources).
use std::time::Duration;

pub const VERSION_URL: &str = "https://raw.githubusercontent.com/MaximKabaev/zapret-discord-youtube/main/.service/version.txt";
pub const IPSET_URL: &str = "https://raw.githubusercontent.com/Flowseal/zapret-discord-youtube/refs/heads/main/.service/ipset-service.txt";
pub const HOSTS_URL: &str = "https://raw.githubusercontent.com/Flowseal/zapret-discord-youtube/refs/heads/main/.service/hosts";

fn agent() -> ureq::Agent {
    let b = ureq::AgentBuilder::new();
    // Windows: system TLS (SChannel) and certificate store.
    #[cfg(windows)]
    let b = match native_tls::TlsConnector::new() {
        Ok(c) => b.tls_connector(std::sync::Arc::new(c)),
        Err(_) => b,
    };
    b.timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(20))
        .user_agent("zapret-app")
        .build()
}

pub fn get_text(url: &str) -> Result<String, String> {
    let r = agent()
        .get(url)
        .set("Cache-Control", "no-cache")
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    r.into_string().map_err(|e| format!("Download failed: {e}"))
}

/// Resolve a preset's `dynamicIpSource`. Supported: "valve-sdr:<appid>" (Valve SDR relay IPs).
pub fn fetch_dynamic_ips(source: &str) -> Result<Vec<String>, String> {
    let Some(appid) = source.strip_prefix("valve-sdr:") else {
        return Err(format!("unknown source {source}"));
    };
    let url = format!("https://api.steampowered.com/ISteamApps/GetSDRConfig/v1/?appid={appid}");
    let v: serde_json::Value = serde_json::from_str(&get_text(&url)?).map_err(|e| e.to_string())?;
    Ok(parse_sdr(&v))
}

pub fn parse_sdr(v: &serde_json::Value) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    if let Some(pops) = v.get("pops").and_then(|p| p.as_object()) {
        for pop in pops.values() {
            for r in pop.get("relays").and_then(|r| r.as_array()).into_iter().flatten() {
                if let Some(ip) = r.get("ipv4").and_then(|x| x.as_str()) {
                    if ip.parse::<std::net::Ipv4Addr>().is_ok() {
                        out.insert(ip.to_string());
                    }
                }
            }
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn sdr() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"revision":1,"pops":{"ams":{"relays":[{"ipv4":"155.133.248.34"},{"ipv4":"155.133.248.35"}]},"fra":{"relays":[{"ipv4":"bad"}]},"x":{}}}"#,
        )
        .unwrap();
        assert_eq!(super::parse_sdr(&v), vec!["155.133.248.34", "155.133.248.35"]);
    }
}
