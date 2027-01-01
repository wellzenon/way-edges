use super::desktop::AppEntry;

fn score_term(entry: &AppEntry, term: &str) -> Option<u32> {
    if entry.name_lower == term {
        return Some(1000);
    }
    if entry.name_lower.starts_with(term) {
        return Some(800);
    }
    if entry
        .name_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.starts_with(term))
    {
        return Some(650);
    }
    if entry.name_lower.contains(term) {
        return Some(500);
    }
    if entry.generic_lower.contains(term) {
        return Some(350);
    }
    if entry.keywords_lower.iter().any(|kw| kw.contains(term)) {
        return Some(300);
    }
    if entry.exec_lower.contains(term) || entry.id_lower.contains(term) {
        return Some(200);
    }
    if entry.comment_lower.contains(term) {
        return Some(100);
    }
    None
}

/// Filters and ranks applications by a whitespace-separated query.
/// Empty query returns all indices in their existing alphabetical order.
pub fn filter_and_rank(entries: &[AppEntry], query: &str) -> Vec<usize> {
    let query_lower = query.trim().to_lowercase();
    if query_lower.is_empty() {
        return (0..entries.len()).collect();
    }
    let terms: Vec<&str> = query_lower.split_whitespace().collect();
    let mut scored: Vec<(u32, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            let mut total = 0u32;
            for term in &terms {
                total = total.saturating_add(score_term(entry, term)?);
            }
            Some((total, idx))
        })
        .collect();

    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| entries[a.1].name_lower.cmp(&entries[b.1].name_lower))
    });
    scored.into_iter().map(|(_, idx)| idx).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn make_app(id: &str, name: &str, keywords: &[&str], exec: &str) -> AppEntry {
        AppEntry {
            id: id.into(),
            desktop_path: PathBuf::new(),
            name: name.into(),
            generic_name: None,
            comment: None,
            keywords: keywords.iter().map(|s| (*s).to_string()).collect(),
            icon: None,
            exec: exec.into(),
            working_dir: None,
            terminal: false,
            startup_wm_class: None,
            name_lower: name.to_lowercase(),
            generic_lower: String::new(),
            comment_lower: String::new(),
            keywords_lower: keywords.iter().map(|s| s.to_lowercase()).collect(),
            exec_lower: exec.to_lowercase(),
            id_lower: id.to_lowercase(),
        }
    }

    #[test]
    fn ranks_exact_then_prefix_then_keyword_and_handles_multi_term() {
        let apps = vec![
            make_app("a", "Code Editor", &["ide"], "code"),
            make_app("b", "Firefox", &["browser", "web"], "firefox"),
            make_app("c", "Fire", &[], "fire"),
            make_app("d", "My Fire Tool", &[], "tool"),
        ];
        assert_eq!(filter_and_rank(&apps, ""), vec![0, 1, 2, 3]);
        assert_eq!(filter_and_rank(&apps, "fire"), vec![2, 1, 3]);
        assert_eq!(filter_and_rank(&apps, "web fox"), vec![1]);
        assert!(filter_and_rank(&apps, "nonexistent").is_empty());
    }
}
