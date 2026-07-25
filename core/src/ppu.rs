pub const SCREEN_W: usize = 160;
pub const SCREEN_H: usize = 144;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    HBlank = 0,
    VBlank = 1,
    OamScan = 2,
    Drawing = 3,
}

pub struct Ppu {
    pub vram: [[u8; 0x2000]; 2], // bank0/bank1 (CGB)
    pub vram_bank: usize,
    pub oam: [u8; 0xA0],
    pub lcdc: u8,
    pub stat: u8,
    pub scy: u8,
    pub scx: u8,
    pub ly: u8,
    pub lyc: u8,
    pub wy: u8,
    pub wx: u8,
    pub bgp: u8,
    pub obp0: u8,
    pub obp1: u8,
    // CGB palettes
    pub bcps: u8,
    pub bg_palette_ram: [u8; 64],
    pub ocps: u8,
    pub obj_palette_ram: [u8; 64],
    pub is_cgb: bool,
    mode: Mode,
    dot: u32,
    pub framebuffer: Vec<u32>, // RGBA8888 packed as 0xRRGGBB00->store 0x00RRGGBB
    pub vblank_irq: bool,
    pub stat_irq: bool,
    window_line: u8,
    win_triggered_this_frame: bool,
}

impl Ppu {
    pub fn new(is_cgb: bool) -> Self {
        Ppu {
            vram: [[0; 0x2000]; 2],
            vram_bank: 0,
            oam: [0; 0xA0],
            lcdc: 0x91,
            stat: 0x85,
            scy: 0,
            scx: 0,
            ly: 0,
            lyc: 0,
            wy: 0,
            wx: 0,
            bgp: 0xFC,
            obp0: 0xFF,
            obp1: 0xFF,
            bcps: 0,
            bg_palette_ram: [0xFF; 64],
            ocps: 0,
            obj_palette_ram: [0; 64],
            is_cgb,
            mode: Mode::OamScan,
            dot: 0,
            framebuffer: vec![0; SCREEN_W * SCREEN_H],
            vblank_irq: false,
            stat_irq: false,
            window_line: 0,
            win_triggered_this_frame: false,
        }
    }

    fn lcd_on(&self) -> bool {
        self.lcdc & 0x80 != 0
    }

    pub fn vram_read(&self, addr: u16) -> u8 {
        self.vram[self.vram_bank][(addr - 0x8000) as usize]
    }
    pub fn vram_write(&mut self, addr: u16, val: u8) {
        self.vram[self.vram_bank][(addr - 0x8000) as usize] = val;
    }

    pub fn read_io(&self, addr: u16) -> u8 {
        match addr {
            0xFF40 => self.lcdc,
            0xFF41 => self.stat | 0x80,
            0xFF42 => self.scy,
            0xFF43 => self.scx,
            0xFF44 => self.ly,
            0xFF45 => self.lyc,
            0xFF47 => self.bgp,
            0xFF48 => self.obp0,
            0xFF49 => self.obp1,
            0xFF4A => self.wy,
            0xFF4B => self.wx,
            0xFF4F => self.vram_bank as u8 | 0xFE,
            0xFF68 => self.bcps,
            0xFF69 => {
                let idx = (self.bcps & 0x3F) as usize;
                self.bg_palette_ram[idx]
            }
            0xFF6A => self.ocps,
            0xFF6B => {
                let idx = (self.ocps & 0x3F) as usize;
                self.obj_palette_ram[idx]
            }
            _ => 0xFF,
        }
    }

    pub fn write_io(&mut self, addr: u16, val: u8) {
        match addr {
            0xFF40 => {
                let was_on = self.lcd_on();
                self.lcdc = val;
                if was_on && !self.lcd_on() {
                    self.ly = 0;
                    self.dot = 0;
                    self.mode = Mode::HBlank;
                    self.stat &= !0x03;
                }
            }
            0xFF41 => self.stat = (self.stat & 0x07) | (val & 0xF8),
            0xFF42 => self.scy = val,
            0xFF43 => self.scx = val,
            0xFF44 => {}
            0xFF45 => self.lyc = val,
            0xFF47 => self.bgp = val,
            0xFF48 => self.obp0 = val,
            0xFF49 => self.obp1 = val,
            0xFF4A => self.wy = val,
            0xFF4B => self.wx = val,
            0xFF4F => self.vram_bank = (val & 0x01) as usize,
            0xFF68 => self.bcps = val,
            0xFF69 => {
                let idx = (self.bcps & 0x3F) as usize;
                self.bg_palette_ram[idx] = val;
                if self.bcps & 0x80 != 0 {
                    self.bcps = 0x80 | ((idx as u8 + 1) & 0x3F);
                }
            }
            0xFF6A => self.ocps = val,
            0xFF6B => {
                let idx = (self.ocps & 0x3F) as usize;
                self.obj_palette_ram[idx] = val;
                if self.ocps & 0x80 != 0 {
                    self.ocps = 0x80 | ((idx as u8 + 1) & 0x3F);
                }
            }
            _ => {}
        }
    }

    /// Step the PPU by `cycles` T-cycles. Returns nothing; sets irq flags.
    pub fn step(&mut self, cycles: u32) {
        if !self.lcd_on() {
            return;
        }
        self.dot += cycles;
        loop {
            match self.mode {
                Mode::OamScan => {
                    if self.dot >= 80 {
                        self.dot -= 80;
                        self.mode = Mode::Drawing;
                    } else {
                        break;
                    }
                }
                Mode::Drawing => {
                    if self.dot >= 172 {
                        self.dot -= 172;
                        self.render_scanline();
                        self.mode = Mode::HBlank;
                        self.update_stat_mode();
                        if self.stat & 0x08 != 0 {
                            self.stat_irq = true;
                        }
                    } else {
                        break;
                    }
                }
                Mode::HBlank => {
                    if self.dot >= 204 {
                        self.dot -= 204;
                        self.ly += 1;
                        self.check_lyc();
                        if self.ly == 144 {
                            self.mode = Mode::VBlank;
                            self.vblank_irq = true;
                            self.win_triggered_this_frame = false;
                            self.window_line = 0;
                            self.update_stat_mode();
                            if self.stat & 0x10 != 0 {
                                self.stat_irq = true;
                            }
                        } else {
                            self.mode = Mode::OamScan;
                            self.update_stat_mode();
                            if self.stat & 0x20 != 0 {
                                self.stat_irq = true;
                            }
                        }
                    } else {
                        break;
                    }
                }
                Mode::VBlank => {
                    if self.dot >= 456 {
                        self.dot -= 456;
                        self.ly += 1;
                        if self.ly > 153 {
                            self.ly = 0;
                            self.mode = Mode::OamScan;
                            self.update_stat_mode();
                            self.check_lyc();
                            if self.stat & 0x20 != 0 {
                                self.stat_irq = true;
                            }
                        } else {
                            self.check_lyc();
                        }
                    } else {
                        break;
                    }
                }
            }
        }
    }

    fn update_stat_mode(&mut self) {
        self.stat = (self.stat & !0x03) | (self.mode as u8);
    }

    fn check_lyc(&mut self) {
        if self.ly == self.lyc {
            self.stat |= 0x04;
            if self.stat & 0x40 != 0 {
                self.stat_irq = true;
            }
        } else {
            self.stat &= !0x04;
        }
    }

    fn render_scanline(&mut self) {
        let ly = self.ly as usize;
        if ly >= SCREEN_H {
            return;
        }
        let mut bg_color_idx = [0u8; SCREEN_W]; // for priority
        let mut bg_priority = [false; SCREEN_W];

        let bg_enable = self.lcdc & 0x01 != 0 || self.is_cgb;
        if bg_enable {
            self.render_bg_line(ly, &mut bg_color_idx, &mut bg_priority);
        } else {
            for x in 0..SCREEN_W {
                self.set_pixel(x, ly, 255, 255, 255);
            }
        }

        if self.lcdc & 0x20 != 0 {
            self.render_window_line(ly, &mut bg_color_idx, &mut bg_priority);
        }

        if self.lcdc & 0x02 != 0 {
            self.render_sprites_line(ly, &bg_color_idx, &bg_priority);
        }
    }

    fn tile_data_addr(&self, tile_num: u8, signed_mode: bool) -> usize {
        if signed_mode {
            let base: i32 = 0x1000;
            let off = (tile_num as i8) as i32 * 16;
            (base + off) as usize
        } else {
            (tile_num as usize) * 16
        }
    }

    fn bg_pixel(&self, tile_line_lo: u8, tile_line_hi: u8, bit: u8) -> u8 {
        let lo = (tile_line_lo >> bit) & 1;
        let hi = (tile_line_hi >> bit) & 1;
        (hi << 1) | lo
    }

    fn render_bg_line(&mut self, ly: usize, out_idx: &mut [u8; SCREEN_W], out_prio: &mut [bool; SCREEN_W]) {
        let use_window_tilemap_for_bg = self.lcdc & 0x08 != 0;
        let map_base: u16 = if use_window_tilemap_for_bg { 0x9C00 } else { 0x9800 };
        let signed_mode = self.lcdc & 0x10 == 0;

        let y = self.scy.wrapping_add(ly as u8);
        let tile_row = (y / 8) as u16;

        for x in 0..SCREEN_W {
            let sx = self.scx.wrapping_add(x as u8);
            let tile_col = (sx / 8) as u16;
            let map_addr = map_base + tile_row * 32 + tile_col;
            let tile_num = self.vram[0][(map_addr - 0x8000) as usize];

            let mut attr = 0u8;
            if self.is_cgb {
                attr = self.vram[1][(map_addr - 0x8000) as usize];
            }
            let vbank = if attr & 0x08 != 0 { 1 } else { 0 };
            let xflip = attr & 0x20 != 0;
            let yflip = attr & 0x40 != 0;
            let priority = attr & 0x80 != 0;
            let palette_num = (attr & 0x07) as usize;

            let mut line_in_tile = y % 8;
            if yflip {
                line_in_tile = 7 - line_in_tile;
            }
            let tile_addr = self.tile_data_addr(tile_num, signed_mode);
            let lo = self.vram[vbank][tile_addr + (line_in_tile as usize) * 2];
            let hi = self.vram[vbank][tile_addr + (line_in_tile as usize) * 2 + 1];

            let mut bit = 7 - (sx % 8);
            if xflip {
                bit = 7 - bit;
            }
            let color_idx = self.bg_pixel(lo, hi, bit);
            out_idx[x] = color_idx;
            out_prio[x] = priority;

            let (r, g, b) = if self.is_cgb {
                self.cgb_color(false, palette_num, color_idx)
            } else {
                self.dmg_color(self.bgp, color_idx)
            };
            self.set_pixel(x, ly, r, g, b);
        }
    }

    fn render_window_line(&mut self, ly: usize, out_idx: &mut [u8; SCREEN_W], out_prio: &mut [bool; SCREEN_W]) {
        if (self.wy as usize) > ly {
            return;
        }
        if self.wx > 166 {
            return;
        }
        let map_base: u16 = if self.lcdc & 0x40 != 0 { 0x9C00 } else { 0x9800 };
        let signed_mode = self.lcdc & 0x10 == 0;
        let wx = self.wx as i16 - 7;

        let mut any_drawn = false;
        let win_y = self.window_line;
        let tile_row = (win_y / 8) as u16;

        for x in 0..SCREEN_W {
            let sx = x as i16 - wx;
            if sx < 0 {
                continue;
            }
            any_drawn = true;
            let tile_col = (sx as u16 / 8) & 31;
            let map_addr = map_base + tile_row * 32 + tile_col;
            let tile_num = self.vram[0][(map_addr - 0x8000) as usize];

            let mut attr = 0u8;
            if self.is_cgb {
                attr = self.vram[1][(map_addr - 0x8000) as usize];
            }
            let vbank = if attr & 0x08 != 0 { 1 } else { 0 };
            let xflip = attr & 0x20 != 0;
            let yflip = attr & 0x40 != 0;
            let priority = attr & 0x80 != 0;
            let palette_num = (attr & 0x07) as usize;

            let mut line_in_tile = win_y % 8;
            if yflip {
                line_in_tile = 7 - line_in_tile;
            }
            let tile_addr = self.tile_data_addr(tile_num, signed_mode);
            let lo = self.vram[vbank][tile_addr + (line_in_tile as usize) * 2];
            let hi = self.vram[vbank][tile_addr + (line_in_tile as usize) * 2 + 1];

            let mut bit = 7 - (sx as u8 % 8);
            if xflip {
                bit = 7 - bit;
            }
            let color_idx = self.bg_pixel(lo, hi, bit);
            out_idx[x] = color_idx;
            out_prio[x] = priority;

            let (r, g, b) = if self.is_cgb {
                self.cgb_color(false, palette_num, color_idx)
            } else {
                self.dmg_color(self.bgp, color_idx)
            };
            self.set_pixel(x, ly, r, g, b);
        }
        if any_drawn {
            self.window_line = self.window_line.wrapping_add(1);
        }
    }

    fn render_sprites_line(&mut self, ly: usize, bg_idx: &[u8; SCREEN_W], bg_prio: &[bool; SCREEN_W]) {
        let tall = self.lcdc & 0x04 != 0;
        let height: i32 = if tall { 16 } else { 8 };

        // collect up to 10 sprites intersecting this line
        let mut sprites: Vec<(u8, u8, u8, u8, usize)> = Vec::with_capacity(10);
        for i in 0..40 {
            let base = i * 4;
            let y = self.oam[base] as i32 - 16;
            let x = self.oam[base + 1];
            let tile = self.oam[base + 2];
            let flags = self.oam[base + 3];
            if (ly as i32) >= y && (ly as i32) < y + height {
                sprites.push((self.oam[base], x, tile, flags, i));
                if sprites.len() >= 10 {
                    break;
                }
            }
        }

        // DMG priority: by x then oam index (lower x drawn on top -> so sort descending draw order)
        // We'll sort so we draw lowest-priority first, highest last (so highest overwrites).
        if !self.is_cgb {
            sprites.sort_by(|a, b| b.1.cmp(&a.1).then(b.4.cmp(&a.4)));
        } else {
            sprites.sort_by(|a, b| b.4.cmp(&a.4));
        }

        for (oam_y, x_raw, tile_num_raw, flags, _idx) in sprites {
            let y = oam_y as i32 - 16;
            let x = x_raw as i32 - 8;
            let yflip = flags & 0x40 != 0;
            let xflip = flags & 0x20 != 0;
            let below_bg = flags & 0x80 != 0;
            let dmg_palette = if flags & 0x10 != 0 { self.obp1 } else { self.obp0 };
            let cgb_vbank = if flags & 0x08 != 0 { 1 } else { 0 };
            let cgb_palette = (flags & 0x07) as usize;

            let mut tile_num = tile_num_raw;
            let mut line = ly as i32 - y;
            if yflip {
                line = height - 1 - line;
            }
            if tall {
                tile_num &= 0xFE;
                if line >= 8 {
                    tile_num |= 1;
                    line -= 8;
                }
            }

            let tile_addr = (tile_num as usize) * 16;
            let lo = self.vram[cgb_vbank][tile_addr + (line as usize) * 2];
            let hi = self.vram[cgb_vbank][tile_addr + (line as usize) * 2 + 1];

            for px in 0..8i32 {
                let screen_x = x + px;
                if screen_x < 0 || screen_x >= SCREEN_W as i32 {
                    continue;
                }
                let mut bit = 7 - px;
                if xflip {
                    bit = 7 - bit;
                }
                let color_idx = self.bg_pixel(lo, hi, bit as u8);
                if color_idx == 0 {
                    continue; // transparent
                }
                let sx = screen_x as usize;
                if below_bg && bg_idx[sx] != 0 {
                    continue;
                }
                if self.is_cgb && self.lcdc & 0x01 != 0 && bg_prio[sx] && bg_idx[sx] != 0 {
                    continue;
                }
                let (r, g, b) = if self.is_cgb {
                    self.cgb_color(true, cgb_palette, color_idx)
                } else {
                    self.dmg_color(dmg_palette, color_idx)
                };
                self.set_pixel(sx, ly, r, g, b);
            }
        }
    }

    fn dmg_color(&self, palette: u8, idx: u8) -> (u8, u8, u8) {
        let shade = (palette >> (idx * 2)) & 0x03;
        match shade {
            0 => (0xE0, 0xF8, 0xD0),
            1 => (0x88, 0xC0, 0x70),
            2 => (0x34, 0x68, 0x56),
            _ => (0x08, 0x18, 0x20),
        }
    }

    fn cgb_color(&self, obj: bool, palette: usize, idx: u8) -> (u8, u8, u8) {
        let ram = if obj { &self.obj_palette_ram } else { &self.bg_palette_ram };
        let off = palette * 8 + (idx as usize) * 2;
        let lo = ram[off] as u16;
        let hi = ram[off + 1] as u16;
        let val = lo | (hi << 8);
        let r5 = (val & 0x1F) as u8;
        let g5 = ((val >> 5) & 0x1F) as u8;
        let b5 = ((val >> 10) & 0x1F) as u8;
        // scale 5-bit to 8-bit
        let r = (r5 << 3) | (r5 >> 2);
        let g = (g5 << 3) | (g5 >> 2);
        let b = (b5 << 3) | (b5 >> 2);
        (r, g, b)
    }

    #[inline]
    fn set_pixel(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        let color = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        self.framebuffer[y * SCREEN_W + x] = color;
    }

    pub fn oam_dma_write(&mut self, offset: u8, val: u8) {
        self.oam[offset as usize] = val;
    }
}
