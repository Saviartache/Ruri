use super::Rect;
use core_foundation::array::CFArray;
use core_foundation::base::{CFHash, CFType, CFTypeID, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::{CFString, CFStringRef};
use ruri_plugin_sdk::{RpcError, tr};
use std::ffi::c_void;
use std::ptr::null;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementGetTypeID() -> CFTypeID;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, timeout: f32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: CFTypeRef,
        key: CFStringRef,
        result: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetAttributeValue(element: CFTypeRef, key: CFStringRef, value: CFTypeRef) -> i32;
    fn AXValueGetTypeID() -> CFTypeID;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, result: *mut c_void) -> u8;
    fn AXValueCreate(kind: u32, value: *const c_void) -> CFTypeRef;
}

pub(super) fn unavailable() -> RpcError {
    RpcError::new(tr(
        "Cannot manage this application window",
        "Не удалось изменить окно приложения",
    ))
}

pub(crate) struct Native(CFType);

impl Native {
    pub(super) fn application(pid: i32) -> Result<Self, RpcError> {
        if unsafe { AXIsProcessTrusted() } == 0 {
            return Err(RpcError::new(tr(
                "Allow Ruri in System Settings → Privacy & Security → Accessibility",
                "Разрешите Ruri доступ в настройках конфиденциальности macOS → Универсальный доступ",
            )));
        }
        let ptr = unsafe { AXUIElementCreateApplication(pid) };
        if ptr.is_null() {
            return Err(unavailable());
        }
        // The create rule transfers exactly one retained Accessibility object.
        Self::element(unsafe { CFType::wrap_under_create_rule(ptr) })
    }

    fn element(obj: CFType) -> Result<Self, RpcError> {
        if obj.type_of() != unsafe { AXUIElementGetTypeID() } {
            return Err(unavailable());
        }
        unsafe { AXUIElementSetMessagingTimeout(obj.as_CFTypeRef(), 0.2) };
        Ok(Self(obj))
    }

    pub(super) fn id(&self) -> u64 {
        unsafe { CFHash(self.0.as_CFTypeRef()) as u64 }
    }

    fn get(&self, name: &'static str) -> Option<CFType> {
        let name = CFString::from_static_string(name);
        let mut ptr = null();
        let ok = unsafe {
            AXUIElementCopyAttributeValue(
                self.0.as_CFTypeRef(),
                name.as_concrete_TypeRef(),
                &mut ptr,
            )
        };
        // AXUIElementCopyAttributeValue returns an owned CF object on success.
        (ok == 0 && !ptr.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(ptr) })
    }

    fn set(&self, key: &'static str, value: &CFType) -> Result<(), RpcError> {
        let key = CFString::from_static_string(key);
        let ok = unsafe {
            AXUIElementSetAttributeValue(
                self.0.as_CFTypeRef(),
                key.as_concrete_TypeRef(),
                value.as_CFTypeRef(),
            )
        };
        (ok == 0).then_some(()).ok_or_else(unavailable)
    }

    pub(super) fn focused(&self) -> Result<Self, RpcError> {
        Self::element(self.get("AXFocusedWindow").ok_or_else(unavailable)?)
    }

    pub(super) fn windows(&self) -> Vec<Self> {
        let Some(list) = self
            .get("AXWindows")
            .and_then(|v| v.downcast_into::<CFArray>())
        else {
            return Vec::new();
        };
        list.iter()
            .take(256)
            .filter_map(|obj| {
                // The array retains its objects for the lifetime of this iteration.
                let element = Self::element(unsafe { CFType::wrap_under_get_rule(*obj) }).ok()?;
                let minimized = element.get("AXMinimized")?.downcast_into::<CFBoolean>()?;
                (!bool::from(minimized)).then_some(element)
            })
            .collect()
    }

    fn pair(&self, name: &'static str, kind: u32) -> Result<[i32; 2], RpcError> {
        let value = self.get(name).ok_or_else(unavailable)?;
        // CGPoint and CGSize are both two consecutive CGFloats (f64 on macOS 64-bit).
        let mut values = [0.0f64; 2];
        if value.type_of() != unsafe { AXValueGetTypeID() }
            || unsafe { AXValueGetValue(value.as_CFTypeRef(), kind, values.as_mut_ptr().cast()) }
                == 0
            || !values.iter().all(|v| v.abs() < 1_000_000.0)
        {
            return Err(unavailable());
        }
        Ok(values.map(|v| v.round() as i32))
    }

    pub(super) fn bounds(&self) -> Result<Rect, RpcError> {
        let [x, y] = self.pair("AXPosition", 1)?;
        let [w, h] = self.pair("AXSize", 2)?;
        (w > 0 && h > 0)
            .then_some(Rect { x, y, w, h })
            .ok_or_else(unavailable)
    }

    pub(crate) fn minimize(&self) -> Result<(), RpcError> {
        self.set("AXMinimized", &CFBoolean::true_value().into_CFType())
    }

    pub(crate) fn position(&self, rect: Rect) -> Result<(), RpcError> {
        let pair = |kind, a: i32, b: i32| {
            let values = [f64::from(a), f64::from(b)];
            let ptr = unsafe { AXValueCreate(kind, values.as_ptr().cast()) };
            (!ptr.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(ptr) })
        };
        let size = pair(2, rect.w, rect.h).ok_or_else(unavailable)?;
        let origin = pair(1, rect.x, rect.y).ok_or_else(unavailable)?;
        let bounds = self.bounds()?;
        if bounds.w > rect.w || bounds.h > rect.h {
            self.set("AXSize", &size)?;
        }
        self.set("AXPosition", &origin)?;
        self.set("AXSize", &size)
    }
}
