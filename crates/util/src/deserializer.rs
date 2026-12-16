use serde::Deserialize;
use serde::de::Deserializer;
use serde_json::Value;
use std::collections::HashMap;

pub type PropMap = HashMap<String, String>;

/// Converts a JSON value to the string form ZFS/ipadm expect: bools become on/off,
/// strings pass through, and everything else is rendered as compact JSON.
pub fn value_to_string(v: Value) -> String {
    match v {
        Value::Array(a) => a
            .into_iter()
            .map(|s| s.to_string().replace('"', ""))
            .collect::<Vec<_>>()
            .join(","),
        Value::Null => String::new(), // not sure about this... let's see
        Value::String(s) => s,
        Value::Bool(b) => String::from(if b { "on" } else { "off" }),
        Value::Number(n) => {
            if n.is_f64() {
                let as_num = n.to_string().parse::<f64>().unwrap();
                if as_num.round() == as_num {
                    as_num.round().to_string()
                } else {
                    n.to_string()
                }
            } else {
                n.to_string()
            }
        }
        _ => v.to_string(),
    }
}

fn convert_props(raw: HashMap<String, Value>) -> PropMap {
    raw.into_iter()
        .map(|(k, v)| (k, value_to_string(v)))
        .collect()
}

fn convert_nested(raw: HashMap<String, HashMap<String, Value>>) -> HashMap<String, PropMap> {
    raw.into_iter()
        .map(|(group, props)| (group, convert_props(props)))
        .collect()
}

/// Deserializes a map of properties, converting bools to on/off.
pub fn property_deserializer<'de, D>(deserializer: D) -> Result<PropMap, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(convert_props(HashMap::deserialize(deserializer)?))
}

/// As `property_deserializer`, but `null` gives `None`. Pair with `#[serde(default)]`.
pub fn option_property_deserializer<'de, D>(deserializer: D) -> Result<Option<PropMap>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<HashMap<String, Value>>::deserialize(deserializer)?.map(convert_props))
}

/// Deserializes a map of property maps (e.g. protocol -> properties), converting bools to on/off.
pub fn hash_property_deserializer<'de, D>(
    deserializer: D,
) -> Result<HashMap<String, PropMap>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(convert_nested(HashMap::deserialize(deserializer)?))
}

/// As `hash_property_deserializer`, but `null` gives `None`. Pair with `#[serde(default)]`.
pub fn option_hash_property_deserializer<'de, D>(
    deserializer: D,
) -> Result<Option<HashMap<String, PropMap>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(
        Option::<HashMap<String, HashMap<String, Value>>>::deserialize(deserializer)?
            .map(convert_nested),
    )
}

// Mostly LLM-generated tests
#[cfg(test)]
mod test {
    use super::*;
    use serde_json::json;

    fn map(pairs: &[(&str, &str)]) -> PropMap {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn from_text(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }

    // ---------- value_to_string ----------

    #[test]
    fn string_passes_through() {
        assert_eq!(value_to_string(json!("lz4")), "lz4");
    }

    #[test]
    fn empty_string_passes_through() {
        assert_eq!(value_to_string(json!("")), "");
    }

    #[test]
    fn string_whitespace_and_unicode_are_preserved() {
        assert_eq!(value_to_string(json!("  héllo ✓ ")), "  héllo ✓ ");
    }

    #[test]
    fn strings_that_look_like_bools_are_left_alone() {
        // Only real JSON bools are converted.
        assert_eq!(value_to_string(json!("true")), "true");
        assert_eq!(value_to_string(json!("false")), "false");
        assert_eq!(value_to_string(json!("yes")), "yes");
    }

    #[test]
    fn true_becomes_on() {
        assert_eq!(value_to_string(json!(true)), "on");
    }

    #[test]
    fn false_becomes_off() {
        assert_eq!(value_to_string(json!(false)), "off");
    }

    #[test]
    fn integers_are_rendered_plainly() {
        assert_eq!(value_to_string(json!(0)), "0");
        assert_eq!(value_to_string(json!(42)), "42");
        assert_eq!(value_to_string(json!(-7)), "-7");
    }

    #[test]
    fn extreme_integers_are_exact() {
        assert_eq!(value_to_string(json!(u64::MAX)), "18446744073709551615");
        assert_eq!(value_to_string(json!(i64::MIN)), "-9223372036854775808");
    }

    #[test]
    fn fractional_number() {
        assert_eq!(value_to_string(json!(1.5)), "1.5");
    }

    #[test]
    fn whole_float_becomes_int() {
        assert_eq!(value_to_string(from_text("1e3")), "1000");
        assert_eq!(value_to_string(from_text("10.0")), "10");
        assert_eq!(value_to_string(from_text("1000")), "1000");
    }

    #[test]
    fn null_is_empty_string() {
        assert_eq!(value_to_string(Value::Null), "");
    }

    #[test]
    fn array_becomes_joined_list() {
        assert_eq!(value_to_string(json!([1, "a", true])), "1,a,true");
    }

    #[test]
    fn object_becomes_compact_json() {
        // If you're doing this... I dunno. You deserve the error.
        assert_eq!(value_to_string(json!({"a": 1})), r#"{"a":1}"#);
    }

    #[test]
    fn nested_bools_are_not_converted() {
        // Only top-level bools get on/off; bools inside arrays/objects stay as JSON. Again,
        // this would be such a weird thing to see that I don't much care what happens.
        assert_eq!(value_to_string(json!([true])), "true");
    }

    // ---------- property_deserializer ----------

    #[test]
    fn props_empty_map() {
        assert_eq!(property_deserializer(json!({})).unwrap(), PropMap::new());
    }

    #[test]
    fn props_mixed_value_types() {
        let got = property_deserializer(json!({
            "compression": "lz4",
            "atime": false,
            "readonly": true,
            "quota": 1024,
            "ratio": 1.5,
        }))
        .unwrap();
        assert_eq!(
            got,
            map(&[
                ("compression", "lz4"),
                ("atime", "off"),
                ("readonly", "on"),
                ("quota", "1024"),
                ("ratio", "1.5"),
            ])
        );
    }

    #[test]
    fn props_keys_are_untouched() {
        let got = property_deserializer(json!({"On": true, "": false})).unwrap();
        assert_eq!(got, map(&[("On", "on"), ("", "off")]));
    }

    #[test]
    fn props_reject_non_maps() {
        assert!(property_deserializer(json!([1, 2])).is_err());
        assert!(property_deserializer(json!("str")).is_err());
        assert!(property_deserializer(json!(5)).is_err());
        assert!(property_deserializer(Value::Null).is_err());
    }

    #[test]
    fn props_duplicate_keys_last_one_wins() {
        // Pins current behaviour: serde silently keeps the last duplicate.
        let mut de = serde_json::Deserializer::from_str(r#"{"a": 1, "a": 2}"#);
        assert_eq!(property_deserializer(&mut de).unwrap(), map(&[("a", "2")]));
    }

    #[derive(Deserialize, Debug)]
    struct PropsHolder {
        #[serde(deserialize_with = "property_deserializer")]
        props: PropMap,
    }

    #[test]
    fn props_work_as_a_serde_field_attribute() {
        let h: PropsHolder =
            serde_json::from_str(r#"{"props": {"atime": false, "quota": 10}}"#).unwrap();
        assert_eq!(h.props, map(&[("atime", "off"), ("quota", "10")]));
    }

    // ---------- option_property_deserializer ----------

    #[derive(Deserialize, Debug)]
    struct OptHolder {
        #[serde(default, deserialize_with = "option_property_deserializer")]
        props: Option<PropMap>,
        #[serde(default, deserialize_with = "option_hash_property_deserializer")]
        nested: Option<HashMap<String, PropMap>>,
    }

    #[test]
    fn option_props_some_converts_like_the_plain_version() {
        let got = option_property_deserializer(json!({"atime": true, "n": 3})).unwrap();
        assert_eq!(got, Some(map(&[("atime", "on"), ("n", "3")])));
    }

    #[test]
    fn option_props_empty_map_is_some_empty_not_none() {
        assert_eq!(
            option_property_deserializer(json!({})).unwrap(),
            Some(PropMap::new())
        );
    }

    #[test]
    fn option_props_null_is_none() {
        // Fails with "invalid type: null, expected a map" on the original code.
        assert_eq!(option_property_deserializer(Value::Null).unwrap(), None);
    }

    #[test]
    fn option_props_reject_non_maps() {
        assert!(option_property_deserializer(json!([1])).is_err());
        assert!(option_property_deserializer(json!("str")).is_err());
    }

    #[test]
    fn option_fields_absent_with_default_are_none() {
        let h: OptHolder = serde_json::from_str("{}").unwrap();
        assert_eq!(h.props, None);
        assert_eq!(h.nested, None);
    }

    #[test]
    fn option_fields_explicit_null_are_none() {
        let h: OptHolder = serde_json::from_str(r#"{"props": null, "nested": null}"#).unwrap();
        assert_eq!(h.props, None);
        assert_eq!(h.nested, None);
    }

    #[test]
    fn option_fields_present_are_some() {
        let h: OptHolder =
            serde_json::from_str(r#"{"props": {"a": true}, "nested": {"tcp": {"b": false}}}"#)
                .unwrap();
        assert_eq!(h.props, Some(map(&[("a", "on")])));
        assert_eq!(
            h.nested,
            Some(HashMap::from([("tcp".to_string(), map(&[("b", "off")]))]))
        );
    }

    // ---------- hash_property_deserializer ----------

    #[test]
    fn hash_empty_outer() {
        assert!(hash_property_deserializer(json!({})).unwrap().is_empty());
    }

    #[test]
    fn hash_empty_inner() {
        let got = hash_property_deserializer(json!({"tcp": {}})).unwrap();
        assert_eq!(got, HashMap::from([("tcp".to_string(), PropMap::new())]));
    }

    #[test]
    fn hash_converts_values_in_every_group() {
        let got = hash_property_deserializer(json!({
            "tcp": {"ecn": "passive", "sack": true},
            "udp": {"max_buf": 2097152, "smallest_anon_port": 1024},
            "ip": {"forwarding": false},
        }))
        .unwrap();
        assert_eq!(
            got,
            HashMap::from([
                (
                    "tcp".to_string(),
                    map(&[("ecn", "passive"), ("sack", "on")])
                ),
                (
                    "udp".to_string(),
                    map(&[("max_buf", "2097152"), ("smallest_anon_port", "1024")])
                ),
                ("ip".to_string(), map(&[("forwarding", "off")])),
            ])
        );
    }

    #[test]
    fn hash_rejects_flat_map() {
        // A group whose value isn't itself a map is an error, not a coerced string.
        assert!(hash_property_deserializer(json!({"tcp": 5})).is_err());
        assert!(hash_property_deserializer(json!({"tcp": "x"})).is_err());
        assert!(hash_property_deserializer(json!({"tcp": null})).is_err());
    }

    #[test]
    fn hash_rejects_non_maps() {
        assert!(hash_property_deserializer(json!([])).is_err());
        assert!(hash_property_deserializer(Value::Null).is_err());
    }

    // ---------- option_hash_property_deserializer ----------

    #[test]
    fn option_hash_some_converts_like_the_plain_version() {
        let got = option_hash_property_deserializer(json!({"tcp": {"sack": true}})).unwrap();
        assert_eq!(
            got,
            Some(HashMap::from([("tcp".to_string(), map(&[("sack", "on")]))]))
        );
    }

    #[test]
    fn option_hash_empty_is_some_empty_not_none() {
        assert_eq!(
            option_hash_property_deserializer(json!({})).unwrap(),
            Some(HashMap::new())
        );
    }

    #[test]
    fn option_hash_null_is_none() {
        assert_eq!(
            option_hash_property_deserializer(Value::Null).unwrap(),
            None
        );
    }

    #[test]
    fn option_hash_rejects_flat_map() {
        assert!(option_hash_property_deserializer(json!({"tcp": 5})).is_err());
    }
}
