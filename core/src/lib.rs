pub mod apu;
pub mod cartridge;
pub mod cpu;
pub mod joypad;
pub mod mmu;
pub mod ppu;
pub mod registers;
pub mod timer;

use cartridge::Cartridge;
use cpu::Cpu;
use joypad::JoypadState;
use mmu::Mmu;

pub const CYCLES_PER_FRAME: u32 = 70224; // single-speed T-cycles per frame @ 59.7275Hz

pub struct GameBoy {
    pub cpu: Cpu,
    pub mmu: Mmu,
}

impl GameBoy {
    pub fn new(rom: Vec<u8>, sample_rate: u32) -> Self {
        let cart = Cartridge::from_bytes(rom);
        let mmu = Mmu::new(cart, sample_rate);
        let mut cpu = Cpu::new();
        if mmu.is_cgb {
            cpu.reg.a = 0x11;
        }
        GameBoy { cpu, mmu }
    }

    pub fn is_cgb(&self) -> bool {
        self.mmu.is_cgb
    }

    pub fn set_joypad(&mut self, state: JoypadState) {
        self.mmu.set_joypad_state(state);
    }

    /// Runs the emulator for approximately one video frame's worth of cycles.
    /// Returns when a VBlank has occurred (frame ready) or the cycle budget
    /// is exhausted, whichever comes first.
    pub fn run_frame(&mut self) {
        let target = if self.mmu.double_speed {
            CYCLES_PER_FRAME * 2
        } else {
            CYCLES_PER_FRAME
        };
        let mut cycles_done: u32 = 0;
        while cycles_done < target {
            let m_cycles = self.cpu.step(&mut self.mmu);
            let t_cycles = m_cycles * 4;
            self.mmu.tick_components(t_cycles);
            cycles_done += t_cycles;
        }
    }

    pub fn framebuffer(&self) -> &[u32] {
        &self.mmu.ppu.framebuffer
    }

    pub fn drain_audio(&mut self) -> Vec<f32> {
        self.mmu.apu.drain()
    }

    pub fn title(&self) -> String {
        self.mmu.cart.title.clone()
    }

    pub fn has_battery(&self) -> bool {
        self.mmu.cart.has_battery()
    }

    pub fn ram_data(&self) -> &[u8] {
        self.mmu.cart.ram_data()
    }

    pub fn load_ram(&mut self, data: &[u8]) {
        self.mmu.cart.load_ram(data);
    }
}
