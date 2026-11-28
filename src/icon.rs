use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;

use windows::Win32::Foundation::TRUE;
use windows::Win32::Graphics::Gdi::{
	BI_BITFIELDS, BITMAPINFO, BITMAPV5HEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
	DeleteObject, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

const SIZE: usize = 32;

/// Draws a small blue "two windows" glyph and turns it into an HICON.
///
/// The icon is generated at runtime so the executable has no external asset
/// dependencies and stays portable as a single file.
pub fn create_app_icon() -> Option<HICON> {
	unsafe { create_inner() }
}

unsafe fn create_inner() -> Option<HICON> {
	unsafe {
		let pixels = render();
		let mask = build_mask(&pixels);

		let header = BITMAPV5HEADER {
			bV5Size: size_of::<BITMAPV5HEADER>() as u32,
			bV5Width: SIZE as i32,
			bV5Height: -(SIZE as i32), // top-down rows
			bV5Planes: 1,
			bV5BitCount: 32,
			bV5Compression: BI_BITFIELDS,
			bV5RedMask: 0x00FF_0000,
			bV5GreenMask: 0x0000_FF00,
			bV5BlueMask: 0x0000_00FF,
			bV5AlphaMask: 0xFF00_0000,
			bV5CSType: 0x5769_6E20, // LCS_WINDOWS_COLOR_SPACE ("Win ")
			..Default::default()
		};

		let mut bits: *mut c_void = null_mut();
		let color = (
			CreateDIBSection(
				None,
				&header as *const BITMAPV5HEADER as *const BITMAPINFO,
				DIB_RGB_COLORS,
				&mut bits,
				None,
				0,
			)
			. ok()?
		);

		if color.is_invalid() || bits.is_null() {
			if !color.is_invalid() {
				let _ = DeleteObject(HGDIOBJ(color.0));
			}
			return None;
		}

		std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());

		let mask_bitmap = CreateBitmap(SIZE as i32, SIZE as i32, 1, 1, Some(mask.as_ptr().cast()));
		if mask_bitmap.is_invalid() {
			let _ = DeleteObject(HGDIOBJ(color.0));
			return None;
		}

		let icon_info = ICONINFO {
			fIcon: TRUE,
			xHotspot: 0,
			yHotspot: 0,
			hbmMask: mask_bitmap,
			hbmColor: color,
		};
		let icon = CreateIconIndirect(&icon_info).ok();

		let _ = DeleteObject(HGDIOBJ(color.0));
		let _ = DeleteObject(HGDIOBJ(mask_bitmap.0));
		icon
	}
}

/// 1 bit per pixel transparency mask, bottom-up, padded to 32-bit rows.
fn build_mask(pixels: &[u8]) -> Vec<u8> {
	let stride = SIZE.div_ceil(32) * 4;
	let mut mask = vec![0u8; stride * SIZE];

	for y in 0..SIZE {
		let row = SIZE - 1 - y; // CreateBitmap expects bottom-up data
		for x in 0..SIZE {
			let alpha = pixels[(y * SIZE + x) * 4 + 3];
			if alpha < 128 {
				// 1 means "let the background through", i.e. transparent.
				mask[row * stride + x / 8] |= 1 << (7 - (x % 8));
			}
		}
	}
	mask
}

#[derive(Clone, Copy, Default)]
struct Premultiplied {
	r: f32,
	g: f32,
	b: f32,
	a: f32,
}

fn over(dst: &mut Premultiplied, r: f32, g: f32, b: f32, a: f32) {
	let inverse = 1.0 - a;
	dst.r = r * a + dst.r * inverse;
	dst.g = g * a + dst.g * inverse;
	dst.b = b * a + dst.b * inverse;
	dst.a = a + dst.a * inverse;
}

fn inside_rounded_rect(
	px: f32,
	py: f32,
	left: f32,
	top: f32,
	right: f32,
	bottom: f32,
	radius: f32,
) -> bool {
	let closest_x = px.clamp(left + radius, right - radius);
	let closest_y = py.clamp(top + radius, bottom - radius);
	let dx = px - closest_x;
	let dy = py - closest_y;
	dx * dx + dy * dy <= radius * radius
}

fn render() -> Vec<u8> {
	const SUPERSAMPLE: usize = 8;
	const SAMPLES: f32 = (SUPERSAMPLE * SUPERSAMPLE) as f32;

	let mut output = vec![0u8; SIZE * SIZE * 4];

	for y in 0..SIZE {
		for x in 0..SIZE {
			let mut accumulated = Premultiplied::default();

			for sample_y in 0..SUPERSAMPLE {
				for sample_x in 0..SUPERSAMPLE {
					let px = x as f32 + (sample_x as f32 + 0.5) / SUPERSAMPLE as f32;
					let py = y as f32 + (sample_y as f32 + 0.5) / SUPERSAMPLE as f32;
					let mut color = Premultiplied::default();

					// Rounded blue background with a subtle vertical gradient.
					if inside_rounded_rect(px, py, 1.5, 1.5, 30.5, 30.5, 7.0) {
						let t = ((py - 1.5) / 29.0).clamp(0.0, 1.0);
						let r = 0.18 + (0.00 - 0.18) * t;
						let g = 0.56 + (0.40 - 0.56) * t;
						let b = 0.91 + (0.72 - 0.91) * t;
						over(&mut color, r, g, b, 1.0);
					}

					// Back window.
					if inside_rounded_rect(px, py, 8.0, 7.0, 22.5, 20.5, 1.7) {
						over(&mut color, 1.0, 1.0, 1.0, 0.62);
					}

					// Front window, overlapping the back one like Task View.
					if inside_rounded_rect(px, py, 11.5, 11.5, 25.0, 25.0, 1.7) {
						over(&mut color, 1.0, 1.0, 1.0, 1.0);
					}

					accumulated.r += color.r;
					accumulated.g += color.g;
					accumulated.b += color.b;
					accumulated.a += color.a;
				}
			}

			let index = (y * SIZE + x) * 4;
			output[index] = to_byte(accumulated.b / SAMPLES);
			output[index + 1] = to_byte(accumulated.g / SAMPLES);
			output[index + 2] = to_byte(accumulated.r / SAMPLES);
			output[index + 3] = to_byte(accumulated.a / SAMPLES);
		}
	}

	output
}

fn to_byte(value: f32) -> u8 {
	(value * 255.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn icon_has_transparent_corners_and_an_opaque_center() {
		let pixels = render();
		assert_eq!(pixels.len(), SIZE * SIZE * 4);
		assert_eq!(pixels[3], 0); // top-left corner
		let center = ((SIZE / 2) * SIZE + SIZE / 2) * 4;
		assert_eq!(pixels[center + 3], 255);
	}

	#[test]
	fn mask_marks_transparent_pixels() {
		let pixels = render();
		let mask = build_mask(&pixels);
		assert_eq!(mask.len(), SIZE * SIZE / 8);
		// Top-left pixel of the icon is transparent; bottom-up row 31.
		assert_eq!(mask[(SIZE - 1) * 4] & 0x80, 0x80);
	}
}
