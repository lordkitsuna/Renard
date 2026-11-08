//! Tests for `dislikes_from_rating`.

use crate::ryd::dislikes_from_rating;

#[test]
fn rating_four_gives_one_third_of_likes() {
    assert_eq!(
        dislikes_from_rating(1000, 4.0),
        Some(333),
        "1000 * (1 / 3) = 333.33 rounds to 333"
    );
}

#[test]
fn rating_four_point_five_gives_143() {
    assert_eq!(
        dislikes_from_rating(1000, 4.5),
        Some(143),
        "1000 * (0.5 / 3.5) = 142.857 rounds to 143"
    );
}

#[test]
fn rating_five_gives_zero_dislikes() {
    assert_eq!(
        dislikes_from_rating(1000, 5.0),
        Some(0),
        "a perfect rating means zero estimated dislikes"
    );
}

#[test]
fn rating_at_or_below_one_is_outside_the_range() {
    assert_eq!(dislikes_from_rating(1000, 1.0), None, "1.0 is not > 1");
    assert_eq!(dislikes_from_rating(1000, 0.9), None, "0.9 is not > 1");
    assert_eq!(
        dislikes_from_rating(1000, -1.0),
        None,
        "-1 is the no-rating sentinel"
    );
}

#[test]
fn rating_above_five_is_outside_the_range() {
    assert_eq!(
        dislikes_from_rating(1000, 5.2),
        None,
        "a rating above 5 cannot come from the API"
    );
}

#[test]
fn negative_likes_are_ignored() {
    assert_eq!(
        dislikes_from_rating(-1, 4.0),
        None,
        "-1 likes means the extractor had no count"
    );
}
