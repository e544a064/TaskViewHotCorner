//! Minimal, dependency-free access to the undocumented virtual desktop COM
//! service used by Explorer on Windows 11.
//!
//! The ABI below matches the Windows 11 24H2/25H2 layout used by
//! VirtualDesktopAccessor. Only the vtable entries we need are named; the
//! unused entries are pointer-sized placeholders so the slot offsets stay
//! correct.

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::{GUID, HRESULT, IUnknown, Interface};
use windows::Win32::System::Com::{
	CLSCTX_LOCAL_SERVER, CO_MTA_USAGE_COOKIE, CoCreateInstance, CoIncrementMTAUsage,
};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Wdk::System::SystemServices::RtlGetVersion;

const CLSID_IMMERSIVE_SHELL: GUID = GUID {
	data1: 0xC2F0_3A33,
	data2: 0x21F5,
	data3: 0x47FA,
	data4: [0xB4, 0xBB, 0x15, 0x63, 0x62, 0xA2, 0xF2, 0x39],
};

const CLSID_VIRTUAL_DESKTOP_MANAGER_INTERNAL: GUID = GUID {
	data1: 0xC5E0_CDCA,
	data2: 0x7B6E,
	data3: 0x41B2,
	data4: [0x9F, 0xC4, 0xD9, 0x39, 0x75, 0xCC, 0x46, 0x7B],
};

const IID_SERVICE_PROVIDER: GUID = GUID {
	data1: 0x6D51_40C1,
	data2: 0x7436,
	data3: 0x11CE,
	data4: [0x80, 0x34, 0x00, 0xAA, 0x00, 0x60, 0x09, 0xFA],
};

const IID_VIRTUAL_DESKTOP_MANAGER_INTERNAL: GUID = GUID {
	data1: 0x53F5_CA0B,
	data2: 0x158F,
	data3: 0x4124,
	data4: [0x90, 0x0C, 0x05, 0x71, 0x58, 0x06, 0x0B, 0x27],
};

/// The internal interface layout used here is the Windows 11 24H2/25H2 one.
/// Future builds are disabled until their ABI has been verified.
pub fn is_supported() -> bool {
	let mut version = OSVERSIONINFOW {
		dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
		..Default::default()
	};

	let status = unsafe { RtlGetVersion(&mut version) };
	status.0 == 0
	&& version.dwMajorVersion == 10
	&& (26100..27000).contains(&version.dwBuildNumber)
}

const IID_VIRTUAL_DESKTOP: GUID = GUID {
	data1: 0x3F07_F4BE,
	data2: 0xB107,
	data3: 0x441A,
	data4: [0xAF, 0x0F, 0x39, 0xD8, 0x25, 0x29, 0x07, 0x2C],
};

type QueryInterfaceFn =
	unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
type AddRefFn = unsafe extern "system" fn(*mut c_void) -> u32;
type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
type QueryServiceFn =
	unsafe extern "system" fn(*mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
type GetDesktopCountFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT;
type GetCurrentDesktopFn =
	unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
type GetDesktopsFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
type SwitchDesktopFn = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
type GetDesktopIdFn = unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT;
type GetObjectCountFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT;
type GetObjectAtFn =
	unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT;

#[repr(C)]
struct IUnknownVtbl {
	query_interface: QueryInterfaceFn,
	add_ref: AddRefFn,
	release: ReleaseFn,
}

#[repr(C)]
struct IServiceProviderVtbl {
	query_interface: QueryInterfaceFn,
	add_ref: AddRefFn,
	release: ReleaseFn,
	query_service: QueryServiceFn,
}

#[repr(C)]
struct IVirtualDesktopManagerInternalVtbl {
	query_interface: QueryInterfaceFn,
	add_ref: AddRefFn,
	release: ReleaseFn,
	get_desktop_count: GetDesktopCountFn,
	_move_view_to_desktop: *const c_void,
	_can_move_view_between_desktops: *const c_void,
	get_current_desktop: GetCurrentDesktopFn,
	get_desktops: GetDesktopsFn,
	_get_adjacent_desktop: *const c_void,
	switch_desktop: SwitchDesktopFn,
}

#[repr(C)]
struct IObjectArrayVtbl {
	query_interface: QueryInterfaceFn,
	add_ref: AddRefFn,
	release: ReleaseFn,
	get_count: GetObjectCountFn,
	get_at: GetObjectAtFn,
}

#[repr(C)]
struct IVirtualDesktopVtbl {
	query_interface: QueryInterfaceFn,
	add_ref: AddRefFn,
	release: ReleaseFn,
	_is_view_visible: *const c_void,
	get_id: GetDesktopIdFn,
}

/// A single owned COM interface pointer.
struct ComPtr {
	ptr: *mut c_void,
}

impl ComPtr {
	unsafe fn from_raw(ptr: *mut c_void) -> Self {
		Self { ptr }
	}

}

impl Drop for ComPtr {
	fn drop(&mut self) {
		if self.ptr.is_null() {
			return;
		}

		unsafe {
			let vtbl = *(self.ptr as *mut *const IUnknownVtbl);
			((*vtbl).release)(self.ptr);
		}
	}
}

fn check(hr: HRESULT, operation: &str) -> Result<(), String> {
	if hr.is_ok() {
		Ok(())
	} else {
		Err(format!(
			"{operation} failed with HRESULT 0x{:08X}",
			hr.0 as u32
		))
	}
}

unsafe fn desktop_id(desktop: *mut c_void) -> Result<GUID, String> {
	if desktop.is_null() {
		return Err("Desktop pointer is null".to_string());
	}

	unsafe {
		let vtbl = *(desktop as *mut *const IVirtualDesktopVtbl);
		let mut id = GUID::default();
		check(((*vtbl).get_id)(desktop, &mut id), "IVirtualDesktop::GetId")?;
		Ok(id)
	}
}

struct Connection {
	manager: ComPtr,
	_provider: ComPtr,
}

impl Connection {
	fn connect() -> Result<Self, String> {
		unsafe {
			let shell: IUnknown = (
				CoCreateInstance(&CLSID_IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER)
				. map_err(|error| format!("CoCreateInstance(ImmersiveShell) failed: {error}"))?
			);

			let mut provider_ptr = null_mut();
			let shell_vtbl = *(shell.as_raw() as *mut *const IUnknownVtbl);
			check(
				((*shell_vtbl).query_interface)(
					shell.as_raw(),
					&IID_SERVICE_PROVIDER,
					&mut provider_ptr,
				),
				"QueryInterface(IServiceProvider)",
			)?;
			if provider_ptr.is_null() {
				return Err("QueryInterface(IServiceProvider) returned null".to_string());
			}
			let provider = ComPtr::from_raw(provider_ptr);

			let provider_vtbl = *(provider.ptr as *mut *const IServiceProviderVtbl);
			let mut manager_ptr = null_mut();
			check(
				((*provider_vtbl).query_service)(
					provider.ptr,
					&CLSID_VIRTUAL_DESKTOP_MANAGER_INTERNAL,
					&IID_VIRTUAL_DESKTOP_MANAGER_INTERNAL,
					&mut manager_ptr,
				),
				"QueryService(VirtualDesktopManagerInternal)",
			)?;
			if manager_ptr.is_null() {
				return Err(
					"QueryService(VirtualDesktopManagerInternal) returned null".to_string(),
				);
			}

			Ok(Self {
				manager: ComPtr::from_raw(manager_ptr),
				_provider: provider,
			})
		}
	}

	fn manager_vtbl(&self) -> *const IVirtualDesktopManagerInternalVtbl {
		unsafe { *(self.manager.ptr as *mut *const IVirtualDesktopManagerInternalVtbl) }
	}

	fn current_desktop(&self) -> Result<ComPtr, String> {
		unsafe {
			let mut desktop_ptr = null_mut();
			check(
				((*self.manager_vtbl()).get_current_desktop)(
					self.manager.ptr,
					&mut desktop_ptr,
				),
				"GetCurrentDesktop",
			)?;
			if desktop_ptr.is_null() {
				return Err("GetCurrentDesktop returned null".to_string());
			}
			Ok(ComPtr::from_raw(desktop_ptr))
		}
	}

	fn desktop_count(&self) -> Result<u32, String> {
		unsafe {
			let mut count = 0;
			check(
				((*self.manager_vtbl()).get_desktop_count)(self.manager.ptr, &mut count),
				"GetDesktopCount",
			)?;
			Ok(count)
		}
	}

	fn desktops(&self) -> Result<(ComPtr, u32), String> {
		unsafe {
			let mut array_ptr = null_mut();
			check(
				((*self.manager_vtbl()).get_desktops)(self.manager.ptr, &mut array_ptr),
				"GetDesktops",
			)?;
			if array_ptr.is_null() {
				return Err("GetDesktops returned null".to_string());
			}

			let array = ComPtr::from_raw(array_ptr);
			let vtbl = *(array.ptr as *mut *const IObjectArrayVtbl);
			let mut count = 0;
			check(
				((*vtbl).get_count)(array.ptr, &mut count),
				"IObjectArray::GetCount",
			)?;
			Ok((array, count))
		}
	}

	fn desktop_at(&self, desktops: &ComPtr, index: u32) -> Result<ComPtr, String> {
		unsafe {
			let vtbl = *(desktops.ptr as *mut *const IObjectArrayVtbl);
			let mut desktop_ptr = null_mut();
			check(
				((*vtbl).get_at)(
					desktops.ptr,
					index,
					&IID_VIRTUAL_DESKTOP,
					&mut desktop_ptr,
				),
				"IObjectArray::GetAt",
			)?;
			if desktop_ptr.is_null() {
				return Err(format!("IObjectArray::GetAt({index}) returned null"));
			}
			Ok(ComPtr::from_raw(desktop_ptr))
		}
	}

	fn current_desktop_index(&self) -> Result<u32, String> {
		let current = self.current_desktop()?;
		let current_id = unsafe { desktop_id(current.ptr)? };

		let (desktops, count) = self.desktops()?;
		for index in 0..count {
			let desktop = self.desktop_at(&desktops, index)?;
			let id = unsafe { desktop_id(desktop.ptr)? };
			if id == current_id {
				return Ok(index);
			}
		}

		Err("Current desktop was not found in the desktop list".to_string())
	}

	fn switch_index(&self, index: u32) -> Result<(), String> {
		let (desktops, count) = self.desktops()?;
		if count == 0 {
			return Err("There are no virtual desktops".to_string());
		}

		let index = index % count;
		let desktop = self.desktop_at(&desktops, index)?;
		unsafe {
			check(
				((*self.manager_vtbl()).switch_desktop)(self.manager.ptr, desktop.ptr),
				"SwitchDesktop",
			)
		}
	}

	fn switch_by_offset(&self, offset: i32) -> Result<(), String> {
		let count = self.desktop_count()?;
		if count <= 1 {
			return Ok(());
		}

		let current = self.current_desktop_index()?;
		let target = (current as i64 + offset as i64).rem_euclid(count as i64) as u32;
		self.switch_index(target)
	}
}

pub struct VirtualDesktopController {
	_mta_cookie: CO_MTA_USAGE_COOKIE,
	connection: Option<Connection>,
}

impl VirtualDesktopController {
	pub fn new() -> Result<Self, String> {
		if !is_supported() {
			return Err(
				"Virtual desktop switching requires Windows 11 24H2 (build 26100) or newer."
				. to_string(),
			);
		}

		let cookie = (
			unsafe { CoIncrementMTAUsage() }
			. map_err(|error| format!("Could not initialize COM MTA: {error}"))?
		);
		Ok(Self {
			_mta_cookie: cookie,
			connection: None,
		})
	}

	fn ensure_connection(&mut self) -> Result<(), String> {
		if self.connection.is_none() {
			self.connection = Some(Connection::connect()?);
		}
		Ok(())
	}

	fn with_connection<T>(
		&mut self,
		operation: impl Fn(&Connection) -> Result<T, String>,
	) -> Result<T, String> {
		self.ensure_connection()?;
		let result = operation(self.connection.as_ref().expect("connection exists"));
		if result.is_err() {
			// Explorer may have restarted and invalidated the COM proxies.
			// Reconnect once and retry.
			self.connection = None;
			self.ensure_connection()?;
			return operation(self.connection.as_ref().expect("connection exists"));
		}
		result
	}

	/// Scroll-style switching: offset -1 is the previous desktop, +1 the next.
	/// The index wraps around at either end.
	pub fn switch_by_offset(&mut self, offset: i32) -> Result<(), String> {
		self.with_connection(|connection| connection.switch_by_offset(offset))
	}

	#[allow(dead_code)]
	pub fn desktop_count(&mut self) -> Result<u32, String> {
		self.with_connection(|connection| connection.desktop_count())
	}

	#[allow(dead_code)]
	pub fn current_desktop_index(&mut self) -> Result<u32, String> {
		self.with_connection(|connection| connection.current_desktop_index())
	}
}
