// SPDX-License-Identifier: AGPL-3.0-or-later
//! A raw C ABI for the browser harness, so the spike needs no wasm-bindgen. Each wasm build
//! enables one engine feature; a build with none only parses the input (the size baseline).

use crate::Engine;
use std::cell::RefCell;

thread_local! {
    static ENGINE: RefCell<Option<Box<dyn Engine>>> = const { RefCell::new(None) };
    static OUT: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

fn compiled() -> &'static str {
    if cfg!(feature = "parley") {
        "parley"
    } else if cfg!(feature = "parley-shy") {
        "parley-shy"
    } else if cfg!(feature = "parley-827") {
        "parley-827"
    } else if cfg!(feature = "cosmic") {
        "cosmic"
    } else {
        "rb"
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn s2_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` and `len` come from `s2_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn s2_free(ptr: *mut u8, len: usize) {
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len) });
}

#[unsafe(no_mangle)]
pub extern "C" fn s2_init() -> u32 {
    ENGINE.with(|e| *e.borrow_mut() = crate::new_engine(compiled()));
    ENGINE.with(|e| u32::from(e.borrow().is_some()))
}

/// Takes ownership of the buffer.
/// # Safety
/// `ptr` and `len` come from `s2_alloc` and hold the font bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn s2_add_font(ptr: *mut u8, len: usize) -> i32 {
    let bytes = unsafe { Vec::from_raw_parts(ptr, len, len) };
    ENGINE.with(|e| match e.borrow_mut().as_mut() {
        Some(engine) => engine.add_font(bytes) as i32,
        None => -1,
    })
}

/// Lays out a JSON array of frames; returns the number of f32 written, or -1.
/// # Safety
/// `ptr` and `len` describe readable memory holding UTF-8 JSON.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn s2_layout(ptr: *const u8, len: usize) -> i32 {
    let json = unsafe { std::slice::from_raw_parts(ptr, len) };
    ENGINE.with(|e| {
        OUT.with(|out| {
            let mut out = out.borrow_mut();
            match e.borrow_mut().as_mut() {
                Some(engine) => match crate::lay_out_json(engine.as_mut(), json, &mut out) {
                    Ok(()) => out.len() as i32,
                    Err(_) => -1,
                },
                None => {
                    // Baseline: parse only.
                    let parsed: Result<Vec<crate::Element>, _> = serde_json::from_slice(json);
                    out.clear();
                    out.push(parsed.map_or(-1.0, |v| v.len() as f32));
                    1
                }
            }
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn s2_out_ptr() -> *const f32 {
    OUT.with(|out| out.borrow().as_ptr())
}
