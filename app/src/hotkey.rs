use crate::keys::key_code;
use async_channel::{Sender, TrySendError};
use rustnote_core::keymap::Chord;
use std::ffi::c_void;
use std::fmt;
use std::ptr;

type OsStatus = i32;
type EventTargetRef = *mut c_void;
type EventHandlerRef = *mut c_void;
type EventHandlerCallRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type EventRef = *mut c_void;
type EventHandlerUpp = extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OsStatus;

#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

const NO_ERR: OsStatus = 0;
const EVENT_NOT_HANDLED_ERR: OsStatus = -9874;
const EVENT_HOT_KEY_EXISTS_ERR: OsStatus = -9878;
const KEYBOARD_EVENT_CLASS: u32 = u32::from_be_bytes(*b"keyb");
const HOT_KEY_PRESSED: u32 = 5;
const SIGNATURE: u32 = u32::from_be_bytes(*b"rsnt");
const COMMAND_KEY: u32 = 1 << 8;
const SHIFT_KEY: u32 = 1 << 9;
const OPTION_KEY: u32 = 1 << 11;
const CONTROL_KEY: u32 = 1 << 12;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        target: EventTargetRef,
        handler: EventHandlerUpp,
        type_count: u32,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        handler_ref: *mut EventHandlerRef,
    ) -> OsStatus;
    fn RemoveEventHandler(handler_ref: EventHandlerRef) -> OsStatus;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: EventTargetRef,
        options: u32,
        hot_key_ref: *mut EventHotKeyRef,
    ) -> OsStatus;
    fn UnregisterEventHotKey(hot_key_ref: EventHotKeyRef) -> OsStatus;
}

#[derive(Debug)]
pub enum HotkeyError {
    UnsupportedKey(String),
    Taken(String),
    System { chord: String, status: OsStatus },
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedKey(chord) => {
                write!(f, "{chord} cannot be used as a global shortcut")
            }
            Self::Taken(chord) => write!(f, "{chord} is already used by another app"),
            Self::System { chord, status } => {
                write!(f, "could not register {chord} (macOS error {status})")
            }
        }
    }
}

pub struct GlobalHotkey {
    hot_key: EventHotKeyRef,
    handler: EventHandlerRef,
    sender: *mut Sender<()>,
}

impl GlobalHotkey {
    pub fn register(chord: &Chord, sender: Sender<()>) -> Result<Self, HotkeyError> {
        let symbols = chord.symbols();
        let code =
            key_code(chord.key()).ok_or_else(|| HotkeyError::UnsupportedKey(symbols.clone()))?;
        let sender = Box::into_raw(Box::new(sender));
        let mut handler = ptr::null_mut();
        let spec = EventTypeSpec {
            event_class: KEYBOARD_EVENT_CLASS,
            event_kind: HOT_KEY_PRESSED,
        };
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                on_hot_key,
                1,
                &spec,
                sender.cast(),
                &mut handler,
            )
        };
        if status != NO_ERR {
            drop(unsafe { Box::from_raw(sender) });
            return Err(HotkeyError::System {
                chord: symbols,
                status,
            });
        }
        let mut hot_key = ptr::null_mut();
        let id = EventHotKeyId {
            signature: SIGNATURE,
            id: 1,
        };
        let status = unsafe {
            RegisterEventHotKey(
                u32::from(code),
                carbon_modifiers(chord),
                id,
                GetApplicationEventTarget(),
                0,
                &mut hot_key,
            )
        };
        let registered = Self {
            hot_key,
            handler,
            sender,
        };
        match status {
            NO_ERR => Ok(registered),
            EVENT_HOT_KEY_EXISTS_ERR => Err(HotkeyError::Taken(symbols)),
            status => Err(HotkeyError::System {
                chord: symbols,
                status,
            }),
        }
    }
}

impl Drop for GlobalHotkey {
    fn drop(&mut self) {
        unsafe {
            if !self.hot_key.is_null() {
                UnregisterEventHotKey(self.hot_key);
            }
            RemoveEventHandler(self.handler);
            drop(Box::from_raw(self.sender));
        }
    }
}

extern "C" fn on_hot_key(_: EventHandlerCallRef, _: EventRef, user_data: *mut c_void) -> OsStatus {
    let sender = unsafe { &*user_data.cast::<Sender<()>>() };
    match sender.try_send(()) {
        Ok(()) | Err(TrySendError::Full(())) => NO_ERR,
        Err(TrySendError::Closed(())) => EVENT_NOT_HANDLED_ERR,
    }
}

fn carbon_modifiers(chord: &Chord) -> u32 {
    let modifiers = chord.modifiers();
    [
        (modifiers.command, COMMAND_KEY),
        (modifiers.shift, SHIFT_KEY),
        (modifiers.option, OPTION_KEY),
        (modifiers.control, CONTROL_KEY),
    ]
    .into_iter()
    .filter_map(|(active, mask)| active.then_some(mask))
    .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_map_to_carbon_masks() {
        let chord: Chord = "ctrl-alt-shift-cmd-s".parse().unwrap();
        assert_eq!(
            carbon_modifiers(&chord),
            COMMAND_KEY | SHIFT_KEY | OPTION_KEY | CONTROL_KEY
        );
        let chord: Chord = "alt-s".parse().unwrap();
        assert_eq!(carbon_modifiers(&chord), OPTION_KEY);
    }
}
