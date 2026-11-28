use std::time::Duration;

pub const APP_NAME: &str = "Task View Hot Corner";

pub const USAGE: &str = "\
Task View Hot Corner

Opens Task View when the mouse rests in the top-left corner of any monitor.

Usage:
  TaskViewHotCorner.exe [options]

Options:
  --delay-ms N	   Dwell time before Task View opens (default: 400)
  --cooldown-ms N	Minimum delay between two activations (default: 1200)
  --corner-px N	  Corner size at 96 DPI, scaled per monitor (default: 4)
  --taskview-title T	Window title used to detect Task View (default: Task View)
  -h, --help		 Show this message and exit

The tray icon can be right-clicked to open Task View or exit.
";

#[derive(Clone, Debug)]
pub struct Config {
	/// How long the pointer must stay in the corner before Task View opens.
	pub delay: Duration,
	/// After an activation, the pointer must leave the corner and this much
	/// time must pass before another activation is possible.
	pub cooldown: Duration,
	/// Size of the square hot corner at 96 DPI. Scaled according to the DPI of
	/// the monitor under the cursor.
	pub corner_px: u32,
	/// Foreground window title used to recognize Task View. Overridable for
	/// localized Windows installations.
	pub task_view_title: String,
}

impl Default for Config {
	fn default() -> Self {
		Self {
			delay: Duration::from_millis(400),
			cooldown: Duration::from_millis(1200),
			corner_px: 4,
			task_view_title: "Task View".to_string(),
		}
	}
}

/// Returns `Ok(None)` when help was requested.
pub fn parse_args<I>(args: I) -> Result<Option<Config>, String>
where
	I: IntoIterator<Item = String>,
{
	let mut config = Config::default();
	let mut args = args.into_iter().skip(1);

	while let Some(argument) = args.next() {
		match argument.as_str() {
			"-h" | "--help" | "/?" => return Ok(None),
			"--delay-ms" => {
				let value = next_number(&mut args, "--delay-ms")?;
				config.delay = Duration::from_millis(value.clamp(50, 10_000));
			}
			"--cooldown-ms" => {
				let value = next_number(&mut args, "--cooldown-ms")?;
				config.cooldown = Duration::from_millis(value.clamp(0, 60_000));
			}
			"--corner-px" => {
				let value = next_number(&mut args, "--corner-px")?;
				config.corner_px = value.clamp(1, 32) as u32;
			}
			"--taskview-title" => {
				config.task_view_title = next_text(&mut args, "--taskview-title")?;
			}
			other => {
				return Err(format!("Unknown argument: {other}\n\n{USAGE}"));
			}
		}
	}

	Ok(Some(config))
}

fn next_number<I>(args: &mut I, flag: &str) -> Result<u64, String>
where
	I: Iterator<Item = String>,
{
	match args.next() {
		Some(value) => (
			value
			. parse::<u64>()
			. map_err(|_| format!("{flag} expects a whole number, but got \"{value}\".\n\n{USAGE}"))
		),
		None => Err(format!("{flag} requires a value.\n\n{USAGE}")),
	}
}

fn next_text<I>(args: &mut I, flag: &str) -> Result<String, String>
where
	I: Iterator<Item = String>,
{
	match args.next() {
		Some(value) if !value.trim().is_empty() => Ok(value),
		Some(_) => Err(format!("{flag} requires a non-empty value.\n\n{USAGE}")),
		None => Err(format!("{flag} requires a value.\n\n{USAGE}")),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn parse(args: &[&str]) -> Result<Option<Config>, String> {
		parse_args(
			std::iter::once("app.exe".to_string())
			. chain(args.iter().map(|value| value.to_string())),
		)
	}

	#[test]
	fn defaults_are_sensible() {
		let config = parse(&[]).unwrap().unwrap();
		assert_eq!(config.delay, Duration::from_millis(400));
		assert_eq!(config.cooldown, Duration::from_millis(1200));
		assert_eq!(config.corner_px, 4);
		assert_eq!(config.task_view_title, "Task View");
	}

	#[test]
	fn parses_and_clamps_values() {
		let config = parse(&[
			"--delay-ms",
			"5",
			"--cooldown-ms",
			"999999",
			"--corner-px",
			"0",
			"--taskview-title",
			"Aufgabenansicht",
		])
		.unwrap()
		.unwrap();
		assert_eq!(config.delay, Duration::from_millis(50));
		assert_eq!(config.cooldown, Duration::from_millis(60_000));
		assert_eq!(config.corner_px, 1);
		assert_eq!(config.task_view_title, "Aufgabenansicht");
	}

	#[test]
	fn help_is_reported() {
		assert!(parse(&["--help"]).unwrap().is_none());
	}

	#[test]
	fn rejects_unknown_and_invalid_values() {
		assert!(parse(&["--wat"]).is_err());
		assert!(parse(&["--delay-ms"]).is_err());
		assert!(parse(&["--delay-ms", "soon"]).is_err());
		assert!(parse(&["--taskview-title", ""]).is_err());
	}
}
