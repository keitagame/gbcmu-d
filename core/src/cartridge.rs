use std::time::{SystemTime, UNIX_EPOCH};

/// Returns the current Unix time in seconds, used only for the MBC3 RTC.
/// `SystemTime::now()` panics on the `wasm32-unknown-unknown` target (no OS
/// clock available without a JS shim), so we fall back to a fixed epoch
/// there. This means MBC3 real-time-clock games will see time frozen in
/// browser (WASM) builds instead of crashing; every other platform (native
/// CUI/GUI, and the WebSocket-streaming `gb-web` server, which runs natively)
/// gets a real wall-clock RTC.
#[cfg(not(target_arch = "wasm32"))]
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[cfg(target_arch = "wasm32")]
fn now_secs() -> u64 {
    0
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum MbcType {
    None,
    Mbc1,
    Mbc2,
    Mbc3,
    Mbc5,
}

pub struct Cartridge {
    rom: Vec<u8>,
    ram: Vec<u8>,
    mbc: MbcType,
    has_battery: bool,
    #[allow(dead_code)]
    has_rtc: bool,
    rom_bank: usize,
    ram_bank: usize,
    ram_enabled: bool,
    banking_mode: u8, // MBC1 mode 0=ROM, 1=RAM
    rom_bank_count: usize,
    ram_bank_count: usize,
    pub is_cgb: bool,
    // RTC (MBC3)
    rtc_regs: [u8; 5], // S M H DL DH
    rtc_latch: [u8; 5],
    rtc_latch_state: u8,
    rtc_base: u64,
    pub title: String,
}

impl Cartridge {
    pub fn from_bytes(rom: Vec<u8>) -> Self {
        let cart_type = rom[0x147];
        let rom_size_code = rom[0x148];
        let ram_size_code = rom[0x149];
        let is_cgb = rom[0x143] & 0x80 != 0;

        let (mbc, has_battery, has_rtc) = match cart_type {
            0x00 => (MbcType::None, false, false),
            0x01 | 0x02 => (MbcType::Mbc1, false, false),
            0x03 => (MbcType::Mbc1, true, false),
            0x05 => (MbcType::Mbc2, false, false),
            0x06 => (MbcType::Mbc2, true, false),
            0x0F => (MbcType::Mbc3, true, true),
            0x10 => (MbcType::Mbc3, true, true),
            0x11 => (MbcType::Mbc3, false, false),
            0x12 => (MbcType::Mbc3, false, false),
            0x13 => (MbcType::Mbc3, true, false),
            0x19..=0x1E => (MbcType::Mbc5, cart_type == 0x1B || cart_type == 0x1E, false),
            _ => (MbcType::None, false, false),
        };

        let rom_bank_count = match rom_size_code {
            0x00..=0x08 => 2usize << rom_size_code,
            _ => 2,
        };
        let ram_bank_count = match ram_size_code {
            0x00 => 0,
            0x01 => 1,
            0x02 => 1,
            0x03 => 4,
            0x04 => 16,
            0x05 => 8,
            _ => 0,
        };
        let ram_size = match ram_size_code {
            0x00 => 0,
            0x01 => 2 * 1024,
            0x02 => 8 * 1024,
            0x03 => 32 * 1024,
            0x04 => 128 * 1024,
            0x05 => 64 * 1024,
            _ => 0,
        };
        let ram_size = if mbc == MbcType::Mbc2 { 512 } else { ram_size };

        let title_bytes = &rom[0x134..0x144];
        let title = title_bytes
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| b as char)
            .collect();

        let now = now_secs();

        Cartridge {
            rom,
            ram: vec![0u8; ram_size.max(1)],
            mbc,
            has_battery,
            has_rtc,
            rom_bank: 1,
            ram_bank: 0,
            ram_enabled: false,
            banking_mode: 0,
            rom_bank_count,
            ram_bank_count: ram_bank_count.max(1),
            is_cgb,
            rtc_regs: [0; 5],
            rtc_latch: [0; 5],
            rtc_latch_state: 0xFF,
            rtc_base: now,
            title,
        }
    }

    pub fn has_battery(&self) -> bool {
        self.has_battery
    }

    pub fn ram_data(&self) -> &[u8] {
        &self.ram
    }
    pub fn load_ram(&mut self, data: &[u8]) {
        let n = data.len().min(self.ram.len());
        self.ram[..n].copy_from_slice(&data[..n]);
    }

    pub fn read_rom(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x3FFF => {
                if self.mbc == MbcType::Mbc1 && self.banking_mode == 1 {
                    let bank0 = (self.ram_bank << 5) & (self.rom_bank_count - 1);
                    let off = bank0 * 0x4000 + addr as usize;
                    *self.rom.get(off).unwrap_or(&0xFF)
                } else {
                    *self.rom.get(addr as usize).unwrap_or(&0xFF)
                }
            }
            0x4000..=0x7FFF => {
                let bank = self.effective_rom_bank();
                let off = bank * 0x4000 + (addr as usize - 0x4000);
                *self.rom.get(off).unwrap_or(&0xFF)
            }
            _ => 0xFF,
        }
    }

    fn effective_rom_bank(&self) -> usize {
        let mask = self.rom_bank_count.saturating_sub(1).max(1);
        match self.mbc {
            MbcType::Mbc1 => {
                let mut b = self.rom_bank & 0x1F;
                if b == 0 {
                    b = 1;
                }
                let high = if self.banking_mode == 0 {
                    (self.ram_bank & 0x03) << 5
                } else {
                    0
                };
                (b | high) & mask
            }
            MbcType::Mbc5 => self.rom_bank & mask,
            MbcType::Mbc3 => {
                let mut b = self.rom_bank & 0x7F;
                if b == 0 {
                    b = 1;
                }
                b & mask
            }
            MbcType::Mbc2 => {
                let mut b = self.rom_bank & 0x0F;
                if b == 0 {
                    b = 1;
                }
                b & mask
            }
            MbcType::None => 1,
        }
    }

    pub fn write_rom(&mut self, addr: u16, val: u8) {
        match self.mbc {
            MbcType::None => {}
            MbcType::Mbc1 => match addr {
                0x0000..=0x1FFF => self.ram_enabled = (val & 0x0F) == 0x0A,
                0x2000..=0x3FFF => {
                    let v = val & 0x1F;
                    self.rom_bank = v as usize;
                }
                0x4000..=0x5FFF => {
                    self.ram_bank = (val & 0x03) as usize;
                }
                0x6000..=0x7FFF => {
                    self.banking_mode = val & 0x01;
                }
                _ => {}
            },
            MbcType::Mbc2 => match addr {
                0x0000..=0x3FFF => {
                    if addr & 0x0100 == 0 {
                        self.ram_enabled = (val & 0x0F) == 0x0A;
                    } else {
                        self.rom_bank = (val & 0x0F) as usize;
                    }
                }
                _ => {}
            },
            MbcType::Mbc3 => match addr {
                0x0000..=0x1FFF => self.ram_enabled = (val & 0x0F) == 0x0A,
                0x2000..=0x3FFF => {
                    let mut v = val & 0x7F;
                    if v == 0 {
                        v = 1;
                    }
                    self.rom_bank = v as usize;
                }
                0x4000..=0x5FFF => {
                    self.ram_bank = val as usize;
                }
                0x6000..=0x7FFF => {
                    if self.rtc_latch_state == 0x00 && val == 0x01 {
                        self.latch_rtc();
                    }
                    self.rtc_latch_state = val;
                }
                _ => {}
            },
            MbcType::Mbc5 => match addr {
                0x0000..=0x1FFF => self.ram_enabled = (val & 0x0F) == 0x0A,
                0x2000..=0x2FFF => {
                    self.rom_bank = (self.rom_bank & 0x100) | val as usize;
                }
                0x3000..=0x3FFF => {
                    self.rom_bank = (self.rom_bank & 0xFF) | (((val & 1) as usize) << 8);
                }
                0x4000..=0x5FFF => {
                    self.ram_bank = (val & 0x0F) as usize;
                }
                _ => {}
            },
        }
    }

    fn latch_rtc(&mut self) {
        let elapsed = now_secs().saturating_sub(self.rtc_base);
        let s = elapsed % 60;
        let m = (elapsed / 60) % 60;
        let h = (elapsed / 3600) % 24;
        let d = elapsed / 86400;
        self.rtc_latch[0] = s as u8;
        self.rtc_latch[1] = m as u8;
        self.rtc_latch[2] = h as u8;
        self.rtc_latch[3] = (d & 0xFF) as u8;
        self.rtc_latch[4] = ((d >> 8) & 0x01) as u8;
    }

    pub fn read_ram(&self, addr: u16) -> u8 {
        if !self.ram_enabled {
            return 0xFF;
        }
        if self.mbc == MbcType::Mbc3 && self.ram_bank >= 0x08 && self.ram_bank <= 0x0C {
            return self.rtc_latch[self.ram_bank - 0x08];
        }
        if self.mbc == MbcType::Mbc2 {
            let off = (addr as usize - 0xA000) & 0x1FF;
            return self.ram.get(off).copied().unwrap_or(0xFF) | 0xF0;
        }
        let bank = if self.mbc == MbcType::Mbc1 && self.banking_mode == 0 {
            0
        } else {
            self.ram_bank % self.ram_bank_count.max(1)
        };
        let off = bank * 0x2000 + (addr as usize - 0xA000);
        self.ram.get(off).copied().unwrap_or(0xFF)
    }

    pub fn write_ram(&mut self, addr: u16, val: u8) {
        if !self.ram_enabled {
            return;
        }
        if self.mbc == MbcType::Mbc3 && self.ram_bank >= 0x08 && self.ram_bank <= 0x0C {
            self.rtc_regs[self.ram_bank - 0x08] = val;
            return;
        }
        if self.mbc == MbcType::Mbc2 {
            let off = (addr as usize - 0xA000) & 0x1FF;
            if let Some(b) = self.ram.get_mut(off) {
                *b = val & 0x0F;
            }
            return;
        }
        let bank = if self.mbc == MbcType::Mbc1 && self.banking_mode == 0 {
            0
        } else {
            self.ram_bank % self.ram_bank_count.max(1)
        };
        let off = bank * 0x2000 + (addr as usize - 0xA000);
        if let Some(b) = self.ram.get_mut(off) {
            *b = val;
        }
    }
}
