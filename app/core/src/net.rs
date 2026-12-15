//! HTTP helpers (upstream data files, dynamic preset sources).
use std::time::Duration;

/// Latest app release (tags look like "app-v1.1.0").
pub const LATEST_RELEASE_API: &str = "https://api.github.com/repos/MaximKabaev/zapret-discord-youtube/releases/latest";
pub const RELEASES_URL: &str = "https://github.com/MaximKabaev/zapret-discord-youtube/releases/latest";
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

/// "app-v1.2.0" / "v1.2.0" / "1.2.0" -> (1, 2, 0).
pub fn parse_version(tag: &str) -> Option<(u32, u32, u32)> {
    let v = tag.trim().trim_start_matches("app-").trim_start_matches('v');
    let mut it = v.split(|c: char| c == '.' || c == '-').map(|p| p.parse::<u32>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

/// Latest released app version and its page.
pub fn latest_release() -> Result<(String, String), String> {
    let v: serde_json::Value = serde_json::from_str(&get_text(LATEST_RELEASE_API)?).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("No release found")?.to_string();
    let url = v["html_url"].as_str().unwrap_or(RELEASES_URL).to_string();
    Ok((tag, url))
}

#[cfg(test)]
mod version_tests {
    #[test]
    fn versions() {
        assert_eq!(super::parse_version("app-v1.2.3"), Some((1, 2, 3)));
        assert_eq!(super::parse_version("v1.10"), Some((1, 10, 0)));
        assert!(super::parse_version("app-v1.10.0") > super::parse_version("1.9.9"));
        assert_eq!(super::parse_version("nope"), None);
    }
}
