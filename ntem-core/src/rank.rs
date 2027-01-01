//! Orders launcher results: how well the name matches first, then how often
//! and how recently the item was used.

use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};

/// The most that past use can add. It is less than the gap between two kinds
/// of match, so a favourite never pushes away an exact name.
const MAX_USAGE_BONUS: f64 = 150.0;

pub struct Ranker {
    matcher: SkimMatcherV2,
    query: String,
}

impl Ranker {
    pub fn new(query: &str) -> Self {
        Self {
            matcher: SkimMatcherV2::default(),
            query: query.trim().to_lowercase(),
        }
    }

    /// A short name the person chose. All of it beats every other match, and the
    /// start of it every match but an exact name.
    pub fn alias_score(&self, alias: &str) -> Option<i64> {
        match alias.strip_prefix(&self.query)? {
            "" => Some(2000),
            _ => Some(960),
        }
    }

    /// `usage` is the value from `UsageStore::score`.
    pub fn score(&self, title: &str, keywords: &[String], usage: f64) -> Option<i64> {
        let title = title.to_lowercase();
        let base = if title == self.query {
            1000
        } else if title.starts_with(&self.query) {
            800
        } else if starts_a_word(&title, &self.query) {
            600
        } else if keywords
            .iter()
            .any(|keyword| starts_a_word(&keyword.to_lowercase(), &self.query))
        {
            400
        } else {
            self.matcher.fuzzy_match(&title, &self.query)?.clamp(0, 200)
        };
        Some(base + usage_bonus(usage) as i64)
    }
}

fn usage_bonus(usage: f64) -> f64 {
    MAX_USAGE_BONUS * usage / (usage + 3.0)
}

fn starts_a_word(text: &str, query: &str) -> bool {
    text.match_indices(query).any(|(at, _)| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !before.is_alphanumeric())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(query: &str, items: &[(&str, &[&str], f64)]) -> Vec<String> {
        let ranker = Ranker::new(query);
        let mut scored: Vec<_> = items
            .iter()
            .filter_map(|(title, keywords, usage)| {
                let keywords: Vec<_> = keywords.iter().map(|k| k.to_string()).collect();
                Some((ranker.score(title, &keywords, *usage)?, title.to_string()))
            })
            .collect();
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        scored.into_iter().map(|(_, title)| title).collect()
    }

    #[test]
    fn better_matches_come_first() {
        let items: &[(&str, &[&str], f64)] = &[
            ("Remote Omarchy", &[], 0.0),
            ("Files", &["chooser"], 0.0),
            ("Google Chrome", &[], 0.0),
            ("Cheese", &[], 0.0),
        ];
        assert_eq!(
            order("ch", items),
            ["Cheese", "Google Chrome", "Files", "Remote Omarchy"]
        );
    }

    #[test]
    fn use_decides_between_equal_matches_only() {
        let items: &[(&str, &[&str], f64)] = &[
            ("Calendar", &[], 0.0),
            ("Calculator", &[], 5.0),
            ("Google Calls", &[], 1000.0),
        ];
        assert_eq!(order("cal", items), ["Calculator", "Calendar", "Google Calls"]);
    }

    #[test]
    fn a_chosen_short_name_comes_first() {
        let exact = Ranker::new("TE").alias_score("te").unwrap();
        assert!(exact > Ranker::new("te").score("te", &[], 1e9).unwrap());
        let start = Ranker::new("t").alias_score("te").unwrap();
        assert!(start > Ranker::new("t").score("terminal", &[], 1e9).unwrap());
        assert!(start < Ranker::new("t").score("t", &[], 0.0).unwrap());
        assert_eq!(Ranker::new("tex").alias_score("te"), None);
    }

    #[test]
    fn unrelated_names_are_left_out() {
        assert!(order("xyz", &[("Files", &[], 50.0)]).is_empty());
    }
}
