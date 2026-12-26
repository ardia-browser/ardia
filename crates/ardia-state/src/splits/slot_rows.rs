use super::{SplitSlot, slots_from_disk};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<SplitSlot>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    slots_from_disk(Some(&value))
        .ok_or_else(|| D::Error::custom("split slots are panes or two-pane stacks"))
}

pub(super) fn serialize<S: Serializer>(
    slots: &[SplitSlot],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    Value::Array(slots.iter().map(SplitSlot::to_value).collect()).serialize(serializer)
}
