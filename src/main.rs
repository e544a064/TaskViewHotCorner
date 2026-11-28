#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod detector;
mod geometry;
mod icon;
mod task_view;
mod virtual_desktop;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
	DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
	MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MESSAGEBOX_STYLE,
	MessageBoxW,
};
use windows::core::{PCWSTR, w};

use config::{APP_NAME, USAGE};

fn main() {
	// Physical-pixel coordinates everywhere; the corner size is scaled per
	// monitor later. Failure here only means the process already has an
	// awareness setting, so it is safe to ignore.
	let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

	let args = std::env::args_os().map(|argument| argument.to_string_lossy().into_owned());
	let config = match config::parse_args(args) {
		Ok(Some(config)) => config,
		Ok(None) => {
			show_box(USAGE, MB_ICONINFORMATION);
			return;
		}
		Err(error) => {
			show_box(&error, MB_ICONERROR);
			return;
		}
	};

	let _instance = match acquire_single_instance() {
		Ok(Some(handle)) => handle,
		Ok(None) => {
			show_box(
				"Task View Hot Corner is already running.\n\n\
				 Right-click its tray icon to exit the running copy.",
				MB_ICONINFORMATION,
			);
			return;
		}
		Err(error) => {
			show_box(&error, MB_ICONERROR);
			return;
		}
	};

	if let Err(error) = app::run(config) {
		show_box(&error, MB_ICONERROR);
	}
}

/// Returns `Ok(None)` if another instance already owns the mutex.
fn acquire_single_instance() -> Result<Option<HANDLE>, String> {
	let mutex = (
		unsafe { CreateMutexW(None, true, w!("Local\\TaskViewHotCorner.SingleInstance.v1")) }
		. map_err(|error| format!("Could not create the single-instance mutex: {error}"))?
	);

	// The handle is intentionally kept alive for the lifetime of `main`.
	if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
		Ok(None)
	} else {
		Ok(Some(mutex))
	}
}

fn show_box(text: &str, icon: MESSAGEBOX_STYLE) {
	let text: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
	let title: Vec<u16> = APP_NAME.encode_utf16().chain(std::iter::once(0)).collect();

	unsafe {
		MessageBoxW(
			None,
			PCWSTR::from_raw(text.as_ptr()),
			PCWSTR::from_raw(title.as_ptr()),
			icon | MB_OK | MB_SETFOREGROUND | MB_TOPMOST,
		);
	}
}
