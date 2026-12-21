//! YAML → JSON values. Any scalar key is taken as text (a port `21889:` is the
//! key "21889"), which serde_json's own value refuses.
use std::fmt;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

pub fn parse(text: &str) -> Result<Value, String> {
    let any: Any = serde_saphyr::from_str(text).map_err(|e| e.to_string())?;
    Ok(any.0)
}

struct Any(Value);
struct Key(String);

impl<'de> Deserialize<'de> for Any {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(AnyVisitor)
    }
}

struct AnyVisitor;

impl<'de> Visitor<'de> for AnyVisitor {
    type Value = Any;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any YAML value")
    }
    fn visit_bool<E>(self, v: bool) -> Result<Any, E> {
        Ok(Any(Value::Bool(v)))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Any, E> {
        Ok(Any(Value::Number(v.into())))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Any, E> {
        Ok(Any(Value::Number(v.into())))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Any, E> {
        Ok(Any(Number::from_f64(v).map_or(Value::Null, Value::Number)))
    }
    fn visit_str<E>(self, v: &str) -> Result<Any, E> {
        Ok(Any(Value::String(v.to_owned())))
    }
    fn visit_string<E>(self, v: String) -> Result<Any, E> {
        Ok(Any(Value::String(v)))
    }
    fn visit_unit<E>(self) -> Result<Any, E> {
        Ok(Any(Value::Null))
    }
    fn visit_none<E>(self) -> Result<Any, E> {
        Ok(Any(Value::Null))
    }
    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Any, D::Error> {
        Any::deserialize(d)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Any, A::Error> {
        let mut out = Vec::new();
        while let Some(Any(v)) = seq.next_element()? {
            out.push(v);
        }
        Ok(Any(Value::Array(out)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Any, A::Error> {
        let mut out = Map::new();
        while let Some((Key(k), Any(v))) = map.next_entry()? {
            out.insert(k, v);
        }
        Ok(Any(Value::Object(out)))
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct KeyVisitor;
        impl Visitor<'_> for KeyVisitor {
            type Value = Key;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a scalar key")
            }
            fn visit_str<E>(self, v: &str) -> Result<Key, E> {
                Ok(Key(v.to_owned()))
            }
            fn visit_string<E>(self, v: String) -> Result<Key, E> {
                Ok(Key(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Key, E> {
                Ok(Key(v.to_string()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Key, E> {
                Ok(Key(v.to_string()))
            }
            fn visit_bool<E>(self, v: bool) -> Result<Key, E> {
                Ok(Key(v.to_string()))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Key, E> {
                Ok(Key(v.to_string()))
            }
        }
        d.deserialize_any(KeyVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_keys_become_text() {
        let v = parse("ports:\n  21889: { name: http }\nlist: [1, a, true]\n").unwrap();
        assert_eq!(v["ports"]["21889"]["name"], "http");
        assert_eq!(v["list"][2], true);
    }
}
