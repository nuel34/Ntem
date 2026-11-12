//! Linux display brightness and audio volume controls.

use crate::{ResultItem, ResultKind, SystemControl, SystemControlAction};
use std::{fmt, process::Output};
use tokio::process::Command;

#[derive(Debug)]
pub struct ControlError(String);

impl fmt::Display for ControlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ControlError {}

#[derive(Debug, PartialEq, Eq)]
struct ControlCommand {
    program: &'static str,
    args: Vec<String>,
}

/// Parses commands such as `brightness 50%` and `set volume 25`.
pub fn parse_query(query: &str) -> Option<SystemControlAction> {
    let mut parts = query.split_whitespace();
    let first = parts.next()?;
    let (control, value) = if first.eq_ignore_ascii_case("set") {
        (parse_control(parts.next()?)?, parts.next()?)
    } else {
        let control = parse_control(first)?;
        let value = match parts.next()? {
            value if value.eq_ignore_ascii_case("set") => parts.next()?,
            value => value,
        };
        (control, value)
    };

    if parts.next().is_some() {
        return None;
    }

    let value = value.strip_suffix('%').unwrap_or(value);
    let percentage = value.parse::<u8>().ok()?;
    Some(SystemControlAction {
        control,
        percentage: (percentage <= 100).then_some(percentage)?,
    })
}

/// Creates the actionable launcher result for a parsed control command.
pub fn result_item(action: SystemControlAction) -> ResultItem {
    ResultItem {
        title: format!("Set {} to {}%", action.control.label(), action.percentage),
        subtitle: Some("Press Enter to apply".to_string()),
        kind: ResultKind::SystemControl { action },
    }
}

/// Applies the requested control using common Linux command-line utilities.
pub async fn apply(action: SystemControlAction) -> Result<(), ControlError> {
    if action.percentage > 100 {
        return Err(ControlError(format!(
            "{} must be between 0 and 100%",
            action.control.label()
        )));
    }

    let commands = command_candidates(action);
    let mut last_failure = None;

    for command in commands {
        let output = match Command::new(command.program)
            .args(&command.args)
            .output()
            .await
        {
            Ok(output) => output,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(ControlError(format!(
                    "Could not run {}: {error}",
                    command.program
                )));
            }
        };

        if output.status.success() {
            return Ok(());
        }
        last_failure = Some(command_failure(&command, &output));
    }

    Err(last_failure.unwrap_or_else(|| ControlError(unavailable_message(action.control))))
}

fn parse_control(value: &str) -> Option<SystemControl> {
    if value.eq_ignore_ascii_case("brightness") {
        Some(SystemControl::Brightness)
    } else if value.eq_ignore_ascii_case("volume") {
        Some(SystemControl::Volume)
    } else {
        None
    }
}

fn command_candidates(action: SystemControlAction) -> Vec<ControlCommand> {
    let percentage = action.percentage.to_string();
    let percentage_with_suffix = format!("{percentage}%");
    match action.control {
        SystemControl::Brightness => vec![
            ControlCommand {
                program: "brightnessctl",
                args: vec!["set".to_string(), percentage_with_suffix],
            },
            ControlCommand {
                program: "light",
                args: vec!["-S".to_string(), percentage],
            },
        ],
        SystemControl::Volume => vec![
            ControlCommand {
                program: "wpctl",
                args: vec![
                    "set-volume".to_string(),
                    "@DEFAULT_AUDIO_SINK@".to_string(),
                    percentage_with_suffix.clone(),
                ],
            },
            ControlCommand {
                program: "pactl",
                args: vec![
                    "set-sink-volume".to_string(),
                    "@DEFAULT_SINK@".to_string(),
                    percentage_with_suffix.clone(),
                ],
            },
            ControlCommand {
                program: "amixer",
                args: vec![
                    "set".to_string(),
                    "Master".to_string(),
                    percentage_with_suffix,
                ],
            },
        ],
    }
}

fn command_failure(command: &ControlCommand, output: &Output) -> ControlError {
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let detail = if stderr.is_empty() {
        format!("exited with status {}", output.status)
    } else {
        stderr
    };
    ControlError(format!("{} failed: {detail}", command.program))
}

fn unavailable_message(control: SystemControl) -> String {
    let utilities = match control {
        SystemControl::Brightness => "brightnessctl or light",
        SystemControl::Volume => "wpctl, pactl, or amixer",
    };
    format!(
        "No supported {} utility found (install {utilities})",
        control.label()
    )
}

#[cfg(test)]
mod tests {
    use super::{apply, command_candidates, parse_query};
    use crate::{SystemControl, SystemControlAction};

    #[test]
    fn parses_brightness_and_volume_commands() {
        assert_eq!(
            parse_query("brightness 50%"),
            Some(SystemControlAction {
                control: SystemControl::Brightness,
                percentage: 50,
            })
        );
        assert_eq!(
            parse_query("SET volume 25"),
            Some(SystemControlAction {
                control: SystemControl::Volume,
                percentage: 25,
            })
        );
        assert_eq!(
            parse_query("volume set 100%"),
            Some(SystemControlAction {
                control: SystemControl::Volume,
                percentage: 100,
            })
        );
    }

    #[test]
    fn rejects_invalid_control_percentages_and_extra_input() {
        for query in [
            "brightness 101",
            "volume -1",
            "volume 20.5%",
            "volume 30 extra",
            "contrast 50",
            "set brightness",
        ] {
            assert_eq!(parse_query(query), None, "unexpectedly parsed {query}");
        }
    }

    #[test]
    fn builds_argument_safe_commands_for_each_backend() {
        let brightness = command_candidates(SystemControlAction {
            control: SystemControl::Brightness,
            percentage: 40,
        });
        assert_eq!(brightness[0].program, "brightnessctl");
        assert_eq!(brightness[0].args, ["set", "40%"]);
        assert_eq!(brightness[1].program, "light");
        assert_eq!(brightness[1].args, ["-S", "40"]);

        let volume = command_candidates(SystemControlAction {
            control: SystemControl::Volume,
            percentage: 75,
        });
        assert_eq!(volume[0].program, "wpctl");
        assert_eq!(
            volume[0].args,
            ["set-volume", "@DEFAULT_AUDIO_SINK@", "75%"]
        );
        assert_eq!(volume[1].program, "pactl");
        assert_eq!(volume[1].args, ["set-sink-volume", "@DEFAULT_SINK@", "75%"]);
        assert_eq!(volume[2].program, "amixer");
        assert_eq!(volume[2].args, ["set", "Master", "75%"]);
    }

    #[tokio::test]
    async fn rejects_out_of_range_actions_before_running_a_command() {
        let error = apply(SystemControlAction {
            control: SystemControl::Volume,
            percentage: 101,
        })
        .await
        .unwrap_err();

        assert_eq!(error.to_string(), "volume must be between 0 and 100%");
    }
}
