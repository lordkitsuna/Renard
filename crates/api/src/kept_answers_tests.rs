use super::*;

const VIDEO: &str = "dQw4w9WgXcQ";
/// "Now" in epoch seconds for these tests.
const NOW_SECS: u64 = 1_800_000_000;

/// A signed-in SABR answer whose SABR URL dies `expire` (epoch seconds).
fn answer(title: &str, expire: u64) -> Streams {
    Streams {
        title: Some(title.to_owned()),
        server_abr_streaming_url: Some(format!(
            "https://rr1---sn.googlevideo.com/videoplayback?expire={expire}&sabr=1"
        )),
        ..Streams::default()
    }
}

/// An answer that lives six hours, as YouTube's do.
fn fresh(title: &str) -> Streams {
    answer(title, NOW_SECS + 6 * 60 * 60)
}

fn user(n: usize) -> Uuid {
    Uuid::from_u128(u128::try_from(n).expect("a small number") + 1)
}

fn title(streams: Option<Streams>) -> Option<String> {
    streams.and_then(|streams| streams.title)
}

#[test]
fn a_resume_after_a_long_pause_gets_the_same_answer_again() {
    let kept = KeptAnswers::default();
    let now = Instant::now();
    kept.keep(user(1), VIDEO, fresh("theirs"), now, NOW_SECS);
    let pause = Duration::from_secs(34 * 60);
    for _ in 0..2 {
        assert_eq!(
            title(kept.get(user(1), VIDEO, now + pause, NOW_SECS + pause.as_secs())).as_deref(),
            Some("theirs"),
            "the answer is reused, and stays for the next reload"
        );
    }
}

#[test]
fn another_viewer_or_video_never_gets_the_answer() {
    let kept = KeptAnswers::default();
    let now = Instant::now();
    kept.keep(user(1), VIDEO, fresh("theirs"), now, NOW_SECS);
    assert!(
        kept.get(user(2), VIDEO, now, NOW_SECS).is_none(),
        "another viewer"
    );
    assert!(
        kept.get(user(1), "jNQXAC9IVRw", now, NOW_SECS).is_none(),
        "another video"
    );
}

#[test]
fn an_answer_is_not_reused_past_its_maximum_age() {
    let kept = KeptAnswers::default();
    let now = Instant::now();
    kept.keep(user(1), VIDEO, fresh("theirs"), now, NOW_SECS);
    let just_under = MAX_AGE - Duration::from_secs(1);
    assert!(
        kept.get(
            user(1),
            VIDEO,
            now + just_under,
            NOW_SECS + just_under.as_secs()
        )
        .is_some(),
        "just under the maximum age it is"
    );
    assert!(
        kept.get(user(1), VIDEO, now + MAX_AGE, NOW_SECS + MAX_AGE.as_secs())
            .is_none(),
        "{MAX_AGE:?} old it is not"
    );
    assert_eq!(kept.len(), 0, "the stale answer was dropped");
}

#[test]
fn an_answer_whose_links_are_about_to_die_is_not_reused() {
    let kept = KeptAnswers::default();
    let now = Instant::now();
    kept.keep(
        user(1),
        VIDEO,
        answer("dying", NOW_SECS + LINK_MARGIN_SECS),
        now,
        NOW_SECS,
    );
    assert!(
        kept.get(user(1), VIDEO, now, NOW_SECS).is_none(),
        "links that die within the margin"
    );
    kept.keep(
        user(1),
        VIDEO,
        answer("alive", NOW_SECS + LINK_MARGIN_SECS + 1),
        now,
        NOW_SECS,
    );
    assert!(
        kept.get(user(1), VIDEO, now, NOW_SECS).is_some(),
        "links that outlive it"
    );
}

#[test]
fn the_earliest_link_decides() {
    let mut streams = fresh("mixed");
    streams.audio_streams.push(model::streams::PipedStream {
        url: Some(format!(
            "https://rr1---sn.googlevideo.com/videoplayback?itag=251&expire={}",
            NOW_SECS + 60
        )),
        ..model::streams::PipedStream::default()
    });
    let kept = KeptAnswers::default();
    let now = Instant::now();
    kept.keep(user(1), VIDEO, streams, now, NOW_SECS);
    assert!(
        kept.get(user(1), VIDEO, now, NOW_SECS).is_none(),
        "one link dying in a minute rules the answer out"
    );
}

#[test]
fn an_answer_without_expiring_links_is_not_reused() {
    let kept = KeptAnswers::default();
    let now = Instant::now();
    let streams = Streams {
        title: Some("no links".to_owned()),
        ..Streams::default()
    };
    kept.keep(user(1), VIDEO, streams, now, NOW_SECS);
    assert!(kept.get(user(1), VIDEO, now, NOW_SECS).is_none());
}

#[test]
fn a_newer_answer_replaces_the_older_one() {
    let kept = KeptAnswers::default();
    let now = Instant::now();
    kept.keep(user(1), VIDEO, fresh("old"), now, NOW_SECS);
    kept.keep(
        user(1),
        VIDEO,
        fresh("new"),
        now + Duration::from_secs(1),
        NOW_SECS,
    );
    assert_eq!(
        title(kept.get(user(1), VIDEO, now, NOW_SECS)).as_deref(),
        Some("new")
    );
}

#[test]
fn the_map_stays_bounded_and_drops_the_oldest() {
    let kept = KeptAnswers::default();
    let now = Instant::now();
    for n in 0..=MAX_ENTRIES {
        let at = now + Duration::from_millis(u64::try_from(n).expect("a small count"));
        kept.keep(user(n), VIDEO, fresh("any"), at, NOW_SECS);
    }
    assert_eq!(kept.len(), MAX_ENTRIES, "never more than the cap");
    assert!(
        kept.get(user(0), VIDEO, now, NOW_SECS).is_none(),
        "the oldest answer went first"
    );
    assert!(
        kept.get(user(MAX_ENTRIES), VIDEO, now, NOW_SECS).is_some(),
        "the newest stays"
    );
}

#[test]
fn drop_and_forget_remove_only_what_they_name() {
    let kept = KeptAnswers::default();
    let now = Instant::now();
    kept.keep(user(1), VIDEO, fresh("a"), now, NOW_SECS);
    kept.keep(user(1), "jNQXAC9IVRw", fresh("b"), now, NOW_SECS);
    kept.keep(user(2), VIDEO, fresh("c"), now, NOW_SECS);
    kept.drop_answer(user(1), VIDEO);
    assert!(kept.get(user(1), VIDEO, now, NOW_SECS).is_none(), "dropped");
    assert!(
        kept.get(user(1), "jNQXAC9IVRw", now, NOW_SECS).is_some(),
        "their other video stays"
    );
    kept.forget(user(1));
    assert!(
        kept.get(user(1), "jNQXAC9IVRw", now, NOW_SECS).is_none(),
        "forgotten"
    );
    assert!(kept.get(user(2), VIDEO, now, NOW_SECS).is_some(), "kept");
}
