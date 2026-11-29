//! Pure-Rust Linux `nl80211` Generic Netlink query for Wi-Fi hardware interface concurrency.
//!
//! Reads `NL80211_CMD_GET_WIPHY` (`NL80211_ATTR_INTERFACE_COMBINATIONS`) directly from the
//! kernel without spawning `iw` or requiring root privileges, so HyperClix can determine
//! whether the wireless hardware supports concurrent `managed` interfaces (`hcp2p0` alongside
//! the host's primary Wi-Fi station) or must restrict identity selection to `OTHER_PC (21)`.

use std::{
    collections::BTreeMap,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::Path,
};

const NLM_F_REQUEST: u16 = 0x0001;
const NLM_F_DUMP: u16 = 0x0300;
const NLMSG_ERROR: u16 = 0x0002;
const NLMSG_DONE: u16 = 0x0003;
const NLA_TYPE_MASK: u16 = 0x3fff;

const GENL_ID_CTRL: u16 = 16;
const CTRL_CMD_GETFAMILY: u8 = 3;
const CTRL_ATTR_FAMILY_ID: u16 = 1;
const CTRL_ATTR_FAMILY_NAME: u16 = 2;

const NL80211_CMD_GET_WIPHY: u8 = 1;
const NL80211_ATTR_WIPHY: u16 = 1;
const NL80211_ATTR_INTERFACE_COMBINATIONS: u16 = 120;
const NL80211_ATTR_SPLIT_WIPHY_DUMP: u16 = 174;

const NL80211_IFTYPE_STATION: u16 = 2;
const NL80211_IFACE_LIMIT_MAX: u16 = 1;
const NL80211_IFACE_LIMIT_TYPES: u16 = 2;
const NL80211_IFACE_COMB_LIMITS: u16 = 1;
const NL80211_IFACE_COMB_MAXNUM: u16 = 2;
const NL80211_IFACE_COMB_NUM_CHANNELS: u16 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiConcurrencyInfo {
    /// Maximum number of concurrent `managed` (`NL80211_IFTYPE_STATION`) interfaces
    /// permitted by the best local Wi-Fi hardware wiphy.
    pub max_managed_concurrent: u32,
    /// Maximum concurrent channels reported alongside a multi-managed combination.
    pub max_channels: u32,
    /// `true` iff hardware allows `>= 2` concurrent `managed` interfaces (required for
    /// `PC (4)` concurrent `hcp2p0` Wi-Fi Direct without dropping host Wi-Fi).
    pub supports_concurrent_p2p: bool,
    /// Human-readable summary suitable for onboarding & diagnostics.
    pub detail: String,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct WiphyConcurrency {
    max_managed: u32,
    max_channels: u32,
}

/// Probe hardware Wi-Fi interface concurrency for the host's physical wireless interfaces.
pub fn probe_wifi_concurrency(wifi_interfaces: &[String]) -> WifiConcurrencyInfo {
    if wifi_interfaces.is_empty() {
        return WifiConcurrencyInfo {
            max_managed_concurrent: 0,
            max_channels: 0,
            supports_concurrent_p2p: false,
            detail: "No wireless adapter detected; LAN only (OTHER_PC 21)".into(),
        };
    }

    let phy_indices: Vec<u32> = wifi_interfaces
        .iter()
        .filter_map(|iface| read_wiphy_index(iface))
        .collect();

    let all_wiphys = match query_all_wiphys() {
        Ok(map) => map,
        Err(err) => {
            tracing::warn!("[nl80211] failed to query wiphy combinations: {err}");
            return WifiConcurrencyInfo {
                max_managed_concurrent: 1,
                max_channels: 1,
                supports_concurrent_p2p: false,
                detail: format!(
                    "{} · Failed to query hardware concurrency ({err}); OTHER_PC (21) recommended",
                    wifi_interfaces.join(", ")
                ),
            };
        }
    };

    let mut best = WiphyConcurrency {
        max_managed: 1,
        max_channels: 1,
    };
    let mut matched_any = false;

    for (idx, info) in &all_wiphys {
        if !phy_indices.is_empty() && !phy_indices.contains(idx) {
            continue;
        }
        matched_any = true;
        if info.max_managed > best.max_managed
            || (info.max_managed == best.max_managed && info.max_channels > best.max_channels)
        {
            best = *info;
        }
    }

    if !matched_any {
        for info in all_wiphys.values() {
            if info.max_managed > best.max_managed
                || (info.max_managed == best.max_managed && info.max_channels > best.max_channels)
            {
                best = *info;
            }
        }
    }

    let supports_concurrent_p2p = best.max_managed >= 2;
    let ifaces = wifi_interfaces.join(", ");
    let detail = if supports_concurrent_p2p {
        format!(
            "{ifaces} · Supports {m} concurrent managed interfaces (up to {c} channels, PC concurrent P2P supported)",
            m = best.max_managed,
            c = best.max_channels.max(1)
        )
    } else {
        format!(
            "{ifaces} · Hardware supports only {m} managed interface(s); use OTHER_PC (21) for MiShare compatibility",
            m = best.max_managed.max(1)
        )
    };

    WifiConcurrencyInfo {
        max_managed_concurrent: best.max_managed.max(1),
        max_channels: best.max_channels.max(1),
        supports_concurrent_p2p,
        detail,
    }
}

fn read_wiphy_index(iface: &str) -> Option<u32> {
    let path = Path::new("/sys/class/net")
        .join(iface)
        .join("phy80211/index");
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn open_genetlink_socket() -> io::Result<OwnedFd> {
    let raw = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::NETLINK_GENERIC,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };

    let tv = libc::timeval {
        tv_sec: 2,
        tv_usec: 0,
    };
    unsafe {
        libc::setsockopt(
            fd.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            (&raw const tv).cast(),
            std::mem::size_of::<libc::timeval>() as libc::socklen_t,
        );
    }

    let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    addr.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    let rc = unsafe {
        libc::bind(
            fd.as_raw_fd(),
            (&raw const addr).cast(),
            std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(fd)
}

fn align4(len: usize) -> usize {
    (len + 3) & !3
}

fn push_nla(buf: &mut Vec<u8>, kind: u16, payload: &[u8]) {
    let total = 4 + payload.len();
    buf.extend_from_slice(&(total as u16).to_le_bytes());
    buf.extend_from_slice(&kind.to_le_bytes());
    buf.extend_from_slice(payload);
    let pad = align4(total) - total;
    buf.resize(buf.len() + pad, 0);
}

fn build_genl_msg(msg_type: u16, flags: u16, seq: u32, cmd: u8, attrs: &[u8]) -> Vec<u8> {
    let total_len = 16 + 4 + attrs.len();
    let mut msg = Vec::with_capacity(total_len);
    // nlmsghdr (16 bytes)
    msg.extend_from_slice(&(total_len as u32).to_le_bytes());
    msg.extend_from_slice(&msg_type.to_le_bytes());
    msg.extend_from_slice(&flags.to_le_bytes());
    msg.extend_from_slice(&seq.to_le_bytes());
    msg.extend_from_slice(&0u32.to_le_bytes()); // pid = kernel auto
    // genlmsghdr (4 bytes)
    msg.push(cmd);
    msg.push(1); // version
    msg.extend_from_slice(&0u16.to_le_bytes());
    msg.extend_from_slice(attrs);
    msg
}

fn send_netlink(fd: &OwnedFd, msg: &[u8]) -> io::Result<()> {
    let mut dst: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    dst.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    let sent = unsafe {
        libc::sendto(
            fd.as_raw_fd(),
            msg.as_ptr().cast(),
            msg.len(),
            0,
            (&raw const dst).cast(),
            std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn recv_netlink<'a>(fd: &OwnedFd, buf: &'a mut [u8]) -> io::Result<&'a [u8]> {
    let n = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(&buf[..n as usize])
}

struct NlaIter<'a> {
    buf: &'a [u8],
}

impl<'a> NlaIter<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf }
    }
}

impl<'a> Iterator for NlaIter<'a> {
    type Item = (u16, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        if self.buf.len() < 4 {
            return None;
        }
        let len = u16::from_le_bytes([self.buf[0], self.buf[1]]) as usize;
        let kind = u16::from_le_bytes([self.buf[2], self.buf[3]]) & NLA_TYPE_MASK;
        if len < 4 || len > self.buf.len() {
            self.buf = &[];
            return None;
        }
        let payload = &self.buf[4..len];
        let step = align4(len).min(self.buf.len());
        self.buf = &self.buf[step..];
        Some((kind, payload))
    }
}

fn read_u16(b: &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(..2)?.try_into().ok()?))
}

fn read_u32(b: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?))
}

fn resolve_nl80211_family_id(fd: &OwnedFd) -> io::Result<u16> {
    let mut attrs = Vec::new();
    push_nla(&mut attrs, CTRL_ATTR_FAMILY_NAME, b"nl80211\0");
    let req = build_genl_msg(GENL_ID_CTRL, NLM_F_REQUEST, 1, CTRL_CMD_GETFAMILY, &attrs);
    send_netlink(fd, &req)?;

    let mut rx = vec![0u8; 8192];
    let data = recv_netlink(fd, &mut rx)?;
    let mut offset = 0usize;
    while offset + 16 <= data.len() {
        let Some(len) = read_u32(&data[offset..]).map(|v| v as usize) else {
            break;
        };
        let Some(kind) = read_u16(&data[offset + 4..]) else {
            break;
        };
        if len < 16 || offset + len > data.len() {
            break;
        }
        if kind == NLMSG_ERROR {
            let err = i32::from_le_bytes(
                data.get(offset + 16..offset + 20)
                    .and_then(|s| s.try_into().ok())
                    .unwrap_or([0; 4]),
            );
            if err != 0 {
                return Err(io::Error::from_raw_os_error(-err));
            }
        } else if len >= 20 {
            for (attr_kind, payload) in NlaIter::new(&data[offset + 20..offset + len]) {
                if attr_kind == CTRL_ATTR_FAMILY_ID
                    && let Some(id) = read_u16(payload)
                {
                    return Ok(id);
                }
            }
        }
        offset += align4(len);
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "nl80211 family id not found",
    ))
}

fn query_all_wiphys() -> io::Result<BTreeMap<u32, WiphyConcurrency>> {
    let fd = open_genetlink_socket()?;
    let family_id = resolve_nl80211_family_id(&fd)?;

    let mut attrs = Vec::new();
    push_nla(&mut attrs, NL80211_ATTR_SPLIT_WIPHY_DUMP, &[]);
    let req = build_genl_msg(
        family_id,
        NLM_F_REQUEST | NLM_F_DUMP,
        2,
        NL80211_CMD_GET_WIPHY,
        &attrs,
    );
    send_netlink(&fd, &req)?;

    let mut results: BTreeMap<u32, WiphyConcurrency> = BTreeMap::new();
    let mut rx = vec![0u8; 65536];

    for _ in 0..256 {
        let data = recv_netlink(&fd, &mut rx)?;
        let mut done = false;
        let mut offset = 0usize;
        while offset + 16 <= data.len() {
            let Some(len) = read_u32(&data[offset..]).map(|v| v as usize) else {
                break;
            };
            let Some(kind) = read_u16(&data[offset + 4..]) else {
                break;
            };
            if len < 16 || offset + len > data.len() {
                break;
            }
            if kind == NLMSG_DONE {
                done = true;
                break;
            }
            if kind == NLMSG_ERROR {
                let err = i32::from_le_bytes(
                    data.get(offset + 16..offset + 20)
                        .and_then(|s| s.try_into().ok())
                        .unwrap_or([0; 4]),
                );
                if err != 0 {
                    return Err(io::Error::from_raw_os_error(-err));
                }
                done = true;
                break;
            }
            if kind == family_id && len >= 20 {
                let mut wiphy_idx = None;
                let mut comb_payload = None;
                for (attr_kind, payload) in NlaIter::new(&data[offset + 20..offset + len]) {
                    match attr_kind {
                        NL80211_ATTR_WIPHY => wiphy_idx = read_u32(payload),
                        NL80211_ATTR_INTERFACE_COMBINATIONS => comb_payload = Some(payload),
                        _ => {}
                    }
                }
                if let Some(idx) = wiphy_idx {
                    let entry = results.entry(idx).or_insert(WiphyConcurrency {
                        max_managed: 1,
                        max_channels: 1,
                    });
                    if let Some(comb_bytes) = comb_payload {
                        let parsed = parse_interface_combinations(comb_bytes);
                        if parsed.max_managed > entry.max_managed
                            || (parsed.max_managed == entry.max_managed
                                && parsed.max_channels > entry.max_channels)
                        {
                            *entry = parsed;
                        }
                    }
                }
            }
            offset += align4(len);
        }
        if done {
            break;
        }
    }
    Ok(results)
}

/// Parse nested `NL80211_ATTR_INTERFACE_COMBINATIONS` payload into max concurrent
/// `NL80211_IFTYPE_STATION` (`managed`) interfaces and associated channel count.
fn parse_interface_combinations(bytes: &[u8]) -> WiphyConcurrency {
    let mut best = WiphyConcurrency {
        max_managed: 1,
        max_channels: 1,
    };
    for (_, comb_payload) in NlaIter::new(bytes) {
        let mut max_total: u32 = 0;
        let mut num_channels: u32 = 1;
        let mut managed_limit_sum: u32 = 0;

        for (field, payload) in NlaIter::new(comb_payload) {
            match field {
                NL80211_IFACE_COMB_MAXNUM => {
                    if let Some(v) = read_u32(payload) {
                        max_total = v;
                    }
                }
                NL80211_IFACE_COMB_NUM_CHANNELS => {
                    if let Some(v) = read_u32(payload) {
                        num_channels = v;
                    }
                }
                NL80211_IFACE_COMB_LIMITS => {
                    for (_, limit_payload) in NlaIter::new(payload) {
                        let mut limit_max: u32 = 0;
                        let mut has_managed = false;
                        for (lf, lp) in NlaIter::new(limit_payload) {
                            match lf {
                                NL80211_IFACE_LIMIT_MAX => {
                                    if let Some(v) = read_u32(lp) {
                                        limit_max = v;
                                    }
                                }
                                NL80211_IFACE_LIMIT_TYPES => {
                                    for (iftype, _) in NlaIter::new(lp) {
                                        if iftype == NL80211_IFTYPE_STATION {
                                            has_managed = true;
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                        if has_managed {
                            managed_limit_sum = managed_limit_sum.saturating_add(limit_max);
                        }
                    }
                }
                _ => {}
            }
        }

        let effective_managed = if max_total > 0 {
            managed_limit_sum.min(max_total)
        } else {
            managed_limit_sum
        };
        if effective_managed > best.max_managed
            || (effective_managed == best.max_managed && num_channels > best.max_channels)
        {
            best = WiphyConcurrency {
                max_managed: effective_managed,
                max_channels: num_channels.max(1),
            };
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_combination(managed_max: u32, total_max: u32, num_channels: u32) -> Vec<u8> {
        let mut types = Vec::new();
        push_nla(&mut types, NL80211_IFTYPE_STATION, &[]);

        let mut limit = Vec::new();
        push_nla(
            &mut limit,
            NL80211_IFACE_LIMIT_MAX,
            &managed_max.to_le_bytes(),
        );
        push_nla(&mut limit, NL80211_IFACE_LIMIT_TYPES, &types);

        let mut limits = Vec::new();
        push_nla(&mut limits, 1, &limit);

        let mut comb = Vec::new();
        push_nla(&mut comb, NL80211_IFACE_COMB_LIMITS, &limits);
        push_nla(
            &mut comb,
            NL80211_IFACE_COMB_MAXNUM,
            &total_max.to_le_bytes(),
        );
        push_nla(
            &mut comb,
            NL80211_IFACE_COMB_NUM_CHANNELS,
            &num_channels.to_le_bytes(),
        );

        let mut outer = Vec::new();
        push_nla(&mut outer, 1, &comb);
        outer
    }

    #[test]
    fn parses_single_and_multi_managed_combinations() {
        let single = build_combination(1, 2, 1);
        let parsed_single = parse_interface_combinations(&single);
        assert_eq!(parsed_single.max_managed, 1);
        assert_eq!(parsed_single.max_channels, 1);

        let dual = build_combination(2, 3, 2);
        let parsed_dual = parse_interface_combinations(&dual);
        assert_eq!(parsed_dual.max_managed, 2);
        assert_eq!(parsed_dual.max_channels, 2);

        // Total cap constrains managed limit even if limit says 3.
        let capped = build_combination(3, 1, 1);
        assert_eq!(parse_interface_combinations(&capped).max_managed, 1);
    }

    #[test]
    fn probe_wifi_concurrency_handles_empty_and_live_host_safely() {
        let empty = probe_wifi_concurrency(&[]);
        assert!(!empty.supports_concurrent_p2p);
        assert_eq!(empty.max_managed_concurrent, 0);

        let ifaces = crate::discovery::wireless_interfaces();
        let info = probe_wifi_concurrency(&ifaces);
        if !ifaces.is_empty() {
            assert!(info.max_managed_concurrent >= 1);
        }
    }
}
