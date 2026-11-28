/// A monitor's rectangle in virtual-screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorRect {
	pub left: i32,
	pub top: i32,
	pub right: i32,
	pub bottom: i32,
}

/// Returns true when `(x, y)` is inside the monitor's top-left corner square.
///
/// Coordinates can be negative (monitors to the left of / above the primary
/// monitor), which is why the arithmetic is done in `i64`.
pub fn in_top_left_corner(monitor: MonitorRect, x: i32, y: i32, size: i32) -> bool {
	let left = monitor.left as i64;
	let top = monitor.top as i64;
	let right = monitor.right as i64;
	let bottom = monitor.bottom as i64;
	let x = x as i64;
	let y = y as i64;
	let size = size.max(1) as i64;

	x >= left && x < right && y >= top && y < bottom && x - left < size && y - top < size
}

#[cfg(test)]
mod tests {
	use super::*;

	const PRIMARY: MonitorRect = MonitorRect {
		left: 0,
		top: 0,
		right: 1920,
		bottom: 1080,
	};

	#[test]
	fn detects_the_exact_corner_and_its_few_pixels() {
		assert!(in_top_left_corner(PRIMARY, 0, 0, 4));
		assert!(in_top_left_corner(PRIMARY, 3, 3, 4));
		assert!(!in_top_left_corner(PRIMARY, 4, 0, 4));
		assert!(!in_top_left_corner(PRIMARY, 0, 4, 4));
		assert!(!in_top_left_corner(PRIMARY, 100, 100, 4));
	}

	#[test]
	fn handles_negative_virtual_screen_coordinates() {
		let monitor = MonitorRect {
			left: -2560,
			top: -200,
			right: 0,
			bottom: 1240,
		};
		assert!(in_top_left_corner(monitor, -2560, -200, 4));
		assert!(in_top_left_corner(monitor, -2557, -197, 4));
		assert!(!in_top_left_corner(monitor, -2561, -200, 4));
		assert!(!in_top_left_corner(monitor, -2560, -201, 4));
		assert!(!in_top_left_corner(monitor, -1, -200, 4));
	}

	#[test]
	fn handles_interior_corner_of_a_secondary_monitor() {
		let monitor = MonitorRect {
			left: 1920,
			top: 0,
			right: 3840,
			bottom: 1080,
		};
		assert!(in_top_left_corner(monitor, 1920, 0, 4));
		assert!(!in_top_left_corner(monitor, 1921, 5, 4));
		assert!(!in_top_left_corner(monitor, 1919, 0, 4));
	}

	#[test]
	fn zero_size_is_treated_as_one_pixel() {
		assert!(in_top_left_corner(PRIMARY, 0, 0, 0));
		assert!(!in_top_left_corner(PRIMARY, 1, 0, 0));
	}
}
