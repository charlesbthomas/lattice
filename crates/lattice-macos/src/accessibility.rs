use std::ffi::c_void;

use core_foundation::array::CFArray;
use core_foundation::base::{CFRetain, CFRelease, CFTypeRef, TCFType};
use core_foundation::string::CFString;
use core_graphics::geometry::{CGPoint, CGSize};
use thiserror::Error;

/// Opaque reference to an accessibility element.
type AXUIElementRef = *const c_void;
type AXValueRef = CFTypeRef;
type AXError = i32;

const AX_ERROR_SUCCESS: AXError = 0;

// AXValueType constants
const K_AX_VALUE_CG_POINT_TYPE: u32 = 1;
const K_AX_VALUE_CG_SIZE_TYPE: u32 = 2;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: *const c_void, // CFStringRef
        value: *mut CFTypeRef,
    ) -> AXError;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: *const c_void, // CFStringRef
        value: CFTypeRef,
    ) -> AXError;
    fn AXUIElementPerformAction(
        element: AXUIElementRef,
        action: *const c_void, // CFStringRef
    ) -> AXError;
    fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> AXError;
    fn AXValueCreate(value_type: u32, value: *const c_void) -> AXValueRef;
    fn AXValueGetValue(value: AXValueRef, value_type: u32, value_out: *mut c_void) -> bool;
}

#[derive(Debug, Error)]
pub enum AccessibilityError {
    #[error(
        "accessibility not trusted — grant permission in System Settings > Privacy & Security > Accessibility"
    )]
    NotTrusted,
    #[error("AX API error code {0}")]
    Api(AXError),
    #[error("unexpected value type for attribute")]
    UnexpectedType,
    #[error("null element")]
    Null,
}

/// Check if the process has accessibility permissions.
pub fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// Safe wrapper around an AXUIElement.
pub struct AXElement {
    raw: AXUIElementRef,
}

// AXUIElement is documented as thread-safe by Apple.
unsafe impl Send for AXElement {}
unsafe impl Sync for AXElement {}

impl AXElement {
    /// Get the system-wide accessibility element.
    pub fn system_wide() -> Self {
        Self {
            raw: unsafe { AXUIElementCreateSystemWide() },
        }
    }

    /// Create an accessibility element for a specific application.
    pub fn application(pid: i32) -> Self {
        Self {
            raw: unsafe { AXUIElementCreateApplication(pid) },
        }
    }

    /// Get a raw attribute value.
    pub fn attribute_raw(&self, name: &str) -> Result<CFTypeRef, AccessibilityError> {
        let cf_name = CFString::new(name);
        let mut value: CFTypeRef = std::ptr::null();
        let err = unsafe {
            AXUIElementCopyAttributeValue(
                self.raw,
                cf_name.as_concrete_TypeRef().cast(),
                &mut value,
            )
        };
        if err == AX_ERROR_SUCCESS {
            Ok(value)
        } else {
            Err(AccessibilityError::Api(err))
        }
    }

    /// Set a raw attribute value.
    fn set_attribute_raw(&self, name: &str, value: CFTypeRef) -> Result<(), AccessibilityError> {
        let cf_name = CFString::new(name);
        let err = unsafe {
            AXUIElementSetAttributeValue(self.raw, cf_name.as_concrete_TypeRef().cast(), value)
        };
        if err == AX_ERROR_SUCCESS {
            Ok(())
        } else {
            Err(AccessibilityError::Api(err))
        }
    }

    /// Get a child element attribute (e.g. AXFocusedWindow).
    pub fn child_element(&self, attr: &str) -> Result<AXElement, AccessibilityError> {
        let raw = self.attribute_raw(attr)?;
        if raw.is_null() {
            return Err(AccessibilityError::Null);
        }
        // CopyAttributeValue follows the Create Rule — caller owns the reference.
        Ok(AXElement {
            raw: raw.cast::<c_void>(),
        })
    }

    /// Perform a named action (e.g. "AXRaise").
    pub fn perform_action(&self, action: &str) -> Result<(), AccessibilityError> {
        let cf_action = CFString::new(action);
        let err =
            unsafe { AXUIElementPerformAction(self.raw, cf_action.as_concrete_TypeRef().cast()) };
        if err == AX_ERROR_SUCCESS {
            Ok(())
        } else {
            Err(AccessibilityError::Api(err))
        }
    }

    /// Get the PID of the application owning this element.
    pub fn pid(&self) -> Result<i32, AccessibilityError> {
        let mut pid: i32 = 0;
        let err = unsafe { AXUIElementGetPid(self.raw, &mut pid) };
        if err == AX_ERROR_SUCCESS {
            Ok(pid)
        } else {
            Err(AccessibilityError::Api(err))
        }
    }

    /// Get the element's position as (x, y).
    pub fn position(&self) -> Result<(f64, f64), AccessibilityError> {
        let value = self.attribute_raw("AXPosition")?;
        let mut point = CGPoint::new(0.0, 0.0);
        let ok = unsafe {
            AXValueGetValue(
                value,
                K_AX_VALUE_CG_POINT_TYPE,
                std::ptr::from_mut(&mut point).cast(),
            )
        };
        unsafe { CFRelease(value) };
        if ok {
            Ok((point.x, point.y))
        } else {
            Err(AccessibilityError::UnexpectedType)
        }
    }

    /// Get the element's size as (width, height).
    pub fn size(&self) -> Result<(f64, f64), AccessibilityError> {
        let value = self.attribute_raw("AXSize")?;
        let mut size = CGSize::new(0.0, 0.0);
        let ok = unsafe {
            AXValueGetValue(
                value,
                K_AX_VALUE_CG_SIZE_TYPE,
                std::ptr::from_mut(&mut size).cast(),
            )
        };
        unsafe { CFRelease(value) };
        if ok {
            Ok((size.width, size.height))
        } else {
            Err(AccessibilityError::UnexpectedType)
        }
    }

    /// Set the element's position.
    pub fn set_position(&self, x: f64, y: f64) -> Result<(), AccessibilityError> {
        let point = CGPoint::new(x, y);
        let value =
            unsafe { AXValueCreate(K_AX_VALUE_CG_POINT_TYPE, std::ptr::from_ref(&point).cast()) };
        if value.is_null() {
            return Err(AccessibilityError::UnexpectedType);
        }
        let result = self.set_attribute_raw("AXPosition", value);
        unsafe { CFRelease(value) };
        result
    }

    /// Set the element's size.
    pub fn set_size(&self, width: f64, height: f64) -> Result<(), AccessibilityError> {
        let size = CGSize::new(width, height);
        let value =
            unsafe { AXValueCreate(K_AX_VALUE_CG_SIZE_TYPE, std::ptr::from_ref(&size).cast()) };
        if value.is_null() {
            return Err(AccessibilityError::UnexpectedType);
        }
        let result = self.set_attribute_raw("AXSize", value);
        unsafe { CFRelease(value) };
        result
    }

    /// Get an array attribute as a `Vec` of child `AXElement`s (e.g. `AXWindows`).
    ///
    /// Each returned element is retained independently and will be released when
    /// it drops. Returns an empty vec if the attribute is missing or empty.
    pub fn attribute_array(&self, name: &str) -> Result<Vec<AXElement>, AccessibilityError> {
        let value = self.attribute_raw(name)?;
        if value.is_null() {
            unsafe { CFRelease(value) };
            return Ok(vec![]);
        }
        // CopyAttributeValue follows the Create Rule — we own `value`.
        let array: CFArray<CFTypeRef> =
            unsafe { CFArray::wrap_under_create_rule(value.cast()) };
        let mut elements = Vec::with_capacity(array.len() as usize);
        for i in 0..array.len() {
            let Some(item) = array.get(i) else { continue };
            let raw: *const c_void = (*item).cast();
            if raw.is_null() {
                continue;
            }
            // The item ref is a Get-rule (owned by the array). Retain so the
            // element stays alive after `array` drops at the end of this scope.
            unsafe { CFRetain(raw.cast()) };
            elements.push(AXElement { raw });
        }
        Ok(elements)
    }

    /// Get a string attribute value.
    pub fn string_attribute(&self, name: &str) -> Result<String, AccessibilityError> {
        let value = self.attribute_raw(name)?;
        if value.is_null() {
            return Err(AccessibilityError::Null);
        }
        // The value should be a CFString. Convert it.
        let cf_str = unsafe { CFString::wrap_under_create_rule(value.cast()) };
        Ok(cf_str.to_string())
    }
}

impl Drop for AXElement {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { CFRelease(self.raw.cast()) };
        }
    }
}
