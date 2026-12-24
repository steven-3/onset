//! How a microphone is connected, for the record of what made a dictation. Never its name.

use inflect_core::MicrophoneKind;

/// The Mac's own word on the device `uid` names.
#[cfg(target_os = "macos")]
pub(crate) fn kind_of(uid: &str) -> MicrophoneKind {
    macos::transport(uid).map_or(MicrophoneKind::Other, kind)
}

/// Other systems do not say so far.
#[cfg(not(target_os = "macos"))]
pub(crate) fn kind_of(_uid: &str) -> MicrophoneKind {
    MicrophoneKind::Other
}

#[cfg(target_os = "macos")]
fn kind(transport: u32) -> MicrophoneKind {
    match &transport.to_be_bytes() {
        b"bltn" => MicrophoneKind::BuiltIn,
        b"blue" | b"blea" => MicrophoneKind::Bluetooth,
        b"usb " => MicrophoneKind::Usb,
        b"virt" => MicrophoneKind::Virtual,
        b"ccwd" | b"ccwl" | b"ccap" => MicrophoneKind::Continuity,
        _ => MicrophoneKind::Other,
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use objc2_core_audio::{
        AudioDeviceID, AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress,
        AudioObjectPropertySelector, kAudioDevicePropertyTransportType,
        kAudioHardwarePropertyTranslateUIDToDevice, kAudioObjectPropertyElementMain,
        kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    };
    use objc2_core_foundation::{CFRetained, CFString};
    use std::ffi::c_void;
    use std::ptr::{NonNull, null};

    /// Reads a property of four bytes. `about` is what it asks about, when it asks.
    fn property(
        object: AudioObjectID,
        selector: AudioObjectPropertySelector,
        about: Option<&CFRetained<CFString>>,
    ) -> Option<u32> {
        let address = AudioObjectPropertyAddress {
            mSelector: selector,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain,
        };
        let about: Option<*const CFString> =
            about.map(|name| CFRetained::as_ptr(name).as_ptr().cast_const());
        let (about_size, about) = match &about {
            Some(name) => (
                size_of::<*const CFString>() as u32,
                std::ptr::from_ref(name).cast::<c_void>(),
            ),
            None => (0, null()),
        };
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: the addresses are of live values of the sizes given, and the system writes at
        // most `size` bytes.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                NonNull::from(&address),
                about_size,
                about,
                NonNull::from(&mut size),
                NonNull::from(&mut value).cast(),
            )
        };
        (status == 0 && value != 0).then_some(value)
    }

    pub(super) fn transport(uid: &str) -> Option<u32> {
        let device: AudioDeviceID = property(
            kAudioObjectSystemObject as AudioObjectID,
            kAudioHardwarePropertyTranslateUIDToDevice,
            Some(&CFString::from_str(uid)),
        )?;
        property(device, kAudioDevicePropertyTransportType, None)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_transports_the_system_names_are_told_apart() {
        for (code, expected) in [
            (*b"bltn", MicrophoneKind::BuiltIn),
            (*b"blue", MicrophoneKind::Bluetooth),
            (*b"blea", MicrophoneKind::Bluetooth),
            (*b"usb ", MicrophoneKind::Usb),
            (*b"virt", MicrophoneKind::Virtual),
            (*b"ccwl", MicrophoneKind::Continuity),
            (*b"pci ", MicrophoneKind::Other),
        ] {
            assert_eq!(kind(u32::from_be_bytes(code)), expected);
        }
    }

    #[test]
    fn a_device_that_is_not_there_is_of_no_known_kind() {
        assert_eq!(kind_of("no such device"), MicrophoneKind::Other);
    }
}
