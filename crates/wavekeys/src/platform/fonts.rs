// Copyright (c) Modding Forge

//! Installed font families.

use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection,
        IDWriteLocalizedStrings,
    },
    core::w,
};

/// Sorted, de-duplicated names of all installed font families.
pub fn families() -> Vec<String> {
    let mut names = system_families().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not list installed fonts");
        Vec::new()
    });
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    names
}

fn system_families() -> windows::core::Result<Vec<String>> {
    // SAFETY: creating the shared DirectWrite factory has no preconditions.
    let factory: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;
    let mut collection: Option<IDWriteFontCollection> = None;
    // SAFETY: `collection` receives the system collection.
    unsafe { factory.GetSystemFontCollection(&raw mut collection, false) }?;
    let collection = collection.ok_or_else(windows::core::Error::empty)?;
    // SAFETY: the collection is valid; indices stay below its count.
    let count = unsafe { collection.GetFontFamilyCount() };
    let mut names = Vec::with_capacity(count as usize);
    for index in 0..count {
        // SAFETY: `index` is in range.
        let family = unsafe { collection.GetFontFamily(index) }?;
        // SAFETY: the family is valid.
        let localized = unsafe { family.GetFamilyNames() }?;
        if let Some(name) = english_or_first(&localized) {
            names.push(name);
        }
    }
    Ok(names)
}

fn english_or_first(strings: &IDWriteLocalizedStrings) -> Option<String> {
    let mut index = 0;
    let mut exists = false.into();
    // SAFETY: `index` and `exists` are valid out parameters.
    let found = unsafe { strings.FindLocaleName(w!("en-us"), &raw mut index, &raw mut exists) };
    if found.is_err() || !exists.as_bool() {
        index = 0;
    }
    // SAFETY: `index` is a valid string index (0 always exists for families).
    let length = unsafe { strings.GetStringLength(index) }.ok()?;
    let mut buffer = vec![0u16; length as usize + 1];
    // SAFETY: `buffer` holds `length` characters plus the terminator.
    unsafe { strings.GetString(index, &mut buffer) }.ok()?;
    buffer.truncate(length as usize);
    Some(String::from_utf16_lossy(&buffer))
}
