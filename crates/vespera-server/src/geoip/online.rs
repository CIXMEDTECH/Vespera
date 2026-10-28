//! Online IP lookup services. Each sends the queried IP to a third party, so
//! they are only used when chosen in the settings.

use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;

use super::GeoInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    IpApi,
    GeoJs,
    IpInfo,
}

impl Provider {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ipapi" => Some(Self::IpApi),
            "geojs" => Some(Self::GeoJs),
            "ipinfo" => Some(Self::IpInfo),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::IpApi => "ipapi",
            Self::GeoJs => "geojs",
            Self::IpInfo => "ipinfo",
        }
    }

    /// Minimum spacing between background requests, within each service's free quota.
    pub fn spacing(self, keyed: bool) -> Duration {
        match (self, keyed) {
            // Free ip-api.com allows 45 requests per minute.
            (Self::IpApi, false) => Duration::from_millis(1500),
            (Self::IpInfo, false) => Duration::from_millis(1000),
            _ => Duration::from_millis(250),
        }
    }

    fn url(self, ip: &str, key: &str) -> String {
        const FIELDS: &str = "status,message,countryCode,country,regionName,city,as,org";
        match self {
            Self::IpApi if key.is_empty() => format!("http://ip-api.com/json/{ip}?fields={FIELDS}"),
            Self::IpApi => format!("https://pro.ip-api.com/json/{ip}?fields={FIELDS}&key={key}"),
            Self::GeoJs => format!("https://get.geojs.io/v1/ip/geo/{ip}.json"),
            Self::IpInfo if key.is_empty() => format!("https://ipinfo.io/{ip}/json"),
            Self::IpInfo => format!("https://api.ipinfo.io/lite/{ip}?token={key}"),
        }
    }

    /// Query the service; returns the parsed result and the raw response.
    pub async fn lookup(self, http: &reqwest::Client, ip: &str, key: &str) -> Result<(GeoInfo, Value)> {
        let resp = http
            .get(self.url(ip, key.trim()))
            .timeout(Duration::from_secs(8))
            .send()
            .await
            .with_context(|| format!("{} unreachable", self.id()))?;
        let status = resp.status();
        let raw: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let msg = str_of(&raw, &["message", "error", "reason"]).unwrap_or_default();
            anyhow::bail!("{} returned HTTP {status} {msg}", self.id());
        }
        let info = self.parse_response(&raw)?;
        Ok((info, raw))
    }

    pub fn parse_response(self, v: &Value) -> Result<GeoInfo> {
        let info = match self {
            Self::IpApi => {
                if v["status"].as_str() != Some("success") {
                    anyhow::bail!("ip-api.com: {}", v["message"].as_str().unwrap_or("lookup failed"));
                }
                let (asn, org) = split_as(v["as"].as_str().unwrap_or_default());
                GeoInfo {
                    country: code(v["countryCode"].as_str()),
                    country_name: str_of(v, &["country"]),
                    region: str_of(v, &["regionName"]),
                    city: str_of(v, &["city"]),
                    asn,
                    org: org.or_else(|| str_of(v, &["org"])),
                    source: self.id().into(),
                }
            }
            Self::GeoJs => GeoInfo {
                country: code(v["country_code"].as_str()),
                country_name: str_of(v, &["country"]),
                region: str_of(v, &["region"]),
                city: str_of(v, &["city"]),
                asn: v["asn"].as_u64().map(|n| format!("AS{n}")).or_else(|| str_of(v, &["asn"])),
                org: str_of(v, &["organization_name", "organization"]),
                source: self.id().into(),
            },
            Self::IpInfo => {
                if v.get("bogon").and_then(Value::as_bool) == Some(true) {
                    anyhow::bail!("ipinfo.io: not a public address");
                }
                let (asn, org) = split_as(v["org"].as_str().unwrap_or_default());
                // The lite API names the country `country_code`; the free API puts the code in `country`.
                let country = code(v["country_code"].as_str()).or_else(|| code(v["country"].as_str()));
                let name = v["country_code"].is_string().then(|| str_of(v, &["country"])).flatten();
                GeoInfo {
                    country,
                    country_name: name,
                    region: str_of(v, &["region"]),
                    city: str_of(v, &["city"]),
                    asn: str_of(v, &["asn"]).or(asn),
                    org: str_of(v, &["as_name"]).or(org),
                    source: self.id().into(),
                }
            }
        };
        // Anycast and some cloud ranges have no country; keep the network details anyway.
        Ok(info)
    }
}

fn str_of(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| v[*k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
}

fn code(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| s.len() == 2 && s.chars().all(|c| c.is_ascii_alphabetic())).map(str::to_uppercase)
}

/// `"AS13335 Cloudflare, Inc."` -> (`AS13335`, `Cloudflare, Inc.`).
fn split_as(s: &str) -> (Option<String>, Option<String>) {
    let s = s.trim();
    match s.split_once(' ') {
        Some((a, rest)) if a.starts_with("AS") && a[2..].chars().all(|c| c.is_ascii_digit()) => {
            (Some(a.to_string()), Some(rest.trim().to_string()).filter(|r| !r.is_empty()))
        }
        _ => (None, Some(s.to_string()).filter(|r| !r.is_empty())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ip_api() {
        let v = json!({"status": "success", "country": "Japan", "countryCode": "JP", "regionName": "Tokyo",
            "city": "Tokyo", "org": "Example", "as": "AS2516 KDDI CORPORATION"});
        let g = Provider::IpApi.parse_response(&v).unwrap();
        assert_eq!(g.country.as_deref(), Some("JP"));
        assert_eq!(g.asn.as_deref(), Some("AS2516"));
        assert_eq!(g.org.as_deref(), Some("KDDI CORPORATION"));
        let fail = json!({"status": "fail", "message": "private range"});
        assert!(Provider::IpApi.parse_response(&fail).unwrap_err().to_string().contains("private range"));
    }

    #[test]
    fn geojs() {
        let v = json!({"country_code": "US", "country": "United States", "asn": 13335,
            "organization_name": "Cloudflare", "city": null});
        let g = Provider::GeoJs.parse_response(&v).unwrap();
        assert_eq!((g.country.as_deref(), g.asn.as_deref()), (Some("US"), Some("AS13335")));
        assert_eq!(g.city, None);
        let anycast = json!({"asn": 13335, "ip": "2606:4700:4700::1111", "organization_name": "Cloudflare, Inc."});
        let g = Provider::GeoJs.parse_response(&anycast).unwrap();
        assert_eq!((g.country, g.org.as_deref()), (None, Some("Cloudflare, Inc.")));
    }

    #[test]
    fn ipinfo_both_apis() {
        let free = json!({"ip": "1.1.1.1", "city": "Brisbane", "region": "Queensland", "country": "AU",
            "org": "AS13335 Cloudflare, Inc."});
        let g = Provider::IpInfo.parse_response(&free).unwrap();
        assert_eq!((g.country.as_deref(), g.country_name.as_deref()), (Some("AU"), None));
        assert_eq!(g.org.as_deref(), Some("Cloudflare, Inc."));
        let lite = json!({"ip": "1.1.1.1", "asn": "AS13335", "as_name": "Cloudflare, Inc.",
            "country_code": "AU", "country": "Australia"});
        let g = Provider::IpInfo.parse_response(&lite).unwrap();
        assert_eq!((g.country.as_deref(), g.country_name.as_deref()), (Some("AU"), Some("Australia")));
        assert!(Provider::IpInfo.parse_response(&json!({"ip": "10.0.0.1", "bogon": true})).is_err());
    }
}
