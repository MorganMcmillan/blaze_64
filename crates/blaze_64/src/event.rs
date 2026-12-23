use std::{ptr::NonNull, sync::Arc};

use string_interner::{StringInterner, backend::StringBackend, symbol::SymbolU32};

use crate::kernel::Pid;

pub type EventName = SymbolU32;

pub struct Event {
    pub info: Arc<EventInfo>,
    pub sent_by_pid: Pid,
}

pub struct EventInfo {
    pub data: Box<[u8]>,
    pub interned_name: EventName,
}

impl Event {
    pub fn new(data: Box<[u8]>, sent_by_pid: Pid, interned_name: EventName) -> Self {
        Self {
            info: Arc::new(EventInfo {
                data,
                interned_name,
            }),
            sent_by_pid,
        }
    }

    pub fn from_resent(event: &Event, sender: Pid) -> Self {
        Self {
            info: event.info.clone(),
            sent_by_pid: sender,
        }
    }

    pub fn data(&self) -> &[u8] {
        &self.info.data
    }

    pub fn interned_name(&self) -> EventName {
        self.info.interned_name
    }
}

/// Interns event names, to make handler lookups fast, and tracks the event being handled so that
/// programs can access its data.
#[derive(Default)]
pub struct EventRegistry {
    names: StringInterner<StringBackend>,
    current: Option<NonNull<Event>>,
}

impl EventRegistry {
    pub fn intern(&mut self, name: &str) -> EventName {
        self.names.get_or_intern(name)
    }

    pub fn name(&self, interned: EventName) -> &str {
        self.names.resolve(interned).unwrap_or("NO_EVENT_NAME")
    }

    /// `event` must stay valid until [Self::end_current] is called.
    pub fn set_current(&mut self, event: *mut Event) {
        self.current = NonNull::new(event);
    }

    pub fn end_current(&mut self) {
        self.current = None;
    }

    pub fn current(&self) -> Option<&Event> {
        // SAFETY: the pointer is cleared as soon as the event's handler returns
        self.current.map(|event| unsafe { event.as_ref() })
    }
}
