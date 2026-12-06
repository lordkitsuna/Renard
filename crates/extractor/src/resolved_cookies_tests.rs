use super::*;

#[test]
fn a_resolution_is_reused_until_it_expires() {
    let cache = ResolvedCookies::new();
    let start = Instant::now();
    cache.put("SAPISID=a", 1, start);
    assert_eq!(
        cache.get("SAPISID=a", start + Duration::from_secs(60)),
        Some(1)
    );
    assert_eq!(
        cache.get("SAPISID=a", start + RESOLVED_TTL),
        None,
        "expired"
    );
}

#[test]
fn only_the_exact_cookie_matches() {
    let cache = ResolvedCookies::new();
    let now = Instant::now();
    cache.put("SAPISID=a", 1, now);
    assert_eq!(cache.get("SAPISID=a ", now), None);
    assert_eq!(cache.get("SAPISID=b", now), None);
}

#[test]
fn the_cache_is_bounded() {
    let cache = ResolvedCookies::new();
    let start = Instant::now();
    for index in 0..=MAX_RESOLVED {
        let at = start + Duration::from_millis(u64::try_from(index).expect("small"));
        cache.put(&format!("c{index}"), index, at);
    }
    let later = start + Duration::from_secs(1);
    assert_eq!(cache.get("c0", later), None, "the oldest went first");
    assert_eq!(
        cache.get(&format!("c{MAX_RESOLVED}"), later),
        Some(MAX_RESOLVED)
    );
    assert_eq!(
        cache.entries.lock().expect("not poisoned").len(),
        MAX_RESOLVED
    );
}
