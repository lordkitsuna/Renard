//! Unit tests for the subscription import/export formats (no network).

use crate::subscriptions::is_valid_channel_id;

use super::*;

/// A distinct, always-valid channel id for index `n`.
fn id(n: u32) -> String {
    format!("UC{}{:021}", 'a', n)
}

fn named(n: u32, name: &str) -> ExportChannel {
    ExportChannel {
        channel_id: id(n),
        name: name.to_string(),
    }
}

#[test]
fn channel_id_rule_accepts_24_char_uc_ids_only() {
    assert!(is_valid_channel_id(&id(1)), "a 24-char UC id is valid");
    assert!(
        is_valid_channel_id(&format!("UC_-{}", "0".repeat(20))),
        "underscores and dashes"
    );
    assert!(
        !is_valid_channel_id(&format!("AB{}", "0".repeat(22))),
        "wrong prefix"
    );
    assert!(
        !is_valid_channel_id(&format!("Uc{}", "0".repeat(22))),
        "UC must be uppercase"
    );
    assert!(
        !is_valid_channel_id(&format!("UC{}", "0".repeat(21))),
        "23 chars"
    );
    assert!(
        !is_valid_channel_id(&format!("UC{}", "0".repeat(23))),
        "25 chars"
    );
    assert!(
        !is_valid_channel_id(&format!("UC{}.{}", "0".repeat(20), 'x')),
        "a dot is not allowed"
    );
    assert!(!is_valid_channel_id(""), "an empty id is rejected");
}

#[test]
fn channel_id_from_url_accepts_channel_urls_and_rejects_handles() {
    let bare = id(7);
    assert_eq!(channel_id_from_url(&bare).as_deref(), Some(bare.as_str()));
    assert_eq!(
        channel_id_from_url(&format!("https://www.youtube.com/channel/{bare}")).as_deref(),
        Some(bare.as_str())
    );
    assert_eq!(
        channel_id_from_url(&format!(
            "https://m.youtube.com/channel/{bare}/videos?view=0#latest"
        ))
        .as_deref(),
        Some(bare.as_str())
    );
    assert_eq!(
        channel_id_from_url(&format!("https://www.youtube.com/channel/{bare}?hl=en")).as_deref(),
        Some(bare.as_str())
    );
    assert_eq!(
        channel_id_from_url("@some_handle"),
        None,
        "handles are rejected"
    );
    assert_eq!(
        channel_id_from_url("https://www.youtube.com/user/bare"),
        None
    );
    assert_eq!(
        channel_id_from_url(&format!("https://www.youtube.com/channel/{bare}/live")).as_deref(),
        Some(bare.as_str()),
        "an optional trailing path is accepted"
    );
    assert_eq!(
        channel_id_from_url("UC0123"),
        None,
        "a short id is rejected"
    );
}

#[test]
fn parse_plain_id_array_strings_and_objects() {
    let body = format!(
        r#"[ "{}", "https://www.youtube.com/channel/{}", {{"url":"https://www.youtube.com/channel/{}"}}, {{"id":"{}"}} ]"#,
        id(1),
        id(2),
        id(3),
        id(4)
    );
    let parsed = parse_subscription_import(&body).expect("a plain id array parses");
    assert_eq!(parsed.format, ImportFormat::PlainIds);
    assert_eq!(
        parsed
            .channels
            .iter()
            .map(|c| c.channel_id.clone())
            .collect::<Vec<_>>(),
        vec![id(1), id(2), id(3), id(4)]
    );
    assert!(parsed.channels.iter().all(|c| c.name.is_none()));
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn parse_piped_export_shape() {
    let body = format!(
        r#"{{"format":"Piped","version":1,"subscriptions":[{{"service_id":0,"url":"https://www.youtube.com/channel/{}","name":"One"}},{{"service_id":0,"url":"https://www.youtube.com/channel/{}","name":"Two"}}]}}"#,
        id(1),
        id(2)
    );
    let parsed = parse_subscription_import(&body).expect("a Piped export parses");
    assert_eq!(parsed.format, ImportFormat::PipedOrNewPipe);
    assert_eq!(
        parsed.channels,
        vec![
            ImportedChannel {
                channel_id: id(1),
                name: Some("One".to_string())
            },
            ImportedChannel {
                channel_id: id(2),
                name: Some("Two".to_string())
            },
        ]
    );
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn parse_newpipe_export_shape() {
    let body = format!(
        r#"{{"app_version":"0.0.0","app_version_int":0,"subscriptions":[{{"service_id":0,"url":"https://www.youtube.com/channel/{nine}","name":"One"}}]}}"#,
        nine = id(9)
    );
    let parsed = parse_subscription_import(&body).expect("a NewPipe export parses");
    assert_eq!(parsed.format, ImportFormat::PipedOrNewPipe);
    assert_eq!(parsed.channels.len(), 1);
    assert_eq!(parsed.channels[0].channel_id, id(9));
    assert_eq!(parsed.channels[0].name.as_deref(), Some("One"));
}

#[test]
fn parse_freetube_json_subscriptions() {
    let body = format!(
        r#"{{"subscriptions":[{{"id":"{}","name":"One"}},{{"id":"{}"}}]}}"#,
        id(1),
        id(2)
    );
    let parsed = parse_subscription_import(&body).expect("a FreeTube JSON export parses");
    assert_eq!(parsed.format, ImportFormat::FreeTubeJson);
    assert_eq!(parsed.channels.len(), 2);
    assert_eq!(parsed.channels[0].name.as_deref(), Some("One"));
    assert_eq!(parsed.channels[1].name, None);
}

#[test]
fn parse_freetube_db_lines_skips_bad_lines() {
    let body = format!(
        r#"{{"id":"{}","name":"One","thumbnail":"","_id":"{}"}}
not a json line
{{"name":"no id"}}
{{"id":"{}","name":"Two"}}"#,
        id(1),
        id(1),
        id(2)
    );
    let parsed = parse_subscription_import(&body).expect("a FreeTube .db file parses");
    assert_eq!(parsed.format, ImportFormat::FreeTubeDb);
    assert_eq!(
        parsed
            .channels
            .iter()
            .map(|c| c.channel_id.clone())
            .collect::<Vec<_>>(),
        vec![id(1), id(2)]
    );
    assert_eq!(
        parsed.skipped, 2,
        "the non-object line and the object without a valid id are skipped"
    );
}

#[test]
fn parse_takeout_csv_with_quotes_and_crlf() {
    let body = format!(
        "Channel Id,Channel Url,Channel Title\r\n{0},https://www.youtube.com/channel/{0},\"A, \"\"B\"\" Channel\"\r\n\r\n{1},,Second\r\n",
        id(1),
        id(2)
    );
    let parsed = parse_subscription_import(&body).expect("a Takeout CSV parses");
    assert_eq!(parsed.format, ImportFormat::TakeoutCsv);
    assert_eq!(
        parsed.channels,
        vec![
            ImportedChannel {
                channel_id: id(1),
                name: Some("A, \"B\" Channel".to_string())
            },
            ImportedChannel {
                channel_id: id(2),
                name: Some("Second".to_string())
            },
        ]
    );
    assert_eq!(parsed.skipped, 0, "blank lines are skipped, not counted");
}

#[test]
fn parse_takeout_csv_falls_back_to_channel_url_column() {
    let body = format!(
        "Channel Id,Channel Url,Channel Title\n,https://www.youtube.com/channel/{five},FromUrl\n",
        five = id(5)
    );
    let parsed = parse_subscription_import(&body).expect("a Takeout CSV parses");
    assert_eq!(parsed.channels.len(), 1);
    assert_eq!(parsed.channels[0].channel_id, id(5));
    assert_eq!(parsed.channels[0].name.as_deref(), Some("FromUrl"));
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn parse_skips_invalid_ids_and_counts_them() {
    let short = format!("UC{}", "0".repeat(21));
    let body = format!(
        r#"[ "@handle", "not-a-id", {{"url":"https://www.youtube.com/user/x"}}, {{"id":"{}"}} ]"#,
        short
    );
    let parsed = parse_subscription_import(&body).expect("an array parses");
    assert!(parsed.channels.is_empty(), "no valid ids");
    assert_eq!(parsed.skipped, 4, "every invalid entry is counted");

    let mixed = format!(r#"[ "@nope", "{one}" ]"#, one = id(1));
    let parsed = parse_subscription_import(&mixed).expect("an array parses");
    assert_eq!(parsed.channels.len(), 1);
    assert_eq!(parsed.skipped, 1);
}

#[test]
fn parse_duplicates_keep_first_and_are_not_skipped() {
    let body = format!(
        r#"[{{"id":"{}","name":"First"}}, {{"id":"{}","name":"Second"}}, "{}"]"#,
        id(3),
        id(3),
        id(3)
    );
    let parsed = parse_subscription_import(&body).expect("an array parses");
    assert_eq!(
        parsed.channels,
        vec![ImportedChannel {
            channel_id: id(3),
            name: Some("First".to_string())
        }]
    );
    assert_eq!(parsed.skipped, 0, "duplicates are not counted as skipped");
}

#[test]
fn parse_caps_channels_at_max() {
    let extra = 3;
    let count = MAX_IMPORT_CHANNELS + extra;
    let items: Vec<String> = (0..count)
        .map(|n| format!("\"{}\"", id(n as u32)))
        .collect();
    let parsed =
        parse_subscription_import(&format!("[{}]", items.join(", "))).expect("an array parses");
    assert_eq!(parsed.channels.len(), MAX_IMPORT_CHANNELS);
    assert_eq!(parsed.skipped, extra);
    assert_eq!(parsed.channels[0].channel_id, id(0));
}

#[test]
fn parse_truncates_long_names() {
    let long = "x".repeat(MAX_NAME_CHARS + 50);
    let body = format!(
        r#"[{{"url":"https://www.youtube.com/channel/{four}","name":"   "}}]"#,
        four = id(4)
    );
    let parsed = parse_subscription_import(&body).expect("an array parses");
    assert_eq!(
        parsed.channels[0].name, None,
        "a whitespace name trims to None"
    );

    let body = format!(
        r#"[{{"url":"https://www.youtube.com/channel/{}","name":"{long}"}}]"#,
        id(4)
    );
    let parsed = parse_subscription_import(&body).expect("an array parses");
    let expected = "x".repeat(MAX_NAME_CHARS);
    assert_eq!(parsed.channels[0].name.as_deref(), Some(expected.as_str()));
}

#[test]
fn parse_empty_toolarge_unrecognized_malformed_errors() {
    assert_eq!(parse_subscription_import(""), Err(FormatError::Empty));
    assert_eq!(
        parse_subscription_import("  \n\t "),
        Err(FormatError::Empty)
    );
    let too_large = "x".repeat(MAX_IMPORT_BYTES + 1);
    assert_eq!(
        parse_subscription_import(&too_large),
        Err(FormatError::TooLarge)
    );
    assert_eq!(
        parse_subscription_import("just some prose about channels"),
        Err(FormatError::Unrecognized)
    );
    assert_eq!(
        parse_subscription_import("[1,2"),
        Err(FormatError::Malformed)
    );
}

#[test]
fn parse_strips_utf8_bom() {
    let bom: char = '\u{feff}';
    let one = id(1);
    let body = format!("{bom}[\"{one}\"]");
    let parsed = parse_subscription_import(&body).expect("a BOM-prefixed id parses");
    assert_eq!(parsed.format, ImportFormat::PlainIds);
    assert_eq!(parsed.channels.len(), 1);
    assert_eq!(parsed.channels[0].channel_id, id(1));
}

#[test]
fn export_piped_round_trip() {
    let list = vec![named(1, "Alpha"), named(2, "Beta")];
    let exported = export_piped(&list);
    let parsed = parse_subscription_import(&exported).expect("a Piped export reparses");
    assert_eq!(parsed.format, ImportFormat::PipedOrNewPipe);
    assert_eq!(
        parsed
            .channels
            .iter()
            .map(|c| (c.channel_id.clone(), c.name.clone()))
            .collect::<Vec<_>>(),
        list.iter()
            .map(|c| (c.channel_id.clone(), Some(c.name.clone())))
            .collect::<Vec<_>>()
    );
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn export_newpipe_round_trip() {
    let list = vec![named(11, "Gamma")];
    let parsed =
        parse_subscription_import(&export_newpipe(&list)).expect("a NewPipe export reparses");
    assert_eq!(parsed.format, ImportFormat::PipedOrNewPipe);
    assert_eq!(parsed.channels.len(), 1);
    assert_eq!(parsed.channels[0].channel_id, id(11));
    assert_eq!(parsed.channels[0].name.as_deref(), Some("Gamma"));
}

#[test]
fn export_freetube_round_trip() {
    let list = vec![named(21, "Delta"), named(22, "Epsilon")];
    let parsed =
        parse_subscription_import(&export_freetube(&list)).expect("a FreeTube export reparses");
    assert_eq!(parsed.format, ImportFormat::FreeTubeDb);
    assert_eq!(
        parsed
            .channels
            .iter()
            .map(|c| (c.channel_id.clone(), c.name.clone()))
            .collect::<Vec<_>>(),
        list.iter()
            .map(|c| (c.channel_id.clone(), Some(c.name.clone())))
            .collect::<Vec<_>>()
    );
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn export_takeout_round_trip_with_comma_quote_and_unicode_names() {
    let list = vec![
        named(31, "Comma, in name"),
        named(32, "Quote \" inside"),
        named(33, "Müller, \"naïve\" ünïcödé"),
    ];
    let exported = export_takeout_csv(&list);
    let parsed = parse_subscription_import(&exported).expect("a Takeout CSV reparses");
    assert_eq!(parsed.format, ImportFormat::TakeoutCsv);
    assert_eq!(
        parsed
            .channels
            .iter()
            .map(|c| (c.channel_id.clone(), c.name.clone()))
            .collect::<Vec<_>>(),
        list.iter()
            .map(|c| (c.channel_id.clone(), Some(c.name.clone())))
            .collect::<Vec<_>>()
    );
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn csv_export_defuses_formula_names() {
    let list = vec![
        named(41, "=SUM(A1)"),
        named(42, "+value"),
        named(43, "plain"),
    ];
    let exported = export_takeout_csv(&list);
    let lines: Vec<&str> = exported.lines().collect();
    assert_eq!(
        lines[1],
        format!(
            "{},https://www.youtube.com/channel/{},\"'=SUM(A1)\"",
            id(41),
            id(41)
        ),
        "a formula name is defused with a leading ' and quoted"
    );
    assert_eq!(
        lines[2],
        format!(
            "{},https://www.youtube.com/channel/{},\"'+value\"",
            id(42),
            id(42)
        )
    );
    assert_eq!(
        lines[3],
        format!(
            "{},https://www.youtube.com/channel/{},plain",
            id(43),
            id(43)
        ),
        "a plain name stays unquoted"
    );
}

#[test]
fn csv_export_quotes_carriage_return() {
    let exported = export_takeout_csv(&[named(44, "first\rsecond")]);
    let field = exported
        .lines()
        .nth(1)
        .expect("a data line")
        .split(',')
        .nth(2)
        .unwrap();
    assert_eq!(
        field, "\"first\rsecond\"",
        "a CR in the name forces quoting without needing a comma"
    );
}

#[test]
fn csv_export_import_round_trip_keeps_ids() {
    let list = vec![
        named(45, "plain"),
        named(46, "Comma, and \"quote\""),
        named(47, "=SUM(A1)"),
        named(48, "line one\nline two"),
    ];
    let exported = export_takeout_csv(&list);
    let parsed = parse_subscription_import(&exported).expect("the export reparses");
    assert_eq!(parsed.format, ImportFormat::TakeoutCsv);
    assert_eq!(
        parsed
            .channels
            .iter()
            .map(|c| c.channel_id.clone())
            .collect::<Vec<_>>(),
        list.iter()
            .map(|c| c.channel_id.clone())
            .collect::<Vec<_>>(),
        "every channel id survives the round trip"
    );
    assert_eq!(
        parsed.skipped, 0,
        "no line of the export looks like an extra channel"
    );
}

#[test]
fn takeout_import_handles_quoted_multiline_title() {
    let body = format!(
        "Channel Id,Channel Url,Channel Title\n{a},,Plain\n{b},,\"multi\n{fake},https://www.youtube.com/channel/{fake},X\"\n{c},,Last\n",
        a = id(1),
        b = id(2),
        c = id(3),
        fake = id(4)
    );
    let parsed = parse_subscription_import(&body).expect("a Takeout CSV parses");
    assert_eq!(parsed.format, ImportFormat::TakeoutCsv);
    assert_eq!(
        parsed.channels.len(),
        3,
        "the second line stays inside the quoted title"
    );
    assert!(
        !parsed.channels.iter().any(|c| c.channel_id == id(4)),
        "the id inside a quoted title is not imported as a channel"
    );
    assert_eq!(
        parsed
            .channels
            .iter()
            .map(|c| c.channel_id.clone())
            .collect::<Vec<_>>(),
        vec![id(1), id(2), id(3)]
    );
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn takeout_import_handles_escaped_quotes() {
    let body = format!(
        "Channel Id,Channel Url,Channel Title\n{one},,\"Say \"\"hi\"\" and go\"\n",
        one = id(7)
    );
    let parsed = parse_subscription_import(&body).expect("a Takeout CSV parses");
    assert_eq!(parsed.channels.len(), 1);
    assert_eq!(
        parsed.channels[0].name.as_deref(),
        Some("Say \"hi\" and go"),
        "a doubled quote inside a quoted field is a literal quote"
    );
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn takeout_import_unterminated_quote_does_not_panic() {
    let body = format!(
        "Channel Id,Channel Url,Channel Title\n{one},,\"never closed\n",
        one = id(8)
    );
    let parsed = parse_subscription_import(&body).expect("the body parses");
    assert_eq!(parsed.channels.len(), 1);
    assert_eq!(parsed.channels[0].channel_id, id(8));
    assert_eq!(
        parsed.channels[0].name.as_deref(),
        Some("never closed"),
        "an unterminated quote runs to the end of the body"
    );
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn export_of_empty_list_is_valid_and_reparses_to_zero_channels() {
    let empty: Vec<ExportChannel> = Vec::new();
    for exported in [
        export_piped(&empty),
        export_newpipe(&empty),
        export_takeout_csv(&empty),
    ] {
        let parsed = parse_subscription_import(&exported).expect("an empty export reparses");
        assert!(parsed.channels.is_empty());
        assert_eq!(parsed.skipped, 0);
    }
    // A FreeTube `.db` of zero channels is the empty string, which parses
    // as Empty by design; the export itself is the empty file.
    assert_eq!(export_freetube(&empty), "");
}
