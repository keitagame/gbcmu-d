use gb_core::joypad::JoypadState;
use gb_core::ppu::{SCREEN_H, SCREEN_W};
use gb_core::GameBoy;
use wasm_bindgen::prelude::*;

/// Called once from JS on module load to get readable panic messages in the
/// browser console instead of a cryptic "unreachable executed".
#[wasm_bindgen(start)]
pub fn init_panic_hook() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub struct WebGameBoy {
    gb: GameBoy,
    rgba_buf: Vec<u8>,
}

#[wasm_bindgen]
impl WebGameBoy {
    /// Creates a new emulator instance from raw ROM bytes (Uint8Array on the JS side).
    #[wasm_bindgen(constructor)]
    pub fn new(rom: &[u8], sample_rate: u32) -> WebGameBoy {
        let gb = GameBoy::new(rom.to_vec(), sample_rate);
        WebGameBoy {
            gb,
            rgba_buf: vec![0u8; SCREEN_W * SCREEN_H * 4],
        }
    }

    pub fn width(&self) -> usize {
        SCREEN_W
    }
    pub fn height(&self) -> usize {
        SCREEN_H
    }
    pub fn title(&self) -> String {
        self.gb.title()
    }
    pub fn is_cgb(&self) -> bool {
        self.gb.is_cgb()
    }
    pub fn has_battery(&self) -> bool {
        self.gb.has_battery()
    }

    /// Runs one video frame (~1/59.7s of emulated time). Call this from a
    /// requestAnimationFrame loop on the JS side.
    pub fn run_frame(&mut self) {
        self.gb.run_frame();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_joypad(
        &mut self,
        up: bool,
        down: bool,
        left: bool,
        right: bool,
        a: bool,
        b: bool,
        start: bool,
        select: bool,
    ) {
        self.gb.set_joypad(JoypadState {
            up,
            down,
            left,
            right,
            a,
            b,
            start,
            select,
        });
    }

    /// Refreshes and returns a pointer to an internal RGBA8888 framebuffer
    /// (width*height*4 bytes). JS builds a Uint8ClampedArray view over wasm
    /// memory at this pointer (see www/index.html) and draws it via
    /// ImageData/putImageData -- no copy needed on the JS side.
    pub fn framebuffer_ptr(&mut self) -> *const u8 {
        let src = self.gb.framebuffer();
        for (i, &px) in src.iter().enumerate() {
            let r = ((px >> 16) & 0xFF) as u8;
            let g = ((px >> 8) & 0xFF) as u8;
            let b = (px & 0xFF) as u8;
            let o = i * 4;
            self.rgba_buf[o] = r;
            self.rgba_buf[o + 1] = g;
            self.rgba_buf[o + 2] = b;
            self.rgba_buf[o + 3] = 255;
        }
        self.rgba_buf.as_ptr()
    }
    pub fn framebuffer_len(&self) -> usize {
        self.rgba_buf.len()
    }

    /// Drains pending audio samples (interleaved stereo f32) generated since
    /// the last call. Returned as a Vec<f32> -> JS sees a Float32Array.
    pub fn drain_audio(&mut self) -> Vec<f32> {
        self.gb.drain_audio()
    }

    /// Returns the cartridge RAM (save data) as a Vec<u8> -> JS sees Uint8Array.
    pub fn save_ram(&self) -> Vec<u8> {
        self.gb.ram_data().to_vec()
    }
    /// Loads previously saved cartridge RAM (e.g. from localStorage).
    pub fn load_ram(&mut self, data: &[u8]) {
        self.gb.load_ram(data);
    }
}
