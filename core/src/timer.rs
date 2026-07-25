pub struct Timer {
    pub div: u16, // internal counter, upper 8 bits visible as DIV
    pub tima: u8,
    pub tma: u8,
    pub tac: u8,
    pub irq: bool,
    prev_and_result: bool,
    overflow_delay: i8, // -1 = none, counts down
}

impl Timer {
    pub fn new() -> Self {
        Timer {
            div: 0xAB00,
            tima: 0,
            tma: 0,
            tac: 0xF8,
            irq: false,
            prev_and_result: false,
            overflow_delay: -1,
        }
    }

    pub fn read_div(&self) -> u8 {
        (self.div >> 8) as u8
    }
    pub fn write_div(&mut self, _val: u8) {
        self.div = 0;
        self.update_edge();
    }

    fn freq_bit(&self) -> u16 {
        match self.tac & 0x03 {
            0 => 9,
            1 => 3,
            2 => 5,
            _ => 7,
        }
    }

    fn update_edge(&mut self) {
        let enabled = self.tac & 0x04 != 0;
        let bit = self.freq_bit();
        let cur = enabled && (self.div >> bit) & 1 != 0;
        if self.prev_and_result && !cur {
            // falling edge -> increment TIMA
            self.increment_tima();
        }
        self.prev_and_result = cur;
    }

    fn increment_tima(&mut self) {
        let (v, overflow) = self.tima.overflowing_add(1);
        self.tima = v;
        if overflow {
            self.overflow_delay = 4;
        }
    }

    pub fn write_tac(&mut self, val: u8) {
        self.tac = val;
        self.update_edge();
    }

    pub fn step(&mut self, cycles: u32) {
        for _ in 0..cycles {
            self.div = self.div.wrapping_add(1);
            self.update_edge();
            if self.overflow_delay > 0 {
                self.overflow_delay -= 1;
                if self.overflow_delay == 0 {
                    self.tima = self.tma;
                    self.irq = true;
                    self.overflow_delay = -1;
                }
            }
        }
    }
}
