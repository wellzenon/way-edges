use smithay_client_toolkit::seat::keyboard::{Keysym, Modifiers};

#[derive(Debug, Clone)]
pub struct KeyboardInputEvent {
    pub keysym: Keysym,
    pub utf8: Option<String>,
    pub modifiers: Modifiers,
    pub repeat: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct KeyboardOutcome {
    pub redraw: bool,
    pub consumed: bool,
    pub close_drawer: bool,
}
