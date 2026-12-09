//! Shared serde helpers for the API types.

use std::cell::Cell;

use serde::Deserialize;

thread_local! {
    /// Whether the current thread is writing the internal cache form.
    static CACHE_FORM: Cell<bool> = const { Cell::new(false) };
}

/// Runs `serialize` with the internal cache form on: fields marked
/// `skip_serializing_if = "crate::serde_support::outside_cache_form"` are
/// written (and read back through `#[serde(default)]`), so the persistent
/// metadata cache keeps display-only fields the Piped JSON must not carry.
/// Everywhere else (every API response) those fields are skipped, keeping
/// the Piped JSON byte-identical. Signed or secret values stay
/// `#[serde(skip)]` and are never written in either form.
pub fn in_cache_form<T>(serialize: impl FnOnce() -> T) -> T {
    /// Restores the previous state even if `serialize` panics.
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            CACHE_FORM.with(|form| form.set(self.0));
        }
    }
    let _restore = Restore(CACHE_FORM.with(|form| form.replace(true)));
    serialize()
}

/// `skip_serializing_if` for internal fields: true (skip) outside
/// [`in_cache_form`], and for a default value inside it (a missing key reads
/// back as the default, so cache rows stay as small as before).
pub(crate) fn outside_cache_form<T: Default + PartialEq>(value: &T) -> bool {
    !CACHE_FORM.with(Cell::get) || *value == T::default()
}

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
