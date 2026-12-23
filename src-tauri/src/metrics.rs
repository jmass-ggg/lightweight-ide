use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricsSnapshot {
    pub native_process_rss_kb: Option<u64>,
    pub platform: String,
}

pub fn snapshot() -> MetricsSnapshot {
    MetricsSnapshot {
        native_process_rss_kb: linux_rss_kb(),
        platform: std::env::consts::OS.to_owned(),
    }
}

#[cfg(target_os = "linux")]
fn linux_rss_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        let value = line.strip_prefix("VmRSS:")?.split_whitespace().next()?;
        value.parse().ok()
    })
}

#[cfg(not(target_os = "linux"))]
fn linux_rss_kb() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn reports_process_rss_when_procfs_is_available() {
        #[cfg(target_os = "linux")]
        assert!(super::linux_rss_kb().is_some());
    }
}
