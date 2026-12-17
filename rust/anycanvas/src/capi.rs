//! The C face: include/anycanvas/anycanvas.h, which says what each function does.
//!
//! The pointers are the caller's promise throughout: what the header names, valid for the call.
#![allow(clippy::missing_safety_doc)]

use core::ffi::{c_char, c_int, c_void};

use crate::{Color, DrawList, Svg, looks_like_svg};

#[repr(C)]
pub struct AcDrawList {
    words: *const f32,
    word_count: i32,
    strings: *const *const c_char,
    string_count: i32,
}

/// A draw list with its string table as C reads it.
pub struct AcList {
    list: DrawList,
    strings: Vec<*const c_char>,
}

/// # Safety
/// `data` is null or `len` readable bytes.
unsafe fn bytes<'a>(data: *const c_void, len: usize) -> &'a [u8] {
    if data.is_null() { &[] } else { unsafe { core::slice::from_raw_parts(data.cast(), len) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_looks_like_svg(data: *const c_void, len: usize) -> c_int {
    looks_like_svg(unsafe { bytes(data, len) }) as c_int
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_svg_parse(data: *const c_void, len: usize) -> *mut Svg {
    Svg::parse(unsafe { bytes(data, len) }).map_or(core::ptr::null_mut(), |svg| Box::into_raw(Box::new(svg)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_svg_free(svg: *mut Svg) {
    if !svg.is_null() {
        drop(unsafe { Box::from_raw(svg) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_svg_size(svg: *const Svg, width: *mut f32, height: *mut f32) {
    unsafe { (*width, *height) = (*svg).size() };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_svg_draw(svg: *const Svg, width: f32, height: f32, tint: *const f32, out: *mut AcDrawList) -> *mut AcList {
    let tint = unsafe { tint.cast::<[f32; 4]>().as_ref() }.map(|&[r, g, b, a]| Color { r, g, b, a });
    let mut list = DrawList::new();
    unsafe { &*svg }.draw(&mut list, width, height, tint);
    let strings = list.strings().iter().map(|s| s.as_ptr()).collect();
    let owner = Box::new(AcList { list, strings });
    let view = AcDrawList {
        words: owner.list.words().as_ptr(),
        word_count: owner.list.words().len() as i32,
        strings: owner.strings.as_ptr(),
        string_count: owner.strings.len() as i32,
    };
    unsafe { out.write(view) };
    Box::into_raw(owner)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ac_list_free(list: *mut AcList) {
    if !list.is_null() {
        drop(unsafe { Box::from_raw(list) });
    }
}
