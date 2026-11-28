use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
	GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
	GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
	KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_RBUTTON, VK_TAB,
};
use windows::Win32::UI::Shell::{
	NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::config::Config;
use crate::detector::Detector;
use crate::geometry::{MonitorRect, in_top_left_corner};
use crate::icon;
use crate::task_view;
use crate::virtual_desktop::{self, VirtualDesktopController};

const TRAY_UID: u32 = 1;
const WM_TRAY: u32 = WM_APP + 1;
const WM_DESKTOP_SCROLL: u32 = WM_APP + 2;
const TIMER_ID: usize = 1;
const TICK_MS: u32 = 16;

static HOOK_WINDOW: AtomicIsize = AtomicIsize::new(0);

const MENU_OPEN_TASK_VIEW: usize = 1001;
const MENU_EXIT: usize = 1002;
const MENU_PAUSE_HOT_CORNER: usize = 1003;

pub fn run(config: Config) -> Result<(), String> {
	unsafe {
		let module = (
			GetModuleHandleW(None)
			. map_err(|error| format!("Could not get the module handle: {error}"))?
		);
		let instance = HINSTANCE(module.0);

		let (app_icon, owns_icon) = match icon::create_app_icon() {
			Some(icon) => (icon, true),
			None => (
				LoadIconW(None, IDI_APPLICATION)
				. map_err(|error| format!("Could not load a tray icon: {error}"))?,
				false,
			),
		};

		let class_name = w!("TaskViewHotCorner.HiddenWindow");
		let window_class = WNDCLASSEXW {
			cbSize: size_of::<WNDCLASSEXW>() as u32,
			lpfnWndProc: Some(window_proc),
			hInstance: instance,
			hIcon: app_icon,
			hIconSm: app_icon,
			lpszClassName: class_name,
			..Default::default()
		};

		if RegisterClassExW(&window_class) == 0 {
			if owns_icon {
				let _ = DestroyIcon(app_icon);
			}
			return Err(format!(
				"Could not register the window class (Win32 error {}).",
				GetLastError().0
			));
		}

		let app = Box::new(App::new(config.clone(), app_icon, owns_icon, instance));
		let app_pointer = Box::into_raw(app);

		let window = CreateWindowExW(
			WINDOW_EX_STYLE::default(),
			class_name,
			w!("Task View Hot Corner"),
			WS_POPUP,
			0,
			0,
			0,
			0,
			None,
			None,
			Some(instance),
			Some(app_pointer as *const c_void),
		);

		let window = match window {
			Ok(window) if !window.is_invalid() => window,
			_ => {
				let app = Box::from_raw(app_pointer);
				let message = (
					app
					. startup_error
					. clone()
					. unwrap_or_else(|| "Could not create the background window.".to_string())
				);
				return Err(message);
			}
		};

		#[cfg(debug_assertions)]
		eprintln!(
			"Task View Hot Corner running (dwell {} ms, corner {} px at 96 DPI).",
			config.delay.as_millis(),
			config.corner_px
		);

		let mut message = MSG::default();
		let mut loop_result = Ok(());

		loop {
			let result = GetMessageW(&mut message, None, 0, 0);
			if result.0 == -1 {
				loop_result = Err(format!(
					"The message loop failed (Win32 error {}).",
					GetLastError().0
				));
				break;
			}
			if result.0 == 0 {
				break;
			}

			let _ = TranslateMessage(&message);
			DispatchMessageW(&message);
		}

		// Normally the window was already destroyed by the tray menu. Keep the
		// cleanup resilient if the loop ended for another reason.
		let mut app = Box::from_raw(app_pointer);
		app.remove_tray();
		if !window.is_invalid() {
			let _ = DestroyWindow(window);
		}
		drop(app); // Destroys the icon if we own it.

		loop_result
	}
}

struct App {
	hwnd: HWND,
	hinstance: HINSTANCE,
	icon: HICON,
	owns_icon: bool,
	tray_added: bool,
	taskbar_created_message: u32,
	corner_px: u32,
	detector: Detector,
	tooltip: String,
	startup_error: Option<String>,
	mouse_hook: Option<HHOOK>,
	desktop_controller: Option<VirtualDesktopController>,
	hot_corner_paused: bool,
	wheel_accumulator: i32,
	last_wheel_at: Option<Instant>,
}

impl App {
	fn new(config: Config, icon: HICON, owns_icon: bool, hinstance: HINSTANCE) -> Self {
		task_view::set_title(&config.task_view_title);

		let tooltip = format!(
			"Task View Hot Corner - {} ms dwell - right-click for menu",
			config.delay.as_millis()
		);

		Self {
			hwnd: HWND::default(),
			hinstance,
			icon,
			owns_icon,
			tray_added: false,
			taskbar_created_message: 0,
			corner_px: config.corner_px,
			detector: Detector::new(config.delay, config.cooldown),
			tooltip,
			startup_error: None,
			mouse_hook: None,
			desktop_controller: None,
			hot_corner_paused: false,
			wheel_accumulator: 0,
			last_wheel_at: None,
		}
	}

	fn on_create(&mut self, hwnd: HWND) -> Result<(), String> {
		self.hwnd = hwnd;
		self.taskbar_created_message = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };

		self.add_tray()?;

		if unsafe { SetTimer(Some(hwnd), TIMER_ID, TICK_MS, None) } == 0 {
			self.remove_tray();
			return Err(format!(
				"Could not start the hover timer (Win32 error {}).",
				unsafe { GetLastError().0 }
			));
		}

		// Task View scroll-to-switch-desktop support. The COM interface layout
		// used here is for Windows 11 24H2+; do not install the hook on other
		// builds.
		if virtual_desktop::is_supported() {
			HOOK_WINDOW.store(hwnd.0 as isize, Ordering::Relaxed);
			match unsafe {
				SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), Some(self.hinstance), 0)
			} {
				Ok(hook) => self.mouse_hook = Some(hook),
				Err(_error) => {
					HOOK_WINDOW.store(0, Ordering::Relaxed);
					#[cfg(debug_assertions)]
					eprintln!("Could not install the Task View mouse hook: {_error}");
				}
			}
		}

		// If the pointer already happens to be in a corner, do not surprise the
		// user by opening Task View immediately. Require it to leave first.
		self.detector
			.reprime(cursor_in_hot_corner(self.corner_px), Instant::now());
		Ok(())
	}

	fn base_tray_data(&self) -> NOTIFYICONDATAW {
		let mut data = NOTIFYICONDATAW {
			cbSize: size_of::<NOTIFYICONDATAW>() as u32,
			hWnd: self.hwnd,
			uID: TRAY_UID,
			..Default::default()
		};

		let units: Vec<u16> = (
			self
			. tooltip
			. encode_utf16()
			. take(data.szTip.len().saturating_sub(1))
			. collect()
		);
		data.szTip[..units.len()].copy_from_slice(&units);
		data
	}

	fn add_tray(&mut self) -> Result<(), String> {
		let mut data = self.base_tray_data();
		data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
		data.uCallbackMessage = WM_TRAY;
		data.hIcon = self.icon;

		if unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
			self.tray_added = true;
			Ok(())
		} else {
			Err(format!(
				"Could not add the tray icon (Win32 error {}).",
				unsafe { GetLastError().0 }
			))
		}
	}

	fn remove_tray(&mut self) {
		if !self.tray_added {
			return;
		}
		let data = self.base_tray_data();
		unsafe {
			let _ = Shell_NotifyIconW(NIM_DELETE, &data);
		}
		self.tray_added = false;
	}

	/// Explorer restarted and recreated the notification area. Our icon is
	/// gone, so put it back.
	fn remove_hook(&mut self) {
		if let Some(hook) = self.mouse_hook.take() {
			unsafe {
				let _ = UnhookWindowsHookEx(hook);
			}
		}
		HOOK_WINDOW.store(0, Ordering::Relaxed);
	}

	/// Explorer restarted and recreated the notification area. Our icon is
	/// gone, so put it back.
	fn on_taskbar_created(&mut self) {
		let data = self.base_tray_data();
		unsafe {
			let _ = Shell_NotifyIconW(NIM_DELETE, &data);
		}
		self.tray_added = false;
		let _ = self.add_tray();

		#[cfg(debug_assertions)]
		eprintln!("Explorer restarted; tray icon re-added.");
	}

	fn on_display_change(&mut self) {
		// Monitor handles and coordinates may have changed. The detector only
		// stores timing state, so re-priming is enough; every tick re-queries
		// the monitor under the cursor.
		self.detector
		. reprime(cursor_in_hot_corner(self.corner_px), Instant::now());

		#[cfg(debug_assertions)]
		eprintln!("Display configuration changed.");
	}

	fn on_desktop_scroll(&mut self, delta: i32) {
		if delta == 0 || !task_view::is_task_view_foreground() {
			return;
		}

		let now = Instant::now();
		if self.last_wheel_at.is_none_or(|last| {
			now.saturating_duration_since(last) > Duration::from_millis(250)
		}) {
			self.wheel_accumulator = 0;
		}
		self.last_wheel_at = Some(now);
		self.wheel_accumulator = self.wheel_accumulator.saturating_add(delta);

		// Wheel up goes to the previous desktop, wheel down to the next.
		while self.wheel_accumulator >= WHEEL_DELTA as i32 {
			self.wheel_accumulator -= WHEEL_DELTA as i32;
			if !self.switch_desktop(-1) {
				self.wheel_accumulator = 0;
				break;
			}
		}
		while self.wheel_accumulator <= -(WHEEL_DELTA as i32) {
			self.wheel_accumulator += WHEEL_DELTA as i32;
			if !self.switch_desktop(1) {
				self.wheel_accumulator = 0;
				break;
			}
		}
	}

	fn switch_desktop(&mut self, offset: i32) -> bool {
		if self.desktop_controller.is_none() {
			match VirtualDesktopController::new() {
				Ok(controller) => self.desktop_controller = Some(controller),
				Err(_error) => {
					#[cfg(debug_assertions)]
					eprintln!("Could not initialize virtual desktop access: {_error}");
					return false;
				}
			}
		}

		match (
			self
			. desktop_controller
			. as_mut()
			. expect("controller was just created")
			. switch_by_offset(offset)
		) {
			Ok(()) => {
				#[cfg(debug_assertions)]
				eprintln!("Switched virtual desktop by {offset}.");
				true
			}
			Err(_error) => {
				#[cfg(debug_assertions)]
				eprintln!("Could not switch virtual desktop: {_error}");
				self.desktop_controller = None;
				false
			}
		}
	}

	fn on_tick(&mut self) {
		if self.hot_corner_paused {
			return;
		}

		let inside = cursor_in_hot_corner(self.corner_px) && !mouse_buttons_down();

		if self.detector.tick(inside, Instant::now()) {
			if unsafe { send_win_tab() } {
				#[cfg(debug_assertions)]
				eprintln!("Task View opened.");
			} else {
				#[cfg(debug_assertions)]
				eprintln!("Could not synthesize Win+Tab.");
			}
		}
	}

	fn on_tray_event(&mut self, lparam: LPARAM) {
		match lparam.0 as u32 {
			WM_RBUTTONUP | WM_CONTEXTMENU => self.show_menu(),
			WM_LBUTTONDBLCLK => unsafe {
				send_win_tab();
			},
			_ => {}
		}
	}

	fn show_menu(&mut self) {
		unsafe {
			let menu = match CreatePopupMenu() {
				Ok(menu) => menu,
				Err(_) => return,
			};

			let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN_TASK_VIEW, w!("Open Task View"));
			let pause_flags = if self.hot_corner_paused {
				MF_STRING | MF_CHECKED
			} else {
				MF_STRING
			};
			let _ = AppendMenuW(
				menu,
				pause_flags,
				MENU_PAUSE_HOT_CORNER,
				w!("Pause hot corner detection"),
			);
			let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
			let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Exit"));
			let _ = SetMenuDefaultItem(menu, MENU_OPEN_TASK_VIEW as u32, 0);

			let mut point = POINT::default();
			let _ = GetCursorPos(&mut point);

			// The foreground-window dance is the documented workaround that
			// lets the popup menu dismiss itself when clicking elsewhere.
			let _ = SetForegroundWindow(self.hwnd);
			let _ = TrackPopupMenu(
				menu,
				TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
				point.x,
				point.y,
				None,
				self.hwnd,
				None,
			);
			let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
			let _ = DestroyMenu(menu);
		}
	}

	fn on_command(&mut self, wparam: WPARAM) {
		match wparam.0 & 0xFFFF {
			MENU_OPEN_TASK_VIEW => unsafe {
				send_win_tab();
			},
			MENU_PAUSE_HOT_CORNER => self.toggle_hot_corner_pause(),
			MENU_EXIT => unsafe {
				let _ = DestroyWindow(self.hwnd);
			},
			_ => {}
		}
	}

	fn toggle_hot_corner_pause(&mut self) {
		self.hot_corner_paused = !self.hot_corner_paused;

		let now = Instant::now();
		if self.hot_corner_paused {
			self.detector.reprime(false, now);
		} else {
			self.detector
				.reprime(cursor_in_hot_corner(self.corner_px), now);
		}

		#[cfg(debug_assertions)]
		eprintln!(
			"Hot corner detection {}.",
			if self.hot_corner_paused {
				"paused"
			} else {
				"resumed"
			}
		);
	}
}

impl Drop for App {
	fn drop(&mut self) {
		self.remove_hook();
		self.remove_tray();
		if self.owns_icon && !self.icon.is_invalid() {
			unsafe {
				let _ = DestroyIcon(self.icon);
			}
		}
	}
}

unsafe extern "system" fn window_proc(
	hwnd: HWND,
	message: u32,
	wparam: WPARAM,
	lparam: LPARAM,
) -> LRESULT {
	match catch_unwind(AssertUnwindSafe(|| unsafe {
		window_proc_inner(hwnd, message, wparam, lparam)
	})) {
		Ok(result) => result,
		Err(_) => {
			#[cfg(debug_assertions)]
			eprintln!("Panic inside the window procedure.");
			unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
		}
	}
}

unsafe fn window_proc_inner(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
	unsafe {
		if message == WM_NCCREATE {
			let create = &*(lparam.0 as *const CREATESTRUCTW);
			let app = create.lpCreateParams as *mut App;
			SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as isize);
			return DefWindowProcW(hwnd, message, wparam, lparam);
		}

		let app_pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
		if app_pointer.is_null() {
			return DefWindowProcW(hwnd, message, wparam, lparam);
		}
		let app = &mut *app_pointer;

		if app.taskbar_created_message != 0 && message == app.taskbar_created_message {
			app.on_taskbar_created();
			return LRESULT(0);
		}

		match message {
			WM_CREATE => match app.on_create(hwnd) {
				Ok(()) => LRESULT(0),
				Err(error) => {
					app.startup_error = Some(error);
					LRESULT(-1)
				}
			},
			WM_TIMER => {
				if wparam.0 == TIMER_ID {
					app.on_tick();
				}
				LRESULT(0)
			}
			WM_DESKTOP_SCROLL => {
				app.on_desktop_scroll(wparam.0 as i32);
				LRESULT(0)
			}
			WM_DISPLAYCHANGE => {
				app.on_display_change();
				LRESULT(0)
			}
			WM_COMMAND => {
				app.on_command(wparam);
				LRESULT(0)
			}
			WM_TRAY => {
				app.on_tray_event(lparam);
				LRESULT(0)
			}
			WM_CLOSE => {
				let _ = DestroyWindow(hwnd);
				LRESULT(0)
			}
			WM_DESTROY => {
				app.remove_hook();
				app.remove_tray();
				PostQuitMessage(0);
				LRESULT(0)
			}
			WM_NCDESTROY => {
				SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
				DefWindowProcW(hwnd, message, wparam, lparam)
			}
			_ => DefWindowProcW(hwnd, message, wparam, lparam),
		}
	}
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
	if code == HC_ACTION as i32 && wparam.0 as u32 == WM_MOUSEWHEEL {
		let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
		let delta = ((info.mouseData >> 16) & 0xFFFF) as u16 as i16 as i32;

		if delta != 0 && task_view::is_task_view_foreground() {
			let target = HOOK_WINDOW.load(Ordering::Relaxed);
			if target != 0 {
				let posted = unsafe {
					PostMessageW(
						Some(HWND(target as *mut c_void)),
						WM_DESKTOP_SCROLL,
						WPARAM(delta as usize),
						LPARAM(0),
					)
				};
				if posted.is_ok() {
					return LRESULT(1);
				}
			}
		}
	}

	unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn cursor_is_visible() -> bool {
	let mut info = CURSORINFO {
		cbSize: size_of::<CURSORINFO>() as u32,
		..Default::default()
	};

	unsafe {
		if GetCursorInfo(&mut info).is_err() {
			return false;
		}
	}

	let flags = info.flags.0;
	(flags & CURSOR_SHOWING.0) != 0 && (flags & CURSOR_SUPPRESSED.0) == 0
}

/// Checks the monitor under the cursor right now. This is what makes monitor
/// hot-plugging safe: no monitor handle or monitor list is cached.
fn cursor_in_hot_corner(base_pixels: u32) -> bool {
	if !cursor_is_visible() {
		return false;
	}

	unsafe {
		let mut point = POINT::default();
		if GetCursorPos(&mut point).is_err() {
			return false;
		}

		let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
		if monitor.is_invalid() {
			return false;
		}

		let mut info = MONITORINFO {
			cbSize: size_of::<MONITORINFO>() as u32,
			..Default::default()
		};
		if !GetMonitorInfoW(monitor, &mut info).as_bool() {
			return false;
		}

		let size = scaled_corner_size(base_pixels, monitor_dpi(monitor));
		in_top_left_corner(
			MonitorRect {
				left: info.rcMonitor.left,
				top: info.rcMonitor.top,
				right: info.rcMonitor.right,
				bottom: info.rcMonitor.bottom,
			},
			point.x,
			point.y,
			size,
		)
	}
}

fn monitor_dpi(monitor: HMONITOR) -> u32 {
	unsafe {
		let mut dpi_x = 96;
		let mut dpi_y = 96;
		if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() && dpi_x > 0
		{
			dpi_x
		} else {
			96
		}
	}
}

fn scaled_corner_size(base_pixels: u32, dpi: u32) -> i32 {
	let scaled = (base_pixels as u64 * dpi as u64 + 48) / 96;
	scaled.clamp(1, 64) as i32
}

fn mouse_buttons_down() -> bool {
	[VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
	. into_iter()
	. any(|key| unsafe { GetAsyncKeyState(key.0 as i32) < 0 })
}

/// Presses Win+Tab, which opens (or closes) Task View.
unsafe fn send_win_tab() -> bool {
	unsafe {
		fn key(virtual_key: VIRTUAL_KEY, key_up: bool) -> INPUT {
			INPUT {
				r#type: INPUT_KEYBOARD,
				Anonymous: INPUT_0 {
					ki: KEYBDINPUT {
						wVk: virtual_key,
						wScan: 0,
						dwFlags: if key_up {
							KEYEVENTF_KEYUP
						} else {
							KEYBD_EVENT_FLAGS(0)
						},
						time: 0,
						dwExtraInfo: 0,
					},
				},
			}
		}

		let inputs = [
			key(VK_LWIN, false),
			key(VK_TAB, false),
			key(VK_TAB, true),
			key(VK_LWIN, true),
		];

		SendInput(&inputs, size_of::<INPUT>() as i32) == inputs.len() as u32
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn corner_size_scales_with_dpi() {
		assert_eq!(scaled_corner_size(4, 96), 4);
		assert_eq!(scaled_corner_size(4, 144), 6);
		assert_eq!(scaled_corner_size(4, 192), 8);
		assert_eq!(scaled_corner_size(4, 0), 1);
		assert_eq!(scaled_corner_size(0, 96), 1);
	}
}
