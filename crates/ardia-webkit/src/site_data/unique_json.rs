use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use super::media_storage::{MAX_JSON_DEPTH, MAX_JSON_NODES};

pub(super) enum ParsedJson {
    Ok(Value),
    BudgetExceeded,
    Malformed,
}

struct UniqueJson<'a> {
    depth: usize,
    nodes: &'a mut usize,
    budget_exceeded: &'a mut bool,
}

impl UniqueJson<'_> {
    fn enter<E: serde::de::Error>(&mut self) -> Result<(), E> {
        *self.nodes += 1;
        if self.depth > MAX_JSON_DEPTH || *self.nodes > MAX_JSON_NODES {
            *self.budget_exceeded = true;
            return Err(E::custom("json budget exceeded"));
        }
        Ok(())
    }
}

impl<'de> DeserializeSeed<'de> for UniqueJson<'_> {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(
        mut self,
        deserializer: D,
    ) -> Result<Value, D::Error> {
        self.enter()?;
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for UniqueJson<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a bounded JSON value without duplicate object keys")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::from(v))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(Value::from(v))
    }

    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Value, E> {
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("non-finite number"))
    }

    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }

    fn visit_string<E>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(elem) = seq.next_element_seed(UniqueJson {
            depth: self.depth + 1,
            nodes: self.nodes,
            budget_exceeded: self.budget_exceeded,
        })? {
            items.push(elem);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut entries = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if entries.contains_key(&key) {
                return Err(serde::de::Error::custom("duplicate object key"));
            }
            let val = map.next_value_seed(UniqueJson {
                depth: self.depth + 1,
                nodes: self.nodes,
                budget_exceeded: self.budget_exceeded,
            })?;
            entries.insert(key, val);
        }
        Ok(Value::Object(entries))
    }
}

pub(super) fn parse_unique_json(text: &str) -> ParsedJson {
    let mut de = serde_json::Deserializer::from_str(text);
    let mut nodes = 0;
    let mut budget_exceeded = false;
    match (UniqueJson {
        depth: 0,
        nodes: &mut nodes,
        budget_exceeded: &mut budget_exceeded,
    })
    .deserialize(&mut de)
    {
        Ok(value) => {
            if de.end().is_ok() {
                ParsedJson::Ok(value)
            } else {
                ParsedJson::Malformed
            }
        }
        Err(_) if budget_exceeded => ParsedJson::BudgetExceeded,
        Err(_) => ParsedJson::Malformed,
    }
}
