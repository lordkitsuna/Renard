//! Raw query string parsing, keeping the percent encoding of the values.

/// Splits a raw query string into ordered pairs, keeping the percent
/// encoding of the values.
pub(crate) fn query_pairs(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (key.to_string(), value.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::query_pairs;

    fn pair(key: &str, value: &str) -> (String, String) {
        (key.to_string(), value.to_string())
    }

    #[test]
    fn keeps_order_and_percent_encoding() {
        let pairs = query_pairs("a=1&b=%3A%3A&c=2");
        assert_eq!(
            pairs,
            vec![pair("a", "1"), pair("b", "%3A%3A"), pair("c", "2")]
        );
    }

    #[test]
    fn valueless_pairs_get_an_empty_value() {
        let pairs = query_pairs("a&b=");
        assert_eq!(pairs, vec![pair("a", ""), pair("b", "")]);
    }
}
