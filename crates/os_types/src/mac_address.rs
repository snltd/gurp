use anyhow::{anyhow, bail};
use serde::Deserialize;
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct MacAddress([u8; 6]);

impl TryFrom<String> for MacAddress {
    type Error = anyhow::Error;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl TryFrom<&str> for MacAddress {
    type Error = anyhow::Error;

    fn try_from(s: &str) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl FromStr for MacAddress {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let octets = s
            .split(':')
            .map(|o| {
                if o.is_empty() || o.len() > 2 || !o.chars().all(|c| c.is_ascii_hexdigit()) {
                    bail!("bad octet {o:?} in MAC address {s:?}");
                }
                Ok(u8::from_str_radix(o, 16)?)
            })
            .collect::<anyhow::Result<Vec<_>>>()?;

        let octets: [u8; 6] = octets
            .try_into()
            .map_err(|_| anyhow!("MAC address {s:?} must have 6 octets"))?;

        Ok(Self(octets))
    }
}

impl fmt::Display for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let o = self.0;
        write!(
            f,
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            o[0], o[1], o[2], o[3], o[4], o[5]
        )
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use serde::Deserialize;

    fn mac(s: &str) -> MacAddress {
        s.parse()
            .unwrap_or_else(|e| panic!("{s:?} should parse: {e}"))
    }

    // ---- parsing: valid ----

    #[test]
    fn parses_full_width_octets() {
        assert_eq!(
            mac("02:08:20:30:a8:55").0,
            [0x02, 0x08, 0x20, 0x30, 0xa8, 0x55]
        );
    }

    #[test]
    fn parses_dladm_style_unpadded_octets() {
        assert_eq!(
            mac("2:8:20:30:a8:55").0,
            [0x02, 0x08, 0x20, 0x30, 0xa8, 0x55]
        );
    }

    #[test]
    fn parses_uppercase_hex() {
        assert_eq!(mac("02:08:20:30:A8:55"), mac("02:08:20:30:a8:55"));
    }

    #[test]
    fn parses_all_zeros_and_all_ones() {
        assert_eq!(mac("0:0:0:0:0:0").0, [0; 6]);
        assert_eq!(mac("ff:ff:ff:ff:ff:ff").0, [0xff; 6]);
    }

    // ---- equality: the point of the type ----

    #[test]
    fn padded_unpadded_and_mixed_case_are_equal() {
        let from_dladm = mac("2:8:20:30:a8:55");
        let from_config = mac("02:08:20:30:A8:55");
        assert_eq!(from_dladm, from_config);
    }

    #[test]
    fn different_addresses_are_not_equal() {
        assert_ne!(mac("2:8:20:30:a8:55"), mac("2:8:20:30:a8:56"));
    }

    #[test]
    fn usable_in_hash_set() {
        let set: std::collections::HashSet<_> =
            [mac("2:8:20:30:a8:55"), mac("02:08:20:30:A8:55")].into();
        assert_eq!(set.len(), 1);
    }

    // ---- display ----

    #[test]
    fn display_is_lowercase_and_zero_padded() {
        assert_eq!(mac("2:8:20:30:A8:5").to_string(), "02:08:20:30:a8:05");
    }

    #[test]
    fn display_round_trips() {
        let m = mac("2:8:20:30:a8:55");
        assert_eq!(mac(&m.to_string()), m);
    }

    // ---- parsing: invalid ----

    #[test]
    fn rejects_too_few_octets() {
        assert!("2:8:20:30:a8".parse::<MacAddress>().is_err());
    }

    #[test]
    fn rejects_too_many_octets() {
        assert!("2:8:20:30:a8:55:66".parse::<MacAddress>().is_err());
    }

    #[test]
    fn rejects_empty_string() {
        assert!("".parse::<MacAddress>().is_err());
    }

    #[test]
    fn rejects_empty_octets() {
        assert!("2:8::30:a8:55".parse::<MacAddress>().is_err());
        assert!(":2:8:20:30:a8".parse::<MacAddress>().is_err());
        assert!("2:8:20:30:a8:".parse::<MacAddress>().is_err());
    }

    #[test]
    fn rejects_three_digit_octets() {
        assert!("002:8:20:30:a8:55".parse::<MacAddress>().is_err());
    }

    #[test]
    fn rejects_non_hex() {
        assert!("2:8:20:30:a8:zz".parse::<MacAddress>().is_err());
        assert!("2:8:20:30:a8:g5".parse::<MacAddress>().is_err());
    }

    #[test]
    fn rejects_wrong_separator() {
        assert!("02-08-20-30-a8-55".parse::<MacAddress>().is_err());
        assert!("0208.2030.a855".parse::<MacAddress>().is_err());
    }

    #[test]
    fn rejects_surrounding_whitespace() {
        assert!(" 2:8:20:30:a8:55".parse::<MacAddress>().is_err());
        assert!("2:8:20:30:a8:55\n".parse::<MacAddress>().is_err());
    }

    #[test]
    fn rejects_signs_and_prefixes() {
        // from_str_radix accepts a leading '+', so this guards against it
        assert!("+2:8:20:30:a8:55".parse::<MacAddress>().is_err());
        assert!("0x2:8:20:30:a8:55".parse::<MacAddress>().is_err());
    }

    #[test]
    fn rejects_escaped_colons() {
        // escaping is dladm -p's business; split_parseable strips it first
        assert!(r"2\:8\:20\:30\:a8\:55".parse::<MacAddress>().is_err());
    }

    // ---- serde ----

    #[derive(Deserialize, Debug, PartialEq)]
    struct Holder {
        mac_address: Option<MacAddress>,
    }

    #[test]
    fn deserializes_from_json_string() {
        let h: Holder = serde_json::from_str(r#"{"mac_address": "2:8:20:30:A8:55"}"#).unwrap();
        assert_eq!(h.mac_address, Some(mac("02:08:20:30:a8:55")));
    }

    #[test]
    fn deserializes_missing_option_as_none() {
        let h: Holder = serde_json::from_str(r#"{"mac_address": null}"#).unwrap();
        assert_eq!(h.mac_address, None);
    }

    #[test]
    fn deserialization_rejects_bad_address() {
        let r: Result<Holder, _> = serde_json::from_str(r#"{"mac_address": "nope"}"#);
        assert!(r.is_err());
    }
}
