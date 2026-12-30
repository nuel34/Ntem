//! Turns the `Exec` line of a desktop entry into a program and its arguments.

/// Splits `exec` as the Desktop Entry specification describes. Codes that stand
/// for files are left out, as Ntem opens apps without any; `%c` and `%i` become
/// the app's name and icon.
pub fn parse(exec: &str, name: &str, icon: Option<&str>) -> Vec<String> {
    let mut arguments = Vec::new();
    for (word, quoted) in split(exec) {
        if word == "%i" && !quoted {
            if let Some(icon) = icon {
                arguments.extend(["--icon".to_string(), icon.to_string()]);
            }
            continue;
        }
        let filled = fill(&word, name);
        // "%U" alone means no argument, but "" was put there on purpose.
        if !filled.is_empty() || word.is_empty() {
            arguments.push(filled);
        }
    }
    arguments
}

fn fill(word: &str, name: &str) -> String {
    let mut filled = String::new();
    let mut letters = word.chars();
    while let Some(letter) = letters.next() {
        if letter != '%' {
            filled.push(letter);
            continue;
        }
        match letters.next() {
            Some('%') | None => filled.push('%'),
            Some('c') => filled.push_str(name),
            Some(code) if code.is_ascii_alphabetic() => {}
            Some(other) => filled.extend(['%', other]),
        }
    }
    filled
}

/// The words of `exec`, and whether any part of each was quoted.
fn split(exec: &str) -> Vec<(String, bool)> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut quote = None;
    let mut letters = exec.chars();
    while let Some(letter) = letters.next() {
        match (quote, letter) {
            (Some(open), _) if letter == open => quote = None,
            (Some('\''), _) => word.push(letter),
            (_, '\\') => word.extend(letters.next()),
            (Some(_), _) => word.push(letter),
            (None, '\'' | '"') => {
                quote = Some(letter);
                quoted = true;
            }
            (None, _) if letter.is_whitespace() => {
                if quoted || !word.is_empty() {
                    words.push((std::mem::take(&mut word), quoted));
                }
                quoted = false;
            }
            (None, _) => word.push(letter),
        }
    }
    if quoted || !word.is_empty() {
        words.push((word, quoted));
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_codes_for_files_wherever_they_are() {
        let parse = |exec| parse(exec, "My App", Some("my-icon"));
        assert_eq!(parse("chrome --new-window %U"), ["chrome", "--new-window"]);
        assert_eq!(parse("spotify --uri=%u"), ["spotify", "--uri="]);
        assert_eq!(parse("app %i --title %c"), ["app", "--icon", "my-icon", "--title", "My App"]);
        assert_eq!(parse("app 100%% %f"), ["app", "100%"]);
        assert_eq!(super::parse("app %i", "App", None), ["app"]);
    }

    #[test]
    fn keeps_quoted_words_together() {
        let parse = |exec| parse(exec, "", None);
        assert_eq!(parse(r#""/opt/my app/run" --say "a \"b\"" ''"#), ["/opt/my app/run", "--say", r#"a "b""#, ""]);
        assert_eq!(parse(r"sh -c 'echo \n'"), ["sh", "-c", r"echo \n"]);
        assert!(parse("  ").is_empty());
    }
}
