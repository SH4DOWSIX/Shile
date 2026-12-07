//! Forgiving reading for Shile's own files: one unusable value falls back to its default on its
//! own, without losing anything else in the file.
//!
//! Use with `#[serde(deserialize_with = "...")]` on a field of a `#[serde(default)]` struct.

use serde::{Deserialize, Deserializer};

/// Reads one value, falling back to its default if the stored value is the wrong type or an
/// unknown name (say, an accent from a newer version). Only that one value is reset.
pub fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).unwrap_or_else(|e| {
        log::warn!("a stored value was unusable and was reset to its default: {e}");
        T::default()
    }))
}

/// Reads a list, keeping the items that can be read and dropping the others. Anything that isn't
/// a list gives an empty one.
pub fn lenient_list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    let serde_json::Value::Array(items) = value else {
        log::warn!("a stored list wasn't a list and was reset");
        return Ok(Vec::new());
    };
    Ok(items
        .into_iter()
        .filter_map(|item| match T::deserialize(item) {
            Ok(item) => Some(item),
            Err(e) => {
                log::warn!("dropped an unusable item from a stored list: {e}");
                None
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    struct Sample {
        #[serde(deserialize_with = "super::lenient")]
        count: u32,
        #[serde(deserialize_with = "super::lenient_list")]
        names: Vec<String>,
    }

    fn read(json: &str) -> Sample {
        serde_json::from_str(json).unwrap_or_default()
    }

    #[test]
    fn a_bad_value_takes_its_default() {
        let sample = read(r#"{"count":"lots","names":["a"]}"#);
        assert_eq!(sample.count, 0);
        assert_eq!(sample.names, ["a"]);
    }

    #[test]
    fn a_list_keeps_its_good_items() {
        assert_eq!(read(r#"{"names":["a",3,"b",null]}"#).names, ["a", "b"]);
        assert!(read(r#"{"names":"a","count":2}"#).names.is_empty());
        assert_eq!(read(r#"{"names":"a","count":2}"#).count, 2);
    }
}
