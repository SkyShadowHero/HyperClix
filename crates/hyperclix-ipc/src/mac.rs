//! Shared MAC / Bluetooth address parsing, validation, and formatting.

/// Parse a strict `XX:XX:XX:XX:XX:XX` (6 two-digit hex octets) MAC address in network order.
pub fn parse(addr: &str) -> Option<[u8; 6]> {
    let mut out = [0u8; 6];
    let mut count = 0usize;
    for part in addr.split(':') {
        if count >= 6 || part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        out[count] = u8::from_str_radix(part, 16).ok()?;
        count += 1;
    }
    (count == 6).then_some(out)
}

/// Parse a `XX:XX:XX:XX:XX:XX` Bluetooth address in Linux kernel `bdaddr_t` little-endian order.
pub fn parse_le(addr: &str) -> Option<[u8; 6]> {
    let mut bytes = parse(addr)?;
    bytes.reverse();
    Some(bytes)
}

/// Return `true` when `addr` is a strict `XX:XX:XX:XX:XX:XX` MAC address.
pub fn is_valid(addr: &str) -> bool {
    parse(addr).is_some()
}

/// Format a 6-byte MAC address as lowercase colon-separated hex (`aa:bb:cc:dd:ee:ff`).
pub fn format(mac: [u8; 6]) -> String {
    format!(
        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_validate_and_format_mac_addresses() {
        assert_eq!(
            parse("AA:BB:CC:DD:EE:FF"),
            Some([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff])
        );
        assert_eq!(
            parse_le("01:23:45:67:89:ab"),
            Some([0xab, 0x89, 0x67, 0x45, 0x23, 0x01])
        );
        assert_eq!(
            format([0x01, 0x23, 0x45, 0x67, 0x89, 0xab]),
            "01:23:45:67:89:ab"
        );
        assert!(is_valid("01:23:45:67:89:ab"));
        for bad in [
            "",
            "AA:BB:CC:DD:EE",
            "AA:BB:CC:DD:EE:GG",
            "AABBCCDDEEFF",
            ":::::aaaaaaaaaaaa",
            "a:bb:cc:dd:ee:fff",
            "aa-bb-cc-dd-ee-ff",
            "aa:bb:cc:dd:ee:ff:00",
        ] {
            assert!(!is_valid(bad), "expected invalid: {bad:?}");
        }
    }
}
