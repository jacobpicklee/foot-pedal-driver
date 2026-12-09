//! The pedal → key state machine (FR-10 to FR-12, FR-17, FR-18).
//! Platform-independent: it turns sentinel events into key actions, and the
//! Windows layer sends those actions with `SendInput`.

use crate::keys::Combo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PedalEvent {
    /// Sentinel key-down. Windows repeats this while the pedal is held.
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyAction {
    pub vk: u16,
    pub down: bool,
}

impl KeyAction {
    fn down(vk: u16) -> Self {
        Self { vk, down: true }
    }
    fn up(vk: u16) -> Self {
        Self { vk, down: false }
    }
}

pub struct Remapper {
    combo: Combo,
    held: bool,
    paused: bool,
}

impl Remapper {
    pub fn new(combo: Combo) -> Self {
        Self {
            combo,
            held: false,
            paused: false,
        }
    }

    pub fn combo(&self) -> &Combo {
        &self.combo
    }

    pub fn handle(&mut self, event: PedalEvent) -> Vec<KeyAction> {
        match event {
            PedalEvent::Down if self.paused => Vec::new(),
            // First press: modifiers, then the key.
            PedalEvent::Down if !self.held => {
                self.held = true;
                let mut out: Vec<_> = self
                    .combo
                    .modifiers
                    .iter()
                    .map(|&m| KeyAction::down(m))
                    .collect();
                out.push(KeyAction::down(self.combo.key));
                out
            }
            // Auto-repeat while held: repeat only the key, like a real keyboard.
            PedalEvent::Down => vec![KeyAction::down(self.combo.key)],
            PedalEvent::Up => self.release_all(),
        }
    }

    /// Release whatever is held (key first, then modifiers in reverse order).
    pub fn release_all(&mut self) -> Vec<KeyAction> {
        if !self.held {
            return Vec::new();
        }
        self.held = false;
        let mut out = vec![KeyAction::up(self.combo.key)];
        out.extend(self.combo.modifiers.iter().rev().map(|&m| KeyAction::up(m)));
        out
    }

    pub fn set_paused(&mut self, paused: bool) -> Vec<KeyAction> {
        self.paused = paused;
        if paused {
            self.release_all()
        } else {
            Vec::new()
        }
    }

    pub fn set_combo(&mut self, combo: Combo) -> Vec<KeyAction> {
        let out = self.release_all();
        self.combo = combo;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PedalEvent::*;

    fn d(vk: u16) -> KeyAction {
        KeyAction::down(vk)
    }
    fn u(vk: u16) -> KeyAction {
        KeyAction::up(vk)
    }
    fn combo(s: &str) -> Combo {
        Combo::parse(s).unwrap()
    }

    #[test]
    fn tap_is_one_press() {
        let mut r = Remapper::new(combo("3"));
        assert_eq!(r.handle(Down), vec![d(0x33)]);
        assert_eq!(r.handle(Up), vec![u(0x33)]);
    }

    #[test]
    fn many_fast_taps_each_produce_one_down_and_up() {
        let mut r = Remapper::new(combo("A"));
        let mut out = Vec::new();
        for _ in 0..20 {
            out.extend(r.handle(Down));
            out.extend(r.handle(Up));
        }
        assert_eq!(out.iter().filter(|a| a.down).count(), 20);
        assert_eq!(out.iter().filter(|a| !a.down).count(), 20);
    }

    #[test]
    fn hold_repeats_only_the_key() {
        let mut r = Remapper::new(combo("Ctrl+S"));
        assert_eq!(r.handle(Down), vec![d(0xA2), d(0x53)]);
        assert_eq!(r.handle(Down), vec![d(0x53)]);
        assert_eq!(r.handle(Down), vec![d(0x53)]);
        assert_eq!(r.handle(Up), vec![u(0x53), u(0xA2)]);
    }

    #[test]
    fn stray_up_does_nothing() {
        let mut r = Remapper::new(combo("3"));
        assert!(r.handle(Up).is_empty());
    }

    #[test]
    fn pause_releases_and_blocks() {
        let mut r = Remapper::new(combo("Shift"));
        r.handle(Down);
        assert_eq!(r.set_paused(true), vec![u(0xA0)]);
        assert!(r.handle(Down).is_empty());
        assert!(r.handle(Up).is_empty());
        assert!(r.set_paused(false).is_empty());
        assert_eq!(r.handle(Down), vec![d(0xA0)]);
    }

    #[test]
    fn changing_combo_or_quitting_releases_held_keys() {
        let mut r = Remapper::new(combo("Ctrl+Shift+S"));
        r.handle(Down);
        assert_eq!(r.set_combo(combo("B")), vec![u(0x53), u(0xA0), u(0xA2)]);
        r.handle(Down);
        assert_eq!(r.release_all(), vec![u(0x42)]);
        assert!(r.release_all().is_empty());
    }
}
