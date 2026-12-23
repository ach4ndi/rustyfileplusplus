//! Portable configuration and extended fuzzy token matching inspired by
//! `skyllc-ai/UltraFastFileSearch` (UFFS) and `alexpasmantier/television` (`tv`).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchPaletteConfig {
    /// Enable optional trigram acceleration over the unique-name table.
    pub trigram_index_enabled: bool,
    /// Interval (seconds) for auto-saving the warm name-index cache.
    pub cache_auto_save_secs: u64,
    /// Enable optional live side preview pane inside Command Palette / Quick Search.
    pub palette_preview_enabled: bool,
    /// Support `tv`-style extended match tokens (`'exact`, `^prefix`, `$suffix`, `!negate`).
    pub extended_syntax_enabled: bool,
    /// Relative folder under portable `<exe_dir>\config\` for custom TOML channels.
    pub tv_channels_dir: String,
}

impl Default for SearchPaletteConfig {
    fn default() -> Self {
        Self {
            trigram_index_enabled: false,
            cache_auto_save_secs: 300,
            palette_preview_enabled: true,
            extended_syntax_enabled: true,
            tv_channels_dir: "tv_channels".into(),
        }
    }
}

/// Match `text` against a single `television`-style token (case-insensitive):
/// - `!term`: negated substring (must NOT appear)
/// - `'term`: exact substring
/// - `^term`: prefix match
/// - `term$`: suffix match
/// - `term`: substring or ordered subsequence fallback
fn score_token(lower_text: &str, token: &str) -> Option<i32> {
    if token.is_empty() {
        return Some(0);
    }
    if let Some(neg) = token.strip_prefix('!') {
        if neg.is_empty() {
            return Some(0);
        }
        return (!lower_text.contains(neg)).then_some(5);
    }
    if let Some(exact) = token.strip_prefix('\'') {
        if exact.is_empty() {
            return Some(0);
        }
        return lower_text.find(exact).map(|i| 120 - i as i32);
    }
    if let Some(pref) = token.strip_prefix('^') {
        if pref.is_empty() {
            return Some(0);
        }
        return lower_text.starts_with(pref).then_some(140);
    }
    if let Some(suf) = token.strip_suffix('$') {
        if suf.is_empty() {
            return Some(0);
        }
        return lower_text.ends_with(suf).then_some(130);
    }
    if let Some(i) = lower_text.find(token) {
        return Some(100 - i as i32);
    }
    let mut it = lower_text.chars();
    let mut gaps = 0i32;
    for qc in token.chars() {
        let mut found = false;
        for c in it.by_ref() {
            if c == qc {
                found = true;
                break;
            }
            gaps += 1;
        }
        if !found {
            return None;
        }
    }
    Some(50 - gaps)
}

/// Returns true if `q` uses any `television` extended token syntax (`'`, `^`, `$`, `!`, or space).
pub fn has_extended_syntax(q: &str) -> bool {
    q.contains(['\'', '^', '$', '!']) || q.contains(char::is_whitespace)
}

/// Score `label` against lowercase query `q` using space-separated AND tokens
/// with `television` modifiers (`'exact`, `^prefix`, `$suffix`, `!negate`).
pub fn tv_match_score(label: &str, q: &str) -> Option<i32> {
    let trimmed = q.trim();
    if trimmed.is_empty() {
        return Some(0);
    }
    let lower = label.to_lowercase();
    let mut total = 0i32;
    for tok in trimmed.split_whitespace() {
        total += score_token(&lower, &tok.to_lowercase())?;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_tv_token_syntax() {
        assert!(tv_match_score("New Folder", "^new !copy").is_some());
        assert!(tv_match_score("New Folder Copy", "^new !copy").is_none());
        assert!(tv_match_score("settings.json", ".json$").is_some());
        assert!(tv_match_score("settings.json.bak", ".json$").is_none());
        assert!(tv_match_score("Open in Terminal", "'term").is_some());
        assert!(tv_match_score("Open in Terminal", "'zzz").is_none());
    }

    #[test]
    fn default_config_is_portable_and_safe() {
        let cfg = SearchPaletteConfig::default();
        assert!(!cfg.trigram_index_enabled);
        assert!(cfg.extended_syntax_enabled);
        assert_eq!(cfg.tv_channels_dir, "tv_channels");
    }
}
