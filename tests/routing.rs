#[test]
fn test_message_routing_exhaustiveness() {
    // Read the app module source files (split from the former monolithic app.rs)
    // A Windows checkout may have CRLF line ends; the parsing below expects LF.
    let mod_src = include_str!("../src/app.rs").replace("\r\n", "\n");

    // Handler files — each contains a single update_* method
    let handler_sources: &[&str] = &[
        include_str!("../src/app/update.rs"),
        include_str!("../src/app/entries.rs"),
        include_str!("../src/app/work_day.rs"),
        include_str!("../src/app/settings.rs"),
        include_str!("../src/app/vacation.rs"),
        include_str!("../src/app/billable.rs"),
        include_str!("../src/app/stats.rs"),
        include_str!("../src/app/project_tracking.rs"),
    ];

    // 1. Extract the `Message` enum block to find all variants
    let (_, enum_block) = mod_src
        .split_once("pub enum Message {")
        .expect("Could not find Message enum");
    let (enum_body, _) = enum_block
        .split_once("\n}\n")
        .expect("Could not find end of Message enum");

    let mut variants = std::collections::HashSet::new();
    for line in enum_body.lines() {
        let trimmed = line.trim();
        // Skip comments, decorators, and empty lines
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with("pub enum")
            || trimmed.starts_with('#')
            // Fields and the closing brace of a multi-line struct variant.
            || !trimmed.starts_with(|c: char| c.is_ascii_uppercase())
        {
            continue;
        }

        // Isolate the variant name (handle variants with data like `SettingsTokenChanged(String)`)
        if let Some(name) = trimmed.split(['(', '{', ',']).next() {
            let name = name.trim();
            if !name.is_empty() {
                variants.insert(name.to_string());
            }
        }
    }

    // 2. Scan all handler files for `Message::Variant` references.
    let mut handled_variants = std::collections::HashSet::new();

    for source in handler_sources {
        for (idx, matched) in source.match_indices("Message::") {
            let Some(rest) = source.get(idx + matched.len()..) else {
                continue;
            };
            if let Some(end_idx) = rest.find(|c: char| !c.is_alphanumeric() && c != '_')
                && let Some(variant_name) = rest.get(..end_idx)
                && !variant_name.is_empty()
            {
                handled_variants.insert(variant_name.to_string());
            }
        }
    }

    // 3. Verify completeness
    let mut unhandled: Vec<_> = variants
        .iter()
        .filter(|v| !handled_variants.contains(*v))
        .collect();
    unhandled.sort(); // For deterministic output

    assert!(
        unhandled.is_empty(),
        "FLAT ENUM ROUTING SAFETY VIOLATION:\n\
        The following `Message` variants are defined but not explicitly handled in any sub-router:\n\
        {unhandled:#?}\n\
        \n\
        Did you add a new Message variant but forget to match it in the app module?"
    );
}
