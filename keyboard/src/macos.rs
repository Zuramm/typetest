//! Text Input Sources (Carbon) bindings.

use std::ffi::c_void;

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};

use crate::KeyboardLayout;

type TISInputSourceRef = *const c_void;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyInputSourceCategory: CFStringRef;
    static kTISCategoryKeyboardInputSource: CFStringRef;
    static kTISPropertyInputSourceIsSelectCapable: CFStringRef;
    static kTISPropertyInputSourceID: CFStringRef;
    static kTISPropertyInputSourceLanguages: CFStringRef;

    fn TISCreateInputSourceList(properties: CFDictionaryRef, include_all_installed: u8) -> CFArrayRef;
    fn TISCopyCurrentKeyboardInputSource() -> TISInputSourceRef;
    fn TISGetInputSourceProperty(source: TISInputSourceRef, key: CFStringRef) -> *const c_void;
    fn TISSelectInputSource(source: TISInputSourceRef) -> i32;
}

/// Enabled, selectable keyboard layouts and input modes.
fn enabled_sources() -> Vec<CFType> {
    unsafe {
        let filter = CFDictionary::from_CFType_pairs(&[
            (
                CFString::wrap_under_get_rule(kTISPropertyInputSourceCategory).as_CFType(),
                CFString::wrap_under_get_rule(kTISCategoryKeyboardInputSource).as_CFType(),
            ),
            (
                CFString::wrap_under_get_rule(kTISPropertyInputSourceIsSelectCapable).as_CFType(),
                CFBoolean::true_value().as_CFType(),
            ),
        ]);
        let list = TISCreateInputSourceList(filter.as_concrete_TypeRef(), 0);
        if list.is_null() {
            return Vec::new();
        }
        CFArray::<CFType>::wrap_under_create_rule(list)
            .iter()
            .map(|source| source.clone())
            .collect()
    }
}

fn layout(source: &CFType) -> Option<KeyboardLayout> {
    unsafe {
        let source = source.as_CFTypeRef();
        let id = TISGetInputSourceProperty(source, kTISPropertyInputSourceID);
        if id.is_null() {
            return None;
        }
        let id = CFString::wrap_under_get_rule(id as CFStringRef).to_string();

        let languages = TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages);
        let languages = if languages.is_null() {
            Vec::new()
        } else {
            CFArray::<CFString>::wrap_under_get_rule(languages as CFArrayRef)
                .iter()
                .map(|language| language.to_string())
                .collect()
        };
        Some(KeyboardLayout { id, languages })
    }
}

pub fn current_layout() -> Option<KeyboardLayout> {
    unsafe {
        let source = TISCopyCurrentKeyboardInputSource();
        if source.is_null() {
            return None;
        }
        layout(&CFType::wrap_under_create_rule(source))
    }
}

pub fn enabled_layouts() -> Vec<KeyboardLayout> {
    enabled_sources().iter().filter_map(layout).collect()
}

pub fn select(id: &str) -> bool {
    enabled_sources()
        .iter()
        .find(|source| layout(source).is_some_and(|layout| layout.id == id))
        .is_some_and(|source| unsafe { TISSelectInputSource(source.as_CFTypeRef()) == 0 })
}
