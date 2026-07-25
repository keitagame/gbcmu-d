use crate::apu::Apu;
use crate::cartridge::Cartridge;
use crate::joypad::{Joypad, JoypadState};
use crate::ppu::Ppu;
use crate::timer::Timer;

pub struct Mmu {
    pub cart: Cartridge,
    pub ppu: Ppu,
    pub apu: Apu,
    pub timer: Timer,
    pub joypad: Joypad,
    wram: [[u8; 0x1000]; 8], // bank0 fixed + banks1-7 switchable (CGB)
    wram_bank: usize,
    hram: [u8; 0x7F],
    pub ie: u8,
    pub if_: u8,
    serial_data: u8,
    serial_ctrl: u8,
    pub is_cgb: bool,
    pub double_speed: bool,
    prepare_speed_switch: bool,
    // HDMA (CGB)
    hdma_src: u16,
    hdma_dst: u16,
    hdma_len: u8,
    hdma_active: bool,
    hdma_hblank_mode: bool,
    dma_active: bool,
    dma_src_base: u8,
    dma_progress: u16,
}

impl Mmu {
    pub fn new(cart: Cartridge, sample_rate: u32) -> Self {
        let is_cgb = cart.is_cgb;
        Mmu {
            cart,
            ppu: Ppu::new(is_cgb),
            apu: Apu::new(sample_rate),
            timer: Timer::new(),
            joypad: Joypad::new(),
            wram: [[0; 0x1000]; 8],
            wram_bank: 1,
            hram: [0; 0x7F],
            ie: 0,
            if_: 0xE1,
            serial_data: 0,
            serial_ctrl: 0,
            is_cgb,
            double_speed: false,
            prepare_speed_switch: false,
            hdma_src: 0,
            hdma_dst: 0,
            hdma_len: 0xFF,
            hdma_active: false,
            hdma_hblank_mode: false,
            dma_active: false,
            dma_src_base: 0,
            dma_progress: 0,
        }
    }

    pub fn set_joypad_state(&mut self, state: JoypadState) {
        self.joypad.set_state(state);
    }

    pub fn read(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x7FFF => self.cart.read_rom(addr),
            0x8000..=0x9FFF => {
                if self.dma_active {
                    return 0xFF;
                }
                self.ppu.vram_read(addr)
            }
            0xA000..=0xBFFF => self.cart.read_ram(addr),
            0xC000..=0xCFFF => self.wram[0][(addr - 0xC000) as usize],
            0xD000..=0xDFFF => self.wram[self.wram_bank][(addr - 0xD000) as usize],
            0xE000..=0xEFFF => self.wram[0][(addr - 0xE000) as usize],
            0xF000..=0xFDFF => self.wram[self.wram_bank][(addr - 0xF000) as usize],
            0xFE00..=0xFE9F => {
                if self.dma_active {
                    0xFF
                } else {
                    self.ppu.oam[(addr - 0xFE00) as usize]
                }
            }
            0xFEA0..=0xFEFF => 0xFF,
            0xFF00 => self.joypad.read(),
            0xFF01 => self.serial_data,
            0xFF02 => self.serial_ctrl | 0x7E,
            0xFF04 => self.timer.read_div(),
            0xFF05 => self.timer.tima,
            0xFF06 => self.timer.tma,
            0xFF07 => self.timer.tac | 0xF8,
            0xFF0F => self.if_ | 0xE0,
            0xFF10..=0xFF3F => self.apu.read(addr),
            0xFF40..=0xFF45 | 0xFF47..=0xFF4B => self.ppu.read_io(addr),
            0xFF4D => {
                (if self.double_speed { 0x80 } else { 0 }) | (if self.prepare_speed_switch { 1 } else { 0 }) | 0x7E
            }
            0xFF4F => self.ppu.read_io(addr),
            0xFF51..=0xFF55 => self.read_hdma(addr),
            0xFF68..=0xFF6B => self.ppu.read_io(addr),
            0xFF70 => self.wram_bank as u8 | 0xF8,
            0xFF80..=0xFFFE => self.hram[(addr - 0xFF80) as usize],
            0xFFFF => self.ie,
            _ => 0xFF,
        }
    }

    pub fn read16(&self, addr: u16) -> u16 {
        let lo = self.read(addr) as u16;
        let hi = self.read(addr.wrapping_add(1)) as u16;
        lo | (hi << 8)
    }

    pub fn write(&mut self, addr: u16, val: u8) {
        match addr {
            0x0000..=0x7FFF => self.cart.write_rom(addr, val),
            0x8000..=0x9FFF => {
                if !self.dma_active {
                    self.ppu.vram_write(addr, val)
                }
            }
            0xA000..=0xBFFF => self.cart.write_ram(addr, val),
            0xC000..=0xCFFF => self.wram[0][(addr - 0xC000) as usize] = val,
            0xD000..=0xDFFF => self.wram[self.wram_bank][(addr - 0xD000) as usize] = val,
            0xE000..=0xEFFF => self.wram[0][(addr - 0xE000) as usize] = val,
            0xF000..=0xFDFF => self.wram[self.wram_bank][(addr - 0xF000) as usize] = val,
            0xFE00..=0xFE9F => {
                if !self.dma_active {
                    self.ppu.oam[(addr - 0xFE00) as usize] = val
                }
            }
            0xFEA0..=0xFEFF => {}
            0xFF00 => self.joypad.write(val),
            0xFF01 => self.serial_data = val,
            0xFF02 => self.serial_ctrl = val,
            0xFF04 => self.timer.write_div(val),
            0xFF05 => self.timer.tima = val,
            0xFF06 => self.timer.tma = val,
            0xFF07 => self.timer.write_tac(val),
            0xFF0F => self.if_ = val,
            0xFF10..=0xFF3F => self.apu.write(addr, val),
            0xFF46 => self.start_dma(val),
            0xFF40..=0xFF45 | 0xFF47..=0xFF4B => self.ppu.write_io(addr, val),
            0xFF4D => {
                if val & 0x01 != 0 {
                    self.prepare_speed_switch = true;
                }
            }
            0xFF4F => self.ppu.write_io(addr, val),
            0xFF51..=0xFF55 => self.write_hdma(addr, val),
            0xFF68..=0xFF6B => self.ppu.write_io(addr, val),
            0xFF70 => {
                let b = (val & 0x07) as usize;
                self.wram_bank = if b == 0 { 1 } else { b };
            }
            0xFF80..=0xFFFE => self.hram[(addr - 0xFF80) as usize] = val,
            0xFFFF => self.ie = val,
            _ => {}
        }
    }

    pub fn write16(&mut self, addr: u16, val: u16) {
        self.write(addr, val as u8);
        self.write(addr.wrapping_add(1), (val >> 8) as u8);
    }

    fn start_dma(&mut self, val: u8) {
        self.dma_src_base = val;
        self.dma_active = true;
        self.dma_progress = 0;
    }

    /// Called each M-cycle-group by the CPU stepper to progress OAM DMA.
    fn tick_dma(&mut self, cycles: u32) {
        if !self.dma_active {
            return;
        }
        // 1 byte transferred per 4 T-cycles, 160 bytes total (640 cycles)
        let mut remaining = cycles;
        while remaining >= 4 && self.dma_active {
            let src = (self.dma_src_base as u16) << 8 | self.dma_progress;
            let byte = self.dma_source_read(src);
            self.ppu.oam[self.dma_progress as usize] = byte;
            self.dma_progress += 1;
            if self.dma_progress >= 160 {
                self.dma_active = false;
            }
            remaining -= 4;
        }
    }

    fn dma_source_read(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x7FFF => self.cart.read_rom(addr),
            0x8000..=0x9FFF => self.ppu.vram_read(addr),
            0xA000..=0xBFFF => self.cart.read_ram(addr),
            0xC000..=0xCFFF => self.wram[0][(addr - 0xC000) as usize],
            0xD000..=0xDFFF => self.wram[self.wram_bank][(addr - 0xD000) as usize],
            0xE000..=0xFDFF => self.wram[0][(addr - 0xE000) as usize % 0x1000],
            _ => 0xFF,
        }
    }

    fn read_hdma(&self, addr: u16) -> u8 {
        match addr {
            0xFF55 => {
                if self.hdma_active {
                    self.hdma_len
                } else {
                    0xFF
                }
            }
            _ => 0xFF,
        }
    }

    fn write_hdma(&mut self, addr: u16, val: u8) {
        match addr {
            0xFF51 => self.hdma_src = (self.hdma_src & 0x00FF) | ((val as u16) << 8),
            0xFF52 => self.hdma_src = (self.hdma_src & 0xFF00) | (val as u16 & 0xF0),
            0xFF53 => self.hdma_dst = (self.hdma_dst & 0x00FF) | (((val & 0x1F) as u16) << 8),
            0xFF54 => self.hdma_dst = (self.hdma_dst & 0xFF00) | (val as u16 & 0xF0),
            0xFF55 => {
                let length = ((val & 0x7F) as u16 + 1) * 16;
                let hblank_mode = val & 0x80 != 0;
                if self.hdma_active && !hblank_mode {
                    // writing 0 to bit7 while active stops it
                    self.hdma_active = false;
                    self.hdma_len = 0xFF;
                    return;
                }
                self.hdma_len = ((length / 16) - 1) as u8;
                self.hdma_hblank_mode = hblank_mode;
                if !hblank_mode {
                    // General purpose DMA: do it immediately
                    self.do_hdma_block(length);
                    self.hdma_len = 0xFF;
                } else {
                    self.hdma_active = true;
                }
            }
            _ => {}
        }
    }

    fn do_hdma_block(&mut self, len: u16) {
        let dst_base = 0x8000u16 + (self.hdma_dst & 0x1FF0);
        for i in 0..len {
            let src = self.hdma_src.wrapping_add(i);
            let dst = dst_base.wrapping_add(i);
            let byte = self.dma_source_read(src);
            if dst >= 0x8000 && dst <= 0x9FFF {
                self.ppu.vram_write(dst, byte);
            }
        }
        self.hdma_src = self.hdma_src.wrapping_add(len);
        self.hdma_dst = self.hdma_dst.wrapping_add(len) & 0x1FFF;
    }

    /// Called on entering HBlank when hdma active in hblank mode; transfers 16 bytes.
    pub fn hdma_hblank_tick(&mut self) {
        if !self.hdma_active {
            return;
        }
        self.do_hdma_block(16);
        if self.hdma_len == 0 {
            self.hdma_active = false;
            self.hdma_len = 0xFF;
        } else {
            self.hdma_len -= 1;
        }
    }

    pub fn hdma_in_progress(&self) -> bool {
        self.hdma_active
    }

    pub fn commit_speed_switch(&mut self) -> bool {
        if self.prepare_speed_switch {
            self.double_speed = !self.double_speed;
            self.prepare_speed_switch = false;
            true
        } else {
            false
        }
    }

    pub fn wants_speed_switch(&self) -> bool {
        self.prepare_speed_switch
    }

    /// Advance timer, ppu, apu, dma given a number of T-cycles already elapsed
    /// on the real hardware clock (i.e. single-speed T-cycles). Call once per
    /// CPU instruction with the M-cycle count * 4.
    pub fn tick_components(&mut self, tcycles: u32) {
        self.timer.step(tcycles);
        if self.timer.irq {
            self.if_ |= 0x04;
            self.timer.irq = false;
        }
        self.tick_dma(tcycles);

        // PPU and APU run at single-speed rate even in double speed mode,
        // so divide by 2 if double speed (caller passes real elapsed tcycles
        // already in CPU clock domain; PPU/APU use "dots" which are fixed).
        let ppu_cycles = if self.double_speed { tcycles / 2 } else { tcycles };
        let before_mode = self.ppu.read_io(0xFF41) & 0x03;
        self.ppu.step(ppu_cycles);
        let after_mode = self.ppu.read_io(0xFF41) & 0x03;
        if before_mode != 0 && after_mode == 0 {
            // entered HBlank
            self.hdma_hblank_tick();
        }
        if self.ppu.vblank_irq {
            self.if_ |= 0x01;
            self.ppu.vblank_irq = false;
        }
        if self.ppu.stat_irq {
            self.if_ |= 0x02;
            self.ppu.stat_irq = false;
        }

        self.apu.step(ppu_cycles);

        if self.joypad.irq {
            self.if_ |= 0x10;
            self.joypad.irq = false;
        }
    }
}
