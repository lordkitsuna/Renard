//! Shared serde helpers for the API types.

use serde::Deserialize;

/// Deserializes a `null` as the type's `Default` value, so list fields
/// accept `null` in addition to real lists. Combine with
/// `#[serde(default)]` on the field to also accept a missing key.
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    let value = Option::<T>::deserialize(deserializer)?;
    Ok(value.unwrap_or_default())
}
