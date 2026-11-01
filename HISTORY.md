# rustpiped — history (archived from PROGRESS.md)

- 0.1: workspace skeleton + plan (7 crate stubs, PLAN.md inventories, config.example.toml, LICENSE, .gitignore)
- 0.2: plan amended (player/SABR, proxy POST, import/export, account link)
- 1.0 spike: rustypipe source. crates.io 0.11.4 PASS (Ios client, no PO token; ranged GETs 206 on both IDs) → kept. SABR fields (serverAbrStreamingUrl / ustreamerConfig) NOT in 0.11.4 nor codeberg main (rev c93bafd8, 2026-08-03) → local patch is a separate sub-step before 5.x. Files: crates/extractor/examples/stream_check.rs, workspace deps (rustypipe/tokio/reqwest), resolver 3.
- 1.1: crates/model serde types for GET /streams/{videoId}. 7 structs mirroring the backend Java obj classes (Streams 30, PipedStream 20, Subtitle 5, StreamItem 14 incl. ContentItem.url, ChapterSegment 3, PreviewFrames 7, MetaInfo 4). Jackson writes nulls, no naming strategy → plain camelCase, no skip_serializing_if. StreamItem.type → r#type + #[serde(rename)]. 8 tests: exact key sets + round-trip. serde 1.0.229 / serde_json 1.0.154 as workspace deps. No SABR fields yet.
