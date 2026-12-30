//! Subscription import and export in the common third-party formats: a plain
//! id list, Piped/NewPipe JSON, FreeTube (`.db` lines and JSON) and the
//! Google Takeout `subscriptions.csv`. Pure functions only; the routes are in
//! `subscriptions_io`. All failures are values: the input is untrusted and
//! size-capped.

use std::collections::HashSet;

use serde_json::Value;

use crate::subscriptions::is_valid_channel_id;

/// Reject an import body above this many bytes (about 2 MB of text).
pub const MAX_IMPORT_BYTES: usize = 2_000_000;
/// Cap the number of imported channels so one import cannot grow the table
/// without bound; the rest are counted as skipped.
pub const MAX_IMPORT_CHANNELS: usize = 5000;
/// Long channel names are cut to this many characters.
pub const MAX_NAME_CHARS: usize = 200;

/// One imported channel; the name is `None` when the format carries none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedChannel {
    pub channel_id: String,
    pub name: Option<String>,
}

/// One channel to export, already carrying a display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportChannel {
    pub channel_id: String,
    pub name: String,
}

/// The detected import format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    /// A JSON array of bare ids or urls.
    PlainIds,
    /// A Piped or NewPipe subscription export (`subscriptions` with `url`).
    PipedOrNewPipe,
    /// A FreeTube `.db` export: one JSON object per line with an `id`.
    FreeTubeDb,
    /// A FreeTube JSON export: `subscriptions` with `id`.
    FreeTubeJson,
    /// The Google Takeout `subscriptions.csv`.
    TakeoutCsv,
}

/// A rejected import body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatError {
    /// No content after stripping a BOM and whitespace.
    Empty,
    /// The body is longer than `MAX_IMPORT_BYTES`.
    TooLarge,
    /// The body is not any supported format.
    Unrecognized,
    /// The body looks like JSON but does not parse.
    Malformed,
}

/// The parsed import: the detected format, the valid channels in order
/// (duplicates keep the first occurrence) and the count of skipped entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedImport {
    pub format: ImportFormat,
    pub channels: Vec<ImportedChannel>,
    pub skipped: usize,
}

/// A bare id, or a url or text containing `/channel/<id>`, is accepted;
/// `@handle`, `/user/...` and `/c/...` are rejected.
pub fn channel_id_from_url(text: &str) -> Option<String> {
    let text = text.trim();
    if is_valid_channel_id(text) {
        return Some(text.to_string());
    }
    let after = text.find("/channel/")?;
    let id: String = text[after + "/channel/".len()..]
        .chars()
        .take_while(|c| *c != '/' && *c != '?' && *c != '#' && !c.is_whitespace())
        .collect();
    if is_valid_channel_id(&id) {
        Some(id)
    } else {
        None
    }
}

/// Parse a subscription import in any supported format, detecting it from
/// the body: a JSON array of ids/urls, a Piped/NewPipe or FreeTube JSON
/// object, a FreeTube `.db` file, or a Takeout CSV with a `Channel Id`
/// header. Invalid ids and over-cap channels are skipped, never errors.
pub fn parse_subscription_import(body: &str) -> Result<ParsedImport, FormatError> {
    let body = body.trim_start_matches('\u{feff}').trim();
    if body.is_empty() {
        return Err(FormatError::Empty);
    }
    if body.len() > MAX_IMPORT_BYTES {
        return Err(FormatError::TooLarge);
    }
    match body.chars().next() {
        Some('[') => parse_id_array(body),
        Some('{') => parse_json_document(body),
        _ => parse_takeout_or_unknown(body),
    }
}

/// The Piped and NewPipe subscription entries: `{"service_id":0,"url":...,"name":...}`.
fn subscription_entries(channels: &[ExportChannel]) -> Vec<Value> {
    channels
        .iter()
        .map(|channel| {
            serde_json::json!({
                "service_id": 0,
                "url": format!("https://www.youtube.com/channel/{}", channel.channel_id),
                "name": channel.name,
            })
        })
        .collect()
}

/// The Piped export form: `{"format":"Piped","version":1,"subscriptions":[...]}`.
pub fn export_piped(channels: &[ExportChannel]) -> String {
    serde_json::json!({
        "format": "Piped",
        "version": 1,
        "subscriptions": subscription_entries(channels),
    })
    .to_string()
}

/// The NewPipe export form: `{"app_version":"0.0.0","app_version_int":0,"subscriptions":[...]}`.
pub fn export_newpipe(channels: &[ExportChannel]) -> String {
    serde_json::json!({
        "app_version": "0.0.0",
        "app_version_int": 0,
        "subscriptions": subscription_entries(channels),
    })
    .to_string()
}

/// The FreeTube `.db` form: one JSON object per line, trailing newline.
pub fn export_freetube(channels: &[ExportChannel]) -> String {
    let mut out = String::new();
    for channel in channels {
        out.push_str(
            &serde_json::json!({
                "id": channel.channel_id,
                "name": channel.name,
                "thumbnail": "",
                "_id": channel.channel_id,
            })
            .to_string(),
        );
        out.push('\n');
    }
    out
}

/// The Google Takeout form: a `Channel Id,Channel Url,Channel Title` CSV.
pub fn export_takeout_csv(channels: &[ExportChannel]) -> String {
    let mut out = String::from("Channel Id,Channel Url,Channel Title\n");
    for channel in channels {
        out.push_str(&csv_field(&channel.channel_id));
        out.push(',');
        out.push_str(&csv_field(&format!(
            "https://www.youtube.com/channel/{}",
            channel.channel_id
        )));
        out.push(',');
        out.push_str(&csv_field(&channel.name));
        out.push('\n');
    }
    out
}

/// Quote a CSV field, per RFC 4180, when it contains a quote, a comma or a
/// line break; inner quotes are doubled. A field starting with a character
/// spreadsheets treat as a formula (`=`, `+`, `-`, `@`, tab or CR) is
/// prefixed with `'` before quoting, so it imports as plain text.
fn csv_field(field: &str) -> String {
    let starts_formula = matches!(
        field.chars().next(),
        Some('=') | Some('+') | Some('-') | Some('@') | Some('\t') | Some('\r')
    );
    let needs_quote = field.contains(['"', ',', '\n', '\r']);
    if !starts_formula && !needs_quote {
        return field.to_string();
    }
    let escaped = field.replace('"', "\"\"");
    let inner = if starts_formula {
        format!("'{escaped}")
    } else {
        escaped
    };
    format!("\"{inner}\"")
}

/// Collect valid channels with the common rules: first occurrence wins,
/// names are trimmed and cut to `MAX_NAME_CHARS`, at most
/// `MAX_IMPORT_CHANNELS` are kept and the rest are skipped.
struct ImportBuilder {
    channels: Vec<ImportedChannel>,
    seen: HashSet<String>,
    skipped: usize,
}

impl ImportBuilder {
    fn new() -> ImportBuilder {
        ImportBuilder {
            channels: Vec::new(),
            seen: HashSet::new(),
            skipped: 0,
        }
    }

    fn add(&mut self, channel_id: &str, name: Option<String>) {
        if self.seen.contains(channel_id) {
            return;
        }
        if self.channels.len() >= MAX_IMPORT_CHANNELS {
            self.skipped += 1;
            return;
        }
        self.seen.insert(channel_id.to_string());
        let name = name.and_then(|name| clean_name(&name));
        self.channels.push(ImportedChannel {
            channel_id: channel_id.to_string(),
            name,
        });
    }

    fn finish(self, format: ImportFormat) -> ParsedImport {
        ParsedImport {
            format,
            channels: self.channels,
            skipped: self.skipped,
        }
    }
}

/// A name is trimmed and cut to `MAX_NAME_CHARS` characters; an empty
/// name becomes `None`.
fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some(name.chars().take(MAX_NAME_CHARS).collect())
}

/// A JSON array whose items are strings (bare ids or urls) or objects with
/// a `url` or `id`; anything else in the body is a malformed import.
fn parse_id_array(body: &str) -> Result<ParsedImport, FormatError> {
    let values = serde_json::from_str::<Vec<Value>>(body).map_err(|_| FormatError::Malformed)?;
    let mut builder = ImportBuilder::new();
    for value in &values {
        let (text, name) = match value {
            Value::String(s) => (Some(s.as_str()), None),
            Value::Object(map) => {
                let text = map
                    .get("url")
                    .and_then(Value::as_str)
                    .or_else(|| map.get("id").and_then(Value::as_str));
                let name = map.get("name").and_then(Value::as_str).map(str::to_string);
                (text, name)
            }
            _ => (None, None),
        };
        match text.and_then(channel_id_from_url) {
            Some(id) => builder.add(&id, name),
            None => builder.skipped += 1,
        }
    }
    Ok(builder.finish(ImportFormat::PlainIds))
}

/// A whole-body JSON document: a `subscriptions` array (Piped/NewPipe or
/// FreeTube) or, when the body does not parse as JSON, a FreeTube `.db`
/// file when its first non-empty line is a JSON object.
fn parse_json_document(body: &str) -> Result<ParsedImport, FormatError> {
    match serde_json::from_str::<Value>(body) {
        Ok(value) => parse_subscriptions_object(&value),
        Err(_) => {
            let first_line = body
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("");
            if serde_json::from_str::<Value>(first_line).is_ok_and(|value| value.is_object()) {
                parse_freetube_db(body)
            } else {
                Err(FormatError::Malformed)
            }
        }
    }
}

/// A parsed JSON object: `subscriptions` with `url` items is a Piped or
/// NewPipe export, with `id` items a FreeTube JSON export.
fn parse_subscriptions_object(value: &Value) -> Result<ParsedImport, FormatError> {
    let subs = value
        .get("subscriptions")
        .and_then(Value::as_array)
        .ok_or(FormatError::Unrecognized)?;
    let format = match subs.iter().find(|item| {
        item.get("url").and_then(Value::as_str).is_some()
            || item.get("id").and_then(Value::as_str).is_some()
    }) {
        Some(item) if item.get("url").and_then(Value::as_str).is_some() => {
            ImportFormat::PipedOrNewPipe
        }
        Some(_) => ImportFormat::FreeTubeJson,
        // An empty list is a valid export; the format cannot be told apart.
        None => ImportFormat::PipedOrNewPipe,
    };
    let mut builder = ImportBuilder::new();
    for item in subs {
        let text = item
            .get("url")
            .and_then(Value::as_str)
            .or_else(|| item.get("id").and_then(Value::as_str));
        let name = item.get("name").and_then(Value::as_str).map(str::to_string);
        match text.and_then(channel_id_from_url) {
            Some(id) => builder.add(&id, name),
            None => builder.skipped += 1,
        }
    }
    Ok(builder.finish(format))
}

/// A FreeTube `.db` file: one JSON object per line with an `id` and an
/// optional `name`; blank lines and non-object lines are skipped.
fn parse_freetube_db(body: &str) -> Result<ParsedImport, FormatError> {
    let mut builder = ImportBuilder::new();
    for line in body.lines() {
        if line.trim().is_empty() {
            builder.skipped += 1;
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(Value::Object(map)) => {
                let id = map.get("id").and_then(Value::as_str);
                let name = map.get("name").and_then(Value::as_str).map(str::to_string);
                match id.and_then(channel_id_from_url) {
                    Some(id) => builder.add(&id, name),
                    None => builder.skipped += 1,
                }
            }
            _ => builder.skipped += 1,
        }
    }
    Ok(builder.finish(ImportFormat::FreeTubeDb))
}

/// A body that is neither JSON: a Google Takeout CSV when its first
/// non-empty line has a `channel id` column (quotes honoured, case
/// insensitive), otherwise an unrecognized format.
fn parse_takeout_or_unknown(body: &str) -> Result<ParsedImport, FormatError> {
    let records = split_csv_records(body);
    let header = records
        .iter()
        .position(|record| is_nonempty_record(record))
        .filter(|&i| {
            records[i]
                .iter()
                .any(|field| field.eq_ignore_ascii_case("channel id"))
        })
        .ok_or(FormatError::Unrecognized)?;
    let mut builder = ImportBuilder::new();
    let mut id_col: Option<usize> = None;
    let mut url_col: Option<usize> = None;
    let mut title_col: Option<usize> = None;
    for (i, field) in records[header].iter().enumerate() {
        match field.trim().to_ascii_lowercase().as_str() {
            "channel id" => id_col = Some(i),
            "channel url" => url_col = Some(i),
            "channel title" => title_col = Some(i),
            _ => {}
        }
    }
    for record in &records[header + 1..] {
        if is_nonempty_record(record) {
            let id = column(record, id_col)
                .and_then(channel_id_from_url)
                .or_else(|| column(record, url_col).and_then(channel_id_from_url));
            let title = title_col
                .and_then(|i| record.get(i))
                .map(|field| field.to_string());
            match id {
                Some(id) => builder.add(&id, title),
                None => builder.skipped += 1,
            }
        }
    }
    Ok(builder.finish(ImportFormat::TakeoutCsv))
}

/// A record with visible content: not a single field that is blank.
fn is_nonempty_record(record: &[String]) -> bool {
    !(record.len() == 1 && record[0].trim().is_empty())
}

/// The trimmed value of one column of a record.
fn column(record: &[String], col: Option<usize>) -> Option<&str> {
    col.and_then(|i| record.get(i)).map(|field| field.trim())
}

/// Split a CSV body into records of fields, honouring quoted fields (a `"`
/// toggles, a doubled `""` inside quotes is a literal quote). The quote
/// state carries across physical lines, so a quoted field may contain a
/// line break; a line break outside quotes ends the record, as does a `\r`.
/// An unterminated quote runs to the end of the body and never panics.
fn split_csv_records(body: &str) -> Vec<Vec<String>> {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let mut field: String = String::new();
    let mut in_quotes = false;
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if in_quotes => match chars.peek() {
                Some('"') => {
                    chars.next();
                    field.push('"');
                }
                _ => in_quotes = false,
            },
            '"' => in_quotes = true,
            ',' if !in_quotes => fields.push(std::mem::take(&mut field)),
            '\r' | '\n' if !in_quotes => {
                fields.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut fields));
            }
            _ => field.push(c),
        }
    }
    if in_quotes || !field.is_empty() || !fields.is_empty() {
        fields.push(field);
        records.push(fields);
    }
    records
}

#[cfg(test)]
#[path = "sub_formats_tests.rs"]
mod tests;
