//! Dragging a picture out of a window of Paneltrail into another program, as a PNG file.

use image::RgbaImage;
use std::path::{Path, PathBuf};

/// Whether the system can be asked to carry a file.
pub const WORKS: bool = cfg!(windows);

/// Saves a picture under a name that is fit to be seen where it is dropped. Each lies in a
/// folder of its own, so that the name needs no number.
pub fn save(image: &RgbaImage, name: &str) -> Result<PathBuf, String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let folder = std::env::temp_dir()
        .join("paneltrail-cutouts")
        .join(stamp.to_string());
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join(format!("{}.png", file_name(name)));
    image
        .save(&path)
        .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    Ok(path)
}

/// Without the signs that cannot be in a file's name on some system.
fn file_name(name: &str) -> String {
    let allowed = |c: char| !c.is_control() && !r#"<>:"/\|?*"#.contains(c);
    let name: String = name
        .chars()
        .map(|c| if allowed(c) { c } else { ' ' })
        .take(100)
        .collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() {
        "cut-out".to_owned()
    } else {
        name.to_owned()
    }
}

/// Lets the mouse, whose button is held down, carry a file to another program. Returns once it
/// is let go, and whether the file was taken.
#[cfg(windows)]
pub fn carry(file: &Path) -> Result<bool, String> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_NONE};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetCapture, VK_LBUTTON, VK_RBUTTON,
    };
    use windows::Win32::UI::Shell::SHDoDragDrop;
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONUP};

    let held = |key: i32| unsafe { GetAsyncKeyState(key) } < 0;
    // Let go already, the file would fall on whatever is under the pointer. The buttons may
    // be swapped.
    if !held(VK_LBUTTON.0.into()) && !held(VK_RBUTTON.0.into()) {
        return Ok(false);
    }
    let data = windows_impl::data_of(file)?;
    // The window that the mouse was pressed in.
    let window = unsafe { GetCapture() };
    let window = (!window.is_invalid()).then_some(window);
    let dropped = unsafe { SHDoDragDrop(window, &data, None, DROPEFFECT_COPY) };
    // That the button came up was told to the system's drag only: the window has to hear of it
    // too, or else it would go on dragging.
    let _ = unsafe { PostMessageW(window, WM_LBUTTONUP, WPARAM(0), LPARAM(0)) };
    dropped
        .map(|effect| effect != DROPEFFECT_NONE)
        .map_err(|e| format!("The picture could not be dragged: {e}"))
}

#[cfg(not(windows))]
pub fn carry(_file: &Path) -> Result<bool, String> {
    Err("Dragging pictures out works on Windows only. Use Copy or Save instead.".into())
}

#[cfg(windows)]
mod windows_impl {
    use std::path::Path;
    use windows::Win32::System::Com::{IBindCtx, IDataObject};
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    use windows::core::HSTRING;

    /// What File Explorer hands over when this file is dragged.
    pub fn data_of(file: &Path) -> Result<IDataObject, String> {
        let name = HSTRING::from(file.as_os_str());
        let data = unsafe {
            SHCreateItemFromParsingName::<_, _, IShellItem>(&name, None::<&IBindCtx>)
                .and_then(|item| item.BindToHandler(None::<&IBindCtx>, &BHID_DataObject))
        };
        data.map_err(|e| format!("The picture could not be handed over: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_fit_for_files() {
        assert_eq!(
            file_name("Who? What: 1/2 \"x\", page 5"),
            "Who What 1 2 x , page 5"
        );
        assert_eq!(file_name(" ... "), "cut-out");
        assert!(file_name(&"a".repeat(400)).len() <= 100);
    }

    #[cfg(windows)]
    #[test]
    fn other_programs_get_the_file() {
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
        };
        use windows::Win32::System::Ole::{CF_HDROP, ReleaseStgMedium};
        use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

        let mut image = RgbaImage::new(4, 3);
        image.put_pixel(1, 1, image::Rgba([200, 10, 20, 255]));
        let path = save(&image, "Żółw: page 5").unwrap();
        // Transparent where nothing is.
        let saved = image::open(&path).unwrap().into_rgba8();
        assert_eq!(saved, image);
        let mut name = [0u16; 1000];
        let length = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let data = windows_impl::data_of(&path).unwrap();
            let format = FORMATETC {
                cfFormat: CF_HDROP.0,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            };
            let mut files = data.GetData(&format).unwrap();
            let drop = HDROP(files.u.hGlobal.0);
            assert_eq!(DragQueryFileW(drop, u32::MAX, None), 1);
            let length = DragQueryFileW(drop, 0, Some(&mut name));
            ReleaseStgMedium(&mut files);
            length as usize
        };
        let name = PathBuf::from(String::from_utf16_lossy(&name[..length]));
        assert_eq!(name.file_name(), path.file_name());
        assert!(name.is_file());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
