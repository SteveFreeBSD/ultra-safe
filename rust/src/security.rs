use std::net::IpAddr;

use anyhow::{Context, Result};
use ipnet::{IpNet, Ipv4Net, Ipv6Net};

#[derive(Clone, Debug, Default)]
pub struct IpPolicy {
    allow: Vec<IpNet>,
    block: Vec<IpNet>,
}

impl IpPolicy {
    pub fn new(allow: Vec<IpNet>, block: Vec<IpNet>) -> Self {
        Self { allow, block }
    }

    pub fn allow_len(&self) -> usize {
        self.allow.len()
    }

    pub fn block_len(&self) -> usize {
        self.block.len()
    }

    pub fn check(&self, ip: IpAddr) -> bool {
        if let Some(ipnet) = self.allow.iter().find(|net| net.contains(&ip)) {
            // Explicit allow always wins
            return ipnet.contains(&ip);
        }

        if !self.allow.is_empty() {
            // Allow list present and IP not found
            return false;
        }

        // No allow list, fall back to block rules
        !self.block.iter().any(|net| net.contains(&ip))
    }
}

pub fn parse_ip_list(raw: &str) -> Result<Vec<IpNet>> {
    raw.split(',')
        .filter_map(|token| {
            let trimmed = token.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        })
        .map(|item| parse_ipnet(item))
        .collect()
}

fn parse_ipnet(item: &str) -> Result<IpNet> {
    if let Ok(ip) = item.parse::<IpAddr>() {
        return Ok(match ip {
            IpAddr::V4(v4) => IpNet::V4(Ipv4Net::new(v4, 32)?),
            IpAddr::V6(v6) => IpNet::V6(Ipv6Net::new(v6, 128)?),
        });
    }
    item.parse::<IpNet>()
        .with_context(|| format!("invalid IP/CIDR entry '{item}'"))
}

pub fn load_ip_policy_from_env() -> Result<IpPolicy> {
    let allow_raw = std::env::var("ULTRASAFE_IP_ALLOW").unwrap_or_default();
    let block_raw = std::env::var("ULTRASAFE_IP_BLOCK").unwrap_or_default();
    let allow = if allow_raw.trim().is_empty() {
        Vec::new()
    } else {
        parse_ip_list(&allow_raw)?
    };
    let block = if block_raw.trim().is_empty() {
        Vec::new()
    } else {
        parse_ip_list(&block_raw)?
    };
    Ok(IpPolicy::new(allow, block))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ip_policy_allows_when_list_empty() {
        let policy = IpPolicy::new(Vec::new(), Vec::new());
        assert!(policy.check(IpAddr::from([127, 0, 0, 1])));
    }

    #[test]
    fn ip_policy_blocks_when_not_in_allow() {
        let allow = parse_ip_list("10.0.0.1").unwrap();
        let policy = IpPolicy::new(allow, Vec::new());
        assert!(policy.check(IpAddr::from([10, 0, 0, 1])));
        assert!(!policy.check(IpAddr::from([10, 0, 0, 2])));
    }

    #[test]
    fn ip_policy_allow_overrides_block() {
        let allow = parse_ip_list("10.0.0.1").unwrap();
        let block = parse_ip_list("10.0.0.0/24").unwrap();
        let policy = IpPolicy::new(allow, block);
        assert!(policy.check(IpAddr::from([10, 0, 0, 1])));
    }

    #[test]
    fn ip_policy_blocks_when_in_blocklist() {
        let block = parse_ip_list("10.0.0.0/24").unwrap();
        let policy = IpPolicy::new(Vec::new(), block);
        assert!(!policy.check(IpAddr::from([10, 0, 0, 42])));
    }
}
