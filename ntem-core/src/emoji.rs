//! Finds emoji by name.

use crate::{ResultItem, ResultKind};

/// Everyday words that the official names leave out.
const ALSO: &[(&str, &[&str])] = &[
    ("laugh", &["joy", "laughing", "rofl"]),
    ("lol", &["joy", "rofl"]),
    ("happy", &["smile", "grin", "blush"]),
    ("sad", &["cry", "disappointed", "pensive", "sob"]),
    ("angry", &["rage", "angry"]),
    ("love", &["heart", "heart_eyes"]),
    ("yes", &["+1", "white_check_mark"]),
    ("no", &["-1", "x"]),
    ("thanks", &["pray"]),
    ("party", &["tada", "partying_face"]),
    ("cool", &["sunglasses"]),
];

/// Every emoji that matches, best first; for an empty query, all of them with
/// the ones in `recent` first.
pub fn search(query: &str, recent: &[String], limit: usize) -> Vec<ResultItem> {
    let query = query.trim().to_lowercase();
    let position = |emoji: &emojis::Emoji| {
        recent
            .iter()
            .position(|used| used == emoji.as_str())
            .unwrap_or(recent.len())
    };
    let mut found: Vec<_> = emojis::iter()
        .filter_map(|emoji| Some((rank(emoji, &query)?, position(emoji), emoji)))
        .collect();
    found.sort_by_key(|(rank, position, _)| (*rank, *position));
    found
        .into_iter()
        .take(limit)
        .map(|(_, _, emoji)| ResultItem {
            title: emoji.name().to_string(),
            subtitle: emoji.shortcode().map(|code| format!(":{code}:")),
            kind: ResultKind::Emoji {
                text: emoji.as_str().to_string(),
            },
        })
        .collect()
}

fn rank(emoji: &emojis::Emoji, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let name = emoji.name().to_lowercase();
    let codes: Vec<_> = emoji.shortcodes().collect();
    let also = ALSO
        .iter()
        .find(|(word, _)| *word == query)
        .is_some_and(|(_, wanted)| codes.iter().any(|code| wanted.contains(code)));
    if also || name == query || codes.contains(&query) {
        return Some(0);
    }
    let all: Vec<_> = name
        .split([' ', '-', ':'])
        .chain(codes.iter().flat_map(|code| code.split('_')))
        .collect();
    let mut words = query.split_whitespace();
    if words.clone().all(|word| all.contains(&word)) {
        return Some(1);
    }
    words
        .all(|word| all.iter().any(|other| other.starts_with(word)))
        .then_some(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_emoji_by_name_and_everyday_word() {
        let find = |query: &str| {
            search(query, &["🔥".to_string()], 5)
                .into_iter()
                .map(|item| match item.kind {
                    ResultKind::Emoji { text } => text,
                    _ => unreachable!(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(find("fire")[0], "🔥");
        assert!(find("laugh").contains(&"😂".to_string()));
        assert!(find("ghana").contains(&"🇬🇭".to_string()));
        assert_eq!(find("")[0], "🔥", "used before");
        assert_eq!(find("").len(), 5);
        assert!(find("zzzz").is_empty());
    }
}
