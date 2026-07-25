// Simplified APU: implements the 4 classic Game Boy channels well enough to
// produce recognizable audio, output as f32 stereo samples at a configurable
// sample rate via a ring buffer that frontends can drain.

const DUTY_TABLE: [[u8; 8]; 4] = [
    [0, 0, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 0, 0, 1, 1, 1],
    [0, 1, 1, 1, 1, 1, 1, 0],
];

#[derive(Default)]
struct Square {
    enabled: bool,
    duty: u8,
    duty_pos: u8,
    length: u8,
    length_enable: bool,
    freq: u16,
    timer: i32,
    // envelope
    vol_init: u8,
    vol: u8,
    env_dir: bool,
    env_period: u8,
    env_timer: u8,
    // sweep (ch1 only)
    sweep_period: u8,
    sweep_timer: u8,
    sweep_dir: bool,
    sweep_shift: u8,
    sweep_enabled: bool,
    shadow_freq: u16,
    has_sweep: bool,
}

impl Square {
    fn trigger(&mut self) {
        self.enabled = true;
        if self.length == 0 {
            self.length = 64;
        }
        self.timer = ((2048 - self.freq as i32) * 4).max(1);
        self.vol = self.vol_init;
        self.env_timer = self.env_period;
        self.shadow_freq = self.freq;
        self.sweep_timer = if self.sweep_period == 0 { 8 } else { self.sweep_period };
        self.sweep_enabled = self.sweep_period != 0 || self.sweep_shift != 0;
        if self.sweep_shift != 0 {
            self.calc_sweep();
        }
    }

    fn calc_sweep(&mut self) -> u16 {
        let delta = self.shadow_freq >> self.sweep_shift;
        let new_freq = if self.sweep_dir {
            self.shadow_freq.saturating_sub(delta)
        } else {
            self.shadow_freq + delta
        };
        if new_freq > 2047 {
            self.enabled = false;
        }
        new_freq
    }

    fn step(&mut self, cycles: i32) {
        if !self.enabled {
            return;
        }
        self.timer -= cycles;
        while self.timer <= 0 {
            self.timer += ((2048 - self.freq as i32) * 4).max(1);
            self.duty_pos = (self.duty_pos + 1) % 8;
        }
    }

    fn sample(&self) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        let bit = DUTY_TABLE[self.duty as usize][self.duty_pos as usize];
        if bit == 1 {
            (self.vol as f32) / 15.0
        } else {
            0.0
        }
    }
}

#[derive(Default)]
struct Wave {
    enabled: bool,
    dac_on: bool,
    length: u16,
    length_enable: bool,
    freq: u16,
    timer: i32,
    volume_shift: u8,
    position: u8,
    ram: [u8; 16],
}

impl Wave {
    fn trigger(&mut self) {
        self.enabled = self.dac_on;
        if self.length == 0 {
            self.length = 256;
        }
        self.timer = ((2048 - self.freq as i32) * 2).max(1);
        self.position = 0;
    }
    fn step(&mut self, cycles: i32) {
        if !self.enabled {
            return;
        }
        self.timer -= cycles;
        while self.timer <= 0 {
            self.timer += ((2048 - self.freq as i32) * 2).max(1);
            self.position = (self.position + 1) % 32;
        }
    }
    fn sample(&self) -> f32 {
        if !self.enabled || self.volume_shift == 0 {
            return 0.0;
        }
        let byte = self.ram[(self.position / 2) as usize];
        let nibble = if self.position % 2 == 0 { byte >> 4 } else { byte & 0x0F };
        let shifted = nibble >> (self.volume_shift - 1);
        (shifted as f32) / 15.0
    }
}

#[derive(Default)]
struct Noise {
    enabled: bool,
    length: u8,
    length_enable: bool,
    vol_init: u8,
    vol: u8,
    env_dir: bool,
    env_period: u8,
    env_timer: u8,
    clock_shift: u8,
    width_mode: bool,
    divisor_code: u8,
    lfsr: u16,
    timer: i32,
}

impl Noise {
    fn divisor(&self) -> i32 {
        match self.divisor_code {
            0 => 8,
            n => (n as i32) * 16,
        }
    }
    fn trigger(&mut self) {
        self.enabled = true;
        if self.length == 0 {
            self.length = 64;
        }
        self.vol = self.vol_init;
        self.env_timer = self.env_period;
        self.lfsr = 0x7FFF;
        self.timer = self.divisor() << self.clock_shift;
    }
    fn step(&mut self, cycles: i32) {
        if !self.enabled {
            return;
        }
        self.timer -= cycles;
        while self.timer <= 0 {
            self.timer += (self.divisor() << self.clock_shift).max(1);
            let bit = (self.lfsr & 1) ^ ((self.lfsr >> 1) & 1);
            self.lfsr = (self.lfsr >> 1) | (bit << 14);
            if self.width_mode {
                self.lfsr = (self.lfsr & !0x40) | (bit << 6);
            }
        }
    }
    fn sample(&self) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        if self.lfsr & 1 == 0 {
            (self.vol as f32) / 15.0
        } else {
            0.0
        }
    }
}

pub struct Apu {
    ch1: Square,
    ch2: Square,
    ch3: Wave,
    ch4: Noise,
    nr50: u8,
    nr51: u8,
    power: bool,
    frame_seq_timer: i32,
    frame_seq_step: u8,
    pub sample_rate: u32,
    cycle_acc: f32,
    cycles_per_sample: f32,
    pub buffer: Vec<f32>, // interleaved stereo
}

const CPU_FREQ: f32 = 4_194_304.0;

impl Apu {
    pub fn new(sample_rate: u32) -> Self {
        Apu {
            ch1: Square { has_sweep: true, ..Default::default() },
            ch2: Square::default(),
            ch3: Wave::default(),
            ch4: Noise::default(),
            nr50: 0x77,
            nr51: 0xF3,
            power: true,
            frame_seq_timer: 8192,
            frame_seq_step: 0,
            sample_rate,
            cycle_acc: 0.0,
            cycles_per_sample: CPU_FREQ / sample_rate as f32,
            buffer: Vec::new(),
        }
    }

    pub fn read(&self, addr: u16) -> u8 {
        match addr {
            0xFF10 => {
                (self.ch1.sweep_period << 4) | (if self.ch1.sweep_dir { 0x08 } else { 0 }) | self.ch1.sweep_shift | 0x80
            }
            0xFF11 => (self.ch1.duty << 6) | 0x3F,
            0xFF12 => (self.ch1.vol_init << 4) | (if self.ch1.env_dir { 0x08 } else { 0 }) | self.ch1.env_period,
            0xFF13 => 0xFF,
            0xFF14 => if self.ch1.length_enable { 0xFF } else { 0xBF },
            0xFF16 => (self.ch2.duty << 6) | 0x3F,
            0xFF17 => (self.ch2.vol_init << 4) | (if self.ch2.env_dir { 0x08 } else { 0 }) | self.ch2.env_period,
            0xFF19 => if self.ch2.length_enable { 0xFF } else { 0xBF },
            0xFF1A => if self.ch3.dac_on { 0xFF } else { 0x7F },
            0xFF1C => (self.ch3.volume_shift << 5) | 0x9F,
            0xFF1E => if self.ch3.length_enable { 0xFF } else { 0xBF },
            0xFF21 => (self.ch4.vol_init << 4) | (if self.ch4.env_dir { 0x08 } else { 0 }) | self.ch4.env_period,
            0xFF22 => (self.ch4.clock_shift << 4) | (if self.ch4.width_mode { 0x08 } else { 0 }) | self.ch4.divisor_code,
            0xFF23 => if self.ch4.length_enable { 0xFF } else { 0xBF },
            0xFF24 => self.nr50,
            0xFF25 => self.nr51,
            0xFF26 => {
                let mut v = if self.power { 0x80 } else { 0 };
                v |= if self.ch1.enabled { 1 } else { 0 };
                v |= if self.ch2.enabled { 2 } else { 0 };
                v |= if self.ch3.enabled { 4 } else { 0 };
                v |= if self.ch4.enabled { 8 } else { 0 };
                v | 0x70
            }
            0xFF30..=0xFF3F => self.ch3.ram[(addr - 0xFF30) as usize],
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, addr: u16, val: u8) {
        if !self.power && addr != 0xFF26 && !(0xFF30..=0xFF3F).contains(&addr) {
            return;
        }
        match addr {
            0xFF10 => {
                self.ch1.sweep_period = (val >> 4) & 0x07;
                self.ch1.sweep_dir = val & 0x08 != 0;
                self.ch1.sweep_shift = val & 0x07;
            }
            0xFF11 => {
                self.ch1.duty = (val >> 6) & 0x03;
                self.ch1.length = 64 - (val & 0x3F);
            }
            0xFF12 => {
                self.ch1.vol_init = (val >> 4) & 0x0F;
                self.ch1.env_dir = val & 0x08 != 0;
                self.ch1.env_period = val & 0x07;
            }
            0xFF13 => self.ch1.freq = (self.ch1.freq & 0x700) | val as u16,
            0xFF14 => {
                self.ch1.freq = (self.ch1.freq & 0xFF) | (((val & 0x07) as u16) << 8);
                self.ch1.length_enable = val & 0x40 != 0;
                if val & 0x80 != 0 {
                    self.ch1.trigger();
                }
            }
            0xFF16 => {
                self.ch2.duty = (val >> 6) & 0x03;
                self.ch2.length = 64 - (val & 0x3F);
            }
            0xFF17 => {
                self.ch2.vol_init = (val >> 4) & 0x0F;
                self.ch2.env_dir = val & 0x08 != 0;
                self.ch2.env_period = val & 0x07;
            }
            0xFF18 => self.ch2.freq = (self.ch2.freq & 0x700) | val as u16,
            0xFF19 => {
                self.ch2.freq = (self.ch2.freq & 0xFF) | (((val & 0x07) as u16) << 8);
                self.ch2.length_enable = val & 0x40 != 0;
                if val & 0x80 != 0 {
                    self.ch2.trigger();
                }
            }
            0xFF1A => {
                self.ch3.dac_on = val & 0x80 != 0;
                if !self.ch3.dac_on {
                    self.ch3.enabled = false;
                }
            }
            0xFF1B => self.ch3.length = 256 - val as u16,
            0xFF1C => self.ch3.volume_shift = (val >> 5) & 0x03,
            0xFF1D => self.ch3.freq = (self.ch3.freq & 0x700) | val as u16,
            0xFF1E => {
                self.ch3.freq = (self.ch3.freq & 0xFF) | (((val & 0x07) as u16) << 8);
                self.ch3.length_enable = val & 0x40 != 0;
                if val & 0x80 != 0 {
                    self.ch3.trigger();
                }
            }
            0xFF20 => self.ch4.length = 64 - (val & 0x3F),
            0xFF21 => {
                self.ch4.vol_init = (val >> 4) & 0x0F;
                self.ch4.env_dir = val & 0x08 != 0;
                self.ch4.env_period = val & 0x07;
            }
            0xFF22 => {
                self.ch4.clock_shift = (val >> 4) & 0x0F;
                self.ch4.width_mode = val & 0x08 != 0;
                self.ch4.divisor_code = val & 0x07;
            }
            0xFF23 => {
                self.ch4.length_enable = val & 0x40 != 0;
                if val & 0x80 != 0 {
                    self.ch4.trigger();
                }
            }
            0xFF24 => self.nr50 = val,
            0xFF25 => self.nr51 = val,
            0xFF26 => {
                self.power = val & 0x80 != 0;
            }
            0xFF30..=0xFF3F => self.ch3.ram[(addr - 0xFF30) as usize] = val,
            _ => {}
        }
    }

    fn step_length(&mut self) {
        if self.ch1.length_enable && self.ch1.length > 0 {
            self.ch1.length -= 1;
            if self.ch1.length == 0 {
                self.ch1.enabled = false;
            }
        }
        if self.ch2.length_enable && self.ch2.length > 0 {
            self.ch2.length -= 1;
            if self.ch2.length == 0 {
                self.ch2.enabled = false;
            }
        }
        if self.ch3.length_enable && self.ch3.length > 0 {
            self.ch3.length -= 1;
            if self.ch3.length == 0 {
                self.ch3.enabled = false;
            }
        }
        if self.ch4.length_enable && self.ch4.length > 0 {
            self.ch4.length -= 1;
            if self.ch4.length == 0 {
                self.ch4.enabled = false;
            }
        }
    }

    fn step_envelope(&mut self) {
        for env in [0, 1, 2] {
            match env {
                0 => {
                    if self.ch1.env_period != 0 {
                        if self.ch1.env_timer > 0 {
                            self.ch1.env_timer -= 1;
                        }
                        if self.ch1.env_timer == 0 {
                            self.ch1.env_timer = self.ch1.env_period;
                            if self.ch1.env_dir && self.ch1.vol < 15 {
                                self.ch1.vol += 1;
                            } else if !self.ch1.env_dir && self.ch1.vol > 0 {
                                self.ch1.vol -= 1;
                            }
                        }
                    }
                }
                1 => {
                    if self.ch2.env_period != 0 {
                        if self.ch2.env_timer > 0 {
                            self.ch2.env_timer -= 1;
                        }
                        if self.ch2.env_timer == 0 {
                            self.ch2.env_timer = self.ch2.env_period;
                            if self.ch2.env_dir && self.ch2.vol < 15 {
                                self.ch2.vol += 1;
                            } else if !self.ch2.env_dir && self.ch2.vol > 0 {
                                self.ch2.vol -= 1;
                            }
                        }
                    }
                }
                _ => {
                    if self.ch4.env_period != 0 {
                        if self.ch4.env_timer > 0 {
                            self.ch4.env_timer -= 1;
                        }
                        if self.ch4.env_timer == 0 {
                            self.ch4.env_timer = self.ch4.env_period;
                            if self.ch4.env_dir && self.ch4.vol < 15 {
                                self.ch4.vol += 1;
                            } else if !self.ch4.env_dir && self.ch4.vol > 0 {
                                self.ch4.vol -= 1;
                            }
                        }
                    }
                }
            }
        }
    }

    fn step_sweep(&mut self) {
        if !self.ch1.has_sweep || !self.ch1.sweep_enabled {
            return;
        }
        if self.ch1.sweep_timer > 0 {
            self.ch1.sweep_timer -= 1;
        }
        if self.ch1.sweep_timer == 0 {
            self.ch1.sweep_timer = if self.ch1.sweep_period == 0 { 8 } else { self.ch1.sweep_period };
            if self.ch1.sweep_period != 0 {
                let new_freq = self.ch1.calc_sweep();
                if new_freq <= 2047 && self.ch1.sweep_shift != 0 {
                    self.ch1.freq = new_freq;
                    self.ch1.shadow_freq = new_freq;
                    self.ch1.calc_sweep();
                }
            }
        }
    }

    /// Advance APU by `cycles` T-cycles (already in double-speed-adjusted single-speed units).
    pub fn step(&mut self, cycles: u32) {
        if !self.power {
            return;
        }
        let c = cycles as i32;
        self.ch1.step(c);
        self.ch2.step(c);
        self.ch3.step(c);
        self.ch4.step(c);

        self.frame_seq_timer -= c;
        while self.frame_seq_timer <= 0 {
            self.frame_seq_timer += 8192;
            match self.frame_seq_step {
                0 | 4 => self.step_length(),
                2 | 6 => {
                    self.step_length();
                    self.step_sweep();
                }
                7 => self.step_envelope(),
                _ => {}
            }
            self.frame_seq_step = (self.frame_seq_step + 1) % 8;
        }

        self.cycle_acc += cycles as f32;
        while self.cycle_acc >= self.cycles_per_sample {
            self.cycle_acc -= self.cycles_per_sample;
            self.push_sample();
        }
    }

    fn push_sample(&mut self) {
        let s1 = self.ch1.sample();
        let s2 = self.ch2.sample();
        let s3 = self.ch3.sample();
        let s4 = self.ch4.sample();

        let mut left = 0.0f32;
        let mut right = 0.0f32;
        if self.nr51 & 0x10 != 0 {
            left += s1;
        }
        if self.nr51 & 0x20 != 0 {
            left += s2;
        }
        if self.nr51 & 0x40 != 0 {
            left += s3;
        }
        if self.nr51 & 0x80 != 0 {
            left += s4;
        }
        if self.nr51 & 0x01 != 0 {
            right += s1;
        }
        if self.nr51 & 0x02 != 0 {
            right += s2;
        }
        if self.nr51 & 0x04 != 0 {
            right += s3;
        }
        if self.nr51 & 0x08 != 0 {
            right += s4;
        }

        let left_vol = ((self.nr50 >> 4) & 0x07) as f32 / 7.0;
        let right_vol = (self.nr50 & 0x07) as f32 / 7.0;
        left = (left / 4.0) * left_vol;
        right = (right / 4.0) * right_vol;

        self.buffer.push(left);
        self.buffer.push(right);
        if self.buffer.len() > self.sample_rate as usize * 2 {
            // avoid unbounded growth if consumer isn't draining
            let excess = self.buffer.len() - self.sample_rate as usize;
            self.buffer.drain(0..excess);
        }
    }

    pub fn drain(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.buffer)
    }
}
