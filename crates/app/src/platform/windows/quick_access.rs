//! The folders pinned to Quick Access in File Explorer, read for Arke's favorites
//! (`quick_access.rs`, #45). Read only: Arke never changes them.

use std::path::PathBuf;

/// Reads the folders pinned to Quick Access (`System.Home.IsPinned`) from the Quick Access shell
/// folder. `None` if it cannot be read; an item whose pin state is unknown is skipped. Needs a
/// background thread.
pub(crate) fn read_pins() -> Option<Vec<PathBuf>> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
    use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, IEnumShellItems, IShellItem, IShellItem2, SHCreateItemFromParsingName,
        SIGDN_FILESYSPATH,
    };
    use windows::core::{Interface, w};

    let _com = super::fileops::Com::init().ok()?;
    // SAFETY: COM is initialized on this thread; interfaces are freshly obtained here and the
    // strings Windows returns are copied before being freed.
    unsafe {
        let mut pinned_key = PROPERTYKEY::default();
        if let Err(e) = PSGetPropertyKeyFromName(w!("System.Home.IsPinned"), &raw mut pinned_key) {
            log::debug!("no System.Home.IsPinned property: {e:?}");
            return None;
        }
        let home: IShellItem =
            SHCreateItemFromParsingName(w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"), None)
                .ok()?;
        let items = home
            .BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems)
            .ok()?;
        let mut found = Vec::new();
        let mut checked = 0usize;
        let mut known = 0usize;
        loop {
            let mut slot = [None];
            let mut fetched = 0u32;
            if items.Next(&mut slot, Some(&raw mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = slot[0].take() else {
                break;
            };
            checked += 1;
            // Only file system folders (not Zip files, which also report as folders).
            let Ok(attrs) = item.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM) else {
                continue;
            };
            if attrs.0 & SFGAO_FOLDER.0 == 0 || attrs.0 & SFGAO_STREAM.0 != 0 {
                continue;
            }
            let Ok(details) = item.cast::<IShellItem2>() else {
                continue;
            };
            let Ok(is_pinned) = details.GetBool(std::ptr::from_ref(&pinned_key)) else {
                continue;
            };
            known += 1;
            if !is_pinned.as_bool() {
                continue;
            }
            let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) else {
                continue;
            };
            let path = name.to_string().ok();
            CoTaskMemFree(Some(name.0 as *const _));
            if let Some(path) = path.filter(|p| !p.is_empty()) {
                found.push(PathBuf::from(path));
            }
        }
        // Items were there but none could tell whether it is pinned: the property is not
        // available here, so this is not "nothing is pinned".
        if checked > 0 && known == 0 && found.is_empty() {
            return None;
        }
        Some(found)
    }
}
