#![allow(clippy::missing_safety_doc)]
#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;

use musir_core::{
    cognitive_edit_distance, compute_invariants, CogDistConfig, EventNote, MusicalLanguage,
    MusicalSet,
};
use musir_gml::{analyze_and_encode, viz as gml_viz, Gml};
use musir_mll::ast::MllEncodeConfig;
use musir_mll::{encode_mll_with_config, Mll};
use musir_musicxml::MusicXml;
use musir_sbml::SbmlLde;
use musir_wsnl::Wsnl;

static VERSION_CSTR: &[u8] = b"1.0.0\0";

unsafe fn cstr_to_str<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(p) }.to_str().ok()
}

fn string_to_cptr(s: String) -> *mut c_char {
    match CString::new(s) {
        Ok(cs) => cs.into_raw(),
        Err(_) => ptr::null_mut(),
    }
}

fn decode_by_fmt(fmt: &str, src: &str) -> Result<MusicalSet, String> {
    match fmt.to_ascii_lowercase().as_str() {
        "wsnl" => Wsnl::decode(src).map_err(|d| format!("{d:?}")),
        "sbml" | "sbml-lde" => SbmlLde::decode(src).map_err(|d| format!("{d:?}")),
        "mll" | "mll_abs" | "mll_rel" => Mll::decode(src).map_err(|d| format!("{d:?}")),
        "gml" => Gml::decode(src).map_err(|d| format!("{d:?}")),
        "musicxml" | "xml" => MusicXml::decode(src).map_err(|d| format!("{d:?}")),
        _ => Err(format!("unsupported format '{fmt}'")),
    }
}

fn encode_by_fmt(fmt: &str, m_set: &MusicalSet) -> Result<String, String> {
    match fmt.to_ascii_lowercase().as_str() {
        "wsnl" => Wsnl::encode(m_set).map_err(|d| format!("{d:?}")),
        "sbml" | "sbml-lde" => SbmlLde::encode(m_set).map_err(|d| format!("{d:?}")),
        "mll" | "mll_abs" => Mll::encode(m_set).map_err(|d| format!("{d:?}")),
        "mll_rel" => {
            let cfg = MllEncodeConfig {
                relative: true,
                ..MllEncodeConfig::default()
            };
            encode_mll_with_config(m_set, &cfg).map_err(|d| format!("{d:?}"))
        }
        "gml" => Gml::encode(m_set).map_err(|d| format!("{d:?}")),
        "musicxml" | "xml" => MusicXml::encode(m_set).map_err(|d| format!("{d:?}")),
        _ => Err(format!("unsupported format '{fmt}'")),
    }
}

#[no_mangle]
pub extern "C" fn musir_version() -> *const c_char {
    VERSION_CSTR.as_ptr().cast::<c_char>()
}

#[no_mangle]
pub unsafe extern "C" fn musir_convert_text(
    in_fmt: *const c_char,
    out_fmt: *const c_char,
    input_utf8: *const c_char,
) -> *mut c_char {
    let (Some(ifmt), Some(ofmt), Some(src)) = (
        unsafe { cstr_to_str(in_fmt) },
        unsafe { cstr_to_str(out_fmt) },
        unsafe { cstr_to_str(input_utf8) },
    ) else {
        return ptr::null_mut();
    };
    let Ok(ir) = decode_by_fmt(ifmt, src) else {
        return ptr::null_mut();
    };
    let Ok(text) = encode_by_fmt(ofmt, &ir) else {
        return ptr::null_mut();
    };
    string_to_cptr(text)
}

#[no_mangle]
pub unsafe extern "C" fn musir_render_gml_svg(
    in_fmt: *const c_char,
    input_utf8: *const c_char,
) -> *mut c_char {
    let (Some(ifmt), Some(src)) = (
        unsafe { cstr_to_str(in_fmt) },
        unsafe { cstr_to_str(input_utf8) },
    ) else {
        return ptr::null_mut();
    };
    let Ok(ir) = decode_by_fmt(ifmt, src) else {
        return ptr::null_mut();
    };
    let (score, _, _) = analyze_and_encode(&ir);
    string_to_cptr(gml_viz::render_svg(&score))
}

#[no_mangle]
pub unsafe extern "C" fn musir_cognitive_distance(
    fmt_a: *const c_char,
    src_a: *const c_char,
    fmt_b: *const c_char,
    src_b: *const c_char,
) -> f64 {
    let (Some(fa), Some(sa), Some(fb), Some(sb)) = (
        unsafe { cstr_to_str(fmt_a) },
        unsafe { cstr_to_str(src_a) },
        unsafe { cstr_to_str(fmt_b) },
        unsafe { cstr_to_str(src_b) },
    ) else {
        return -1.0;
    };
    let (Ok(ir_a), Ok(ir_b)) = (decode_by_fmt(fa, sa), decode_by_fmt(fb, sb)) else {
        return -1.0;
    };
    let ev_a: Vec<EventNote> = ir_a.norm_song().into_iter().cloned().collect();
    let ev_b: Vec<EventNote> = ir_b.norm_song().into_iter().cloned().collect();
    let inv_a = compute_invariants(&ev_a, Some(&ir_a), 5);
    let inv_b = compute_invariants(&ev_b, Some(&ir_b), 5);
    cognitive_edit_distance(&inv_a, &inv_b, &CogDistConfig::default())
}

#[no_mangle]
pub unsafe extern "C" fn musir_free_string(ptr_str: *mut c_char) {
    if !ptr_str.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr_str);
        }
    }
}
