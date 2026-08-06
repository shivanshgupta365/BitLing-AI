use tauri::WebviewWindow;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl NativeRect {
    pub fn area(self) -> f64 {
        self.width.max(0.0) * self.height.max(0.0)
    }

    pub fn intersection_area(self, other: Self) -> f64 {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        (right - left).max(0.0) * (bottom - top).max(0.0)
    }
}

#[cfg(target_os = "macos")]
pub fn foreground_window_rect() -> Option<NativeRect> {
    use core_foundation::{
        base::TCFType,
        dictionary::{CFDictionary, CFDictionaryRef},
        number::{CFNumber, CFNumberRef},
    };
    use core_graphics::{
        geometry::CGRect,
        window::{
            copy_window_info, kCGNullWindowID, kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer,
            kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly,
            kCGWindowOwnerPID,
        },
    };
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::NSWorkspace;
    use std::{ffi::c_void, process};

    autoreleasepool(|_| {
        let application = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let pid = application.processIdentifier();
        if pid <= 0 || pid as u32 == process::id() {
            return None;
        }

        let windows = copy_window_info(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
            kCGNullWindowID,
        )?;
        let mut best: Option<NativeRect> = None;

        for raw in windows.get_all_values() {
            let dictionary = unsafe {
                CFDictionary::<*const c_void, *const c_void>::wrap_under_get_rule(
                    raw as CFDictionaryRef,
                )
            };
            let Some(owner) = dictionary.find(unsafe { kCGWindowOwnerPID } as *const c_void) else {
                continue;
            };
            let owner = unsafe { CFNumber::wrap_under_get_rule(*owner as CFNumberRef) };
            if owner.to_i32() != Some(pid) {
                continue;
            }

            let Some(layer) = dictionary.find(unsafe { kCGWindowLayer } as *const c_void) else {
                continue;
            };
            let layer = unsafe { CFNumber::wrap_under_get_rule(*layer as CFNumberRef) };
            if layer.to_i32().unwrap_or(1) != 0 {
                continue;
            }

            let Some(alpha) = dictionary.find(unsafe { kCGWindowAlpha } as *const c_void) else {
                continue;
            };
            let alpha = unsafe { CFNumber::wrap_under_get_rule(*alpha as CFNumberRef) };
            if alpha.to_f64().unwrap_or(0.0) <= 0.01 {
                continue;
            }

            let Some(bounds) = dictionary.find(unsafe { kCGWindowBounds } as *const c_void) else {
                continue;
            };
            let bounds = unsafe {
                CFDictionary::<*const c_void, *const c_void>::wrap_under_get_rule(
                    *bounds as CFDictionaryRef,
                )
            };
            let Some(rect) = CGRect::from_dict_representation(&bounds) else {
                continue;
            };
            let candidate = NativeRect {
                x: rect.origin.x,
                y: rect.origin.y,
                width: rect.size.width,
                height: rect.size.height,
            };
            if candidate.width < 80.0 || candidate.height < 60.0 {
                continue;
            }
            if best
                .map(|current| candidate.area() > current.area())
                .unwrap_or(true)
            {
                best = Some(candidate);
            }
        }
        best
    })
}

#[cfg(target_os = "windows")]
pub fn foreground_window_rect() -> Option<NativeRect> {
    use std::process;
    use windows::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId},
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == process::id() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        Some(NativeRect {
            x: rect.left as f64,
            y: rect.top as f64,
            width: (rect.right - rect.left) as f64,
            height: (rect.bottom - rect.top) as f64,
        })
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn foreground_window_rect() -> Option<NativeRect> {
    None
}

#[cfg(target_os = "macos")]
pub fn apply_overlay_policy(window: &WebviewWindow) -> Result<(), String> {
    use objc2_app_kit::{NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior};

    let pointer = window.ns_window().map_err(|error| error.to_string())?;
    let ns_window = unsafe { &*pointer.cast::<NSWindow>() };
    ns_window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::CanJoinAllApplications
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Transient
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    ns_window.setHidesOnDeactivate(false);
    ns_window.setCanHide(false);
    ns_window.setHasShadow(false);
    ns_window.setOpaque(false);
    ns_window.setLevel(NSStatusWindowLevel);
    if !ns_window.isOnActiveSpace() {
        ns_window.orderOut(None);
    }
    ns_window.orderFrontRegardless();
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn apply_overlay_policy(window: &WebviewWindow) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    };

    let hwnd = window.hwnd().map_err(|error| error.to_string())?;
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn apply_overlay_policy(window: &WebviewWindow) -> Result<(), String> {
    window
        .set_always_on_top(true)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::NativeRect;

    #[test]
    fn intersection_area_selects_the_monitor_containing_most_of_a_window() {
        let window = NativeRect {
            x: 900.0,
            y: 20.0,
            width: 500.0,
            height: 700.0,
        };
        let left = NativeRect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 800.0,
        };
        let right = NativeRect {
            x: 1000.0,
            y: 0.0,
            width: 1000.0,
            height: 800.0,
        };
        assert!(window.intersection_area(right) > window.intersection_area(left));
    }
}
