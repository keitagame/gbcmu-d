#[derive(Default, Clone, Copy)]
pub struct JoypadState {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub a: bool,
    pub b: bool,
    pub select: bool,
    pub start: bool,
}

pub struct Joypad {
    pub select_buttons: bool, // bit5 = 0 selects action buttons
    pub select_dpad: bool,    // bit4 = 0 selects dpad
    pub state: JoypadState,
    pub irq: bool,
}

impl Joypad {
    pub fn new() -> Self {
        Joypad {
            select_buttons: false,
            select_dpad: false,
            state: JoypadState::default(),
            irq: false,
        }
    }

    pub fn read(&self) -> u8 {
        let mut v = 0xC0;
        if !self.select_buttons {
            v |= 0x20;
        }
        if !self.select_dpad {
            v |= 0x10;
        }
        let mut lower = 0x0F;
        if !self.select_dpad {
            if self.state.right {
                lower &= !0x01;
            }
            if self.state.left {
                lower &= !0x02;
            }
            if self.state.up {
                lower &= !0x04;
            }
            if self.state.down {
                lower &= !0x08;
            }
        }
        if !self.select_buttons {
            if self.state.a {
                lower &= !0x01;
            }
            if self.state.b {
                lower &= !0x02;
            }
            if self.state.select {
                lower &= !0x04;
            }
            if self.state.start {
                lower &= !0x08;
            }
        }
        v | lower
    }

    pub fn write(&mut self, val: u8) {
        self.select_buttons = val & 0x20 != 0;
        self.select_dpad = val & 0x10 != 0;
    }

    pub fn set_state(&mut self, new_state: JoypadState) {
        // detect any newly pressed button for interrupt (simplified: any change to pressed)
        let old = self.state;
        self.state = new_state;
        let any_new_press = (new_state.up && !old.up)
            || (new_state.down && !old.down)
            || (new_state.left && !old.left)
            || (new_state.right && !old.right)
            || (new_state.a && !old.a)
            || (new_state.b && !old.b)
            || (new_state.select && !old.select)
            || (new_state.start && !old.start);
        if any_new_press {
            self.irq = true;
        }
    }
}
