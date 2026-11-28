use std::sync::OnceLock;

static TASK_VIEW_TITLE: OnceLock<String> = OnceLock::new();

/// Overrides the title used to recognize Task View. Useful on localized
/// Windows where the overlay is not titled "Task View".
pub fn set_title(title: &str) {
	let _ = TASK_VIEW_TITLE.set(title.to_owned());
}

fn expected_title() -> &'static str {
	TASK_VIEW_TITLE
	. get()
	. map_or("Task View", |title| title.as_str())
}

/// Detects whether the Windows 11 Task View overlay is the foreground window.
pub fn is_task_view_foreground() -> bool {
	use windows::Win32::UI::WindowsAndMessaging::{
		GetClassNameW, GetForegroundWindow, GetWindowTextW,
	};

	unsafe {
		let hwnd = GetForegroundWindow();
		if hwnd.is_invalid() {
			return false;
		}

		let mut class = [0u16; 64];
		let class_len = GetClassNameW(hwnd, &mut class);
		if class_len <= 0
			|| !eq_ignore_ascii_case(&class[..class_len as usize], "XamlExplorerHostIslandWindow")
		{
			return false;
		}

		let mut title = [0u16; 256];
		let title_len = GetWindowTextW(hwnd, &mut title);
		title[..title_len.max(0) as usize]
		. iter()
		. copied()
		. eq(expected_title().encode_utf16())
	}
}

fn eq_ignore_ascii_case(wide: &[u16], ascii: &str) -> bool {
	wide.len() == ascii.len() && (
		wide
		. iter()
		. zip(ascii.bytes())
		. all(|(&wide, byte)| (wide as u8).eq_ignore_ascii_case(&byte))
	)
}
