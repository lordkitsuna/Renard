//! Unit tests of the watch page's playlist queue.

use crate::playlist_queue::{PlaylistQueue, QueueEntry, queue_panel};

fn entry(id: &str) -> QueueEntry {
    QueueEntry {
        id: id.to_string(),
        title: format!("Title {id}"),
        thumbnail: None,
        duration: Some(95),
    }
}

fn queue() -> PlaylistQueue {
    PlaylistQueue {
        list: "PL6B3937A5D230E335".to_string(),
        name: "Blender Open Movies".to_string(),
        entries: vec![
            entry("aaaaaaaaaaa"),
            entry("bbbbbbbbbbb"),
            entry("ccccccccccc"),
        ],
    }
}

#[test]
fn positions_and_links_of_the_queue() {
    let queue = queue();
    assert_eq!(queue.position("bbbbbbbbbbb"), Some(1), "the middle entry");
    assert_eq!(
        queue.position("zzzzzzzzzzz"),
        None,
        "a stranger is not in it"
    );
    assert_eq!(
        queue.watch_url(&entry("ccccccccccc")),
        "/ui/watch?v=ccccccccccc&list=PL6B3937A5D230E335",
        "queue links keep the list"
    );
}

#[test]
fn the_panel_names_the_playlist_and_marks_the_current_video() {
    let html = queue_panel(&queue(), "bbbbbbbbbbb").into_string();
    assert!(html.contains("Blender Open Movies"), "the name: {html}");
    assert!(
        html.contains(r#"href="/ui/playlist/PL6B3937A5D230E335""#),
        "the name links the playlist page: {html}"
    );
    assert!(html.contains("2 / 3"), "the position: {html}");
    assert_eq!(
        html.matches("queue-current").count(),
        1,
        "exactly one current entry: {html}"
    );
    assert!(
        html.contains(r#"aria-current="true""#),
        "the current entry is marked for assistive tech: {html}"
    );
    assert!(html.contains("1:35"), "entry lengths: {html}");
}

#[test]
fn a_video_outside_the_queue_shows_the_count_instead() {
    let html = queue_panel(&queue(), "zzzzzzzzzzz").into_string();
    assert!(html.contains("3 videos"), "the count: {html}");
    assert!(!html.contains("queue-current"), "nothing marked: {html}");
}
