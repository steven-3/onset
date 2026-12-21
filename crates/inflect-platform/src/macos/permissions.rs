use crate::macos::ax;
use block2::RcBlock;
use inflect_core::{InflectError, PermissionKind, PermissionState, Result};
use objc2::rc::autoreleasepool;
use objc2::runtime::Bool;
use objc2_app_kit::NSWorkspace;
use objc2_application_services::{AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{
    CGPreflightListenEventAccess, CGPreflightPostEventAccess, CGRequestListenEventAccess,
};
use objc2_foundation::{NSString, NSURL};
use std::sync::mpsc;

pub fn check(kind: PermissionKind) -> PermissionState {
    match kind {
        PermissionKind::Microphone => check_microphone(),
        PermissionKind::Accessibility => {
            if ax::is_accessibility_trusted() {
                PermissionState::Granted
            } else {
                PermissionState::Denied
            }
        }
        PermissionKind::InputMonitoring => {
            if CGPreflightListenEventAccess() {
                PermissionState::Granted
            } else {
                PermissionState::Denied
            }
        }
    }
}

pub fn request(kind: PermissionKind) -> Result<PermissionState> {
    match kind {
        PermissionKind::Microphone => request_microphone(),
        PermissionKind::Accessibility => Ok(request_accessibility()),
        PermissionKind::InputMonitoring => {
            let granted = CGRequestListenEventAccess();
            Ok(if granted {
                PermissionState::Granted
            } else {
                PermissionState::Denied
            })
        }
    }
}

pub fn open_settings(kind: PermissionKind) -> Result<()> {
    let url_str = settings_url(kind);
    autoreleasepool(|_| {
        let ns_str = NSString::from_str(url_str);
        let url = NSURL::URLWithString(&ns_str)
            .ok_or_else(|| InflectError::Io(format!("invalid System Settings URL: {url_str}")))?;
        let opened = NSWorkspace::sharedWorkspace().openURL(&url);
        if opened {
            Ok(())
        } else {
            Err(InflectError::Io(format!(
                "failed to open System Settings pane for {kind}"
            )))
        }
    })
}

pub fn settings_url(kind: PermissionKind) -> &'static str {
    match kind {
        PermissionKind::Microphone => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        PermissionKind::Accessibility => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
        PermissionKind::InputMonitoring => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
        }
    }
}

pub fn can_post_events() -> bool {
    CGPreflightPostEventAccess()
}

fn check_microphone() -> PermissionState {
    autoreleasepool(|_| {
        // SAFETY: `AVMediaTypeAudio` is a valid constant provided by AVFoundation.
        let Some(media_type) = (unsafe { AVMediaTypeAudio }) else {
            return PermissionState::NotDetermined;
        };
        // SAFETY: `AVMediaTypeAudio` is a valid media type for `authorizationStatusForMediaType:`.
        let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media_type) };
        match status {
            AVAuthorizationStatus::Authorized => PermissionState::Granted,
            AVAuthorizationStatus::Denied | AVAuthorizationStatus::Restricted => {
                PermissionState::Denied
            }
            AVAuthorizationStatus::NotDetermined => PermissionState::NotDetermined,
            _ => PermissionState::NotDetermined,
        }
    })
}

fn request_microphone() -> Result<PermissionState> {
    let current = check_microphone();
    if current != PermissionState::NotDetermined {
        return Ok(current);
    }

    autoreleasepool(|_| {
        // SAFETY: `AVMediaTypeAudio` is a static constant in AVFoundation.
        let media_type = unsafe { AVMediaTypeAudio }
            .ok_or_else(|| InflectError::Audio("AVMediaTypeAudio unavailable".to_owned()))?;
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let block = RcBlock::new(move |granted: Bool| {
            let _ = tx.send(granted.as_bool());
        });
        // SAFETY: `media_type` is audio and `block` is a valid Objective-C completion block.
        unsafe {
            AVCaptureDevice::requestAccessForMediaType_completionHandler(media_type, &block);
        }
        let granted = rx.recv().map_err(|_| {
            InflectError::Audio("microphone permission callback dropped".to_owned())
        })?;
        Ok(if granted {
            PermissionState::Granted
        } else {
            PermissionState::Denied
        })
    })
}

fn request_accessibility() -> PermissionState {
    // SAFETY: `kAXTrustedCheckOptionPrompt` is a valid static `CFString` from ApplicationServices.
    let key: &CFString = unsafe { kAXTrustedCheckOptionPrompt };
    let val = CFBoolean::new(true);
    let dict = CFDictionary::<CFString, CFBoolean>::from_slices(&[key], &[val]);
    // SAFETY: Dictionary maps `CFString` prompt key to `CFBoolean::true`.
    let trusted = unsafe { AXIsProcessTrustedWithOptions(Some(dict.as_opaque())) };
    if trusted {
        PermissionState::Granted
    } else {
        PermissionState::Denied
    }
}
