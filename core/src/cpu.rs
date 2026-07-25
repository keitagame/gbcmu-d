use crate::mmu::Mmu;
use crate::registers::{Registers, FLAG_C, FLAG_H, FLAG_N, FLAG_Z};

pub struct Cpu {
    pub reg: Registers,
    pub ime: bool,
    ime_scheduled: bool,
    pub halted: bool,
    halt_bug: bool,
    stopped: bool,
}

impl Cpu {
    pub fn new() -> Self {
        Cpu {
            reg: Registers::new(),
            ime: false,
            ime_scheduled: false,
            halted: false,
            halt_bug: false,
            stopped: false,
        }
    }

    fn fetch(&mut self, mmu: &Mmu) -> u8 {
        let b = mmu.read(self.reg.pc);
        self.reg.pc = self.reg.pc.wrapping_add(1);
        b
    }
    fn fetch16(&mut self, mmu: &Mmu) -> u16 {
        let lo = self.fetch(mmu) as u16;
        let hi = self.fetch(mmu) as u16;
        lo | (hi << 8)
    }

    /// Executes a single instruction (handling interrupts first), returns
    /// number of M-cycles consumed (multiply by 4 for T-cycles).
    pub fn step(&mut self, mmu: &mut Mmu) -> u32 {
        let irq_cycles = self.handle_interrupts(mmu);
        if irq_cycles > 0 {
            return irq_cycles;
        }

        if self.halted {
            return 1;
        }

        if self.ime_scheduled {
            self.ime = true;
            self.ime_scheduled = false;
        }

        let pc = self.reg.pc;
        let opcode = self.fetch(mmu);
        if self.halt_bug {
            self.reg.pc = pc; // re-read same instruction (halt bug)
            self.halt_bug = false;
        }
        self.execute(mmu, opcode)
    }

    fn handle_interrupts(&mut self, mmu: &mut Mmu) -> u32 {
        let pending = mmu.ie & mmu.if_ & 0x1F;
        if pending == 0 {
            return 0;
        }
        if self.halted {
            self.halted = false;
        }
        if !self.ime {
            return 0;
        }
        self.ime = false;
        let bit = pending.trailing_zeros();
        mmu.if_ &= !(1 << bit);
        let vector = match bit {
            0 => 0x40, // vblank
            1 => 0x48, // lcd stat
            2 => 0x50, // timer
            3 => 0x58, // serial
            4 => 0x60, // joypad
            _ => 0x40,
        };
        self.push(mmu, self.reg.pc);
        self.reg.pc = vector;
        5
    }

    fn push(&mut self, mmu: &mut Mmu, val: u16) {
        self.reg.sp = self.reg.sp.wrapping_sub(2);
        mmu.write16(self.reg.sp, val);
    }
    fn pop(&mut self, mmu: &Mmu) -> u16 {
        let v = mmu.read16(self.reg.sp);
        self.reg.sp = self.reg.sp.wrapping_add(2);
        v
    }

    // ---- ALU helpers ----
    fn add8(&mut self, a: u8, b: u8, carry: bool) -> u8 {
        let c = if carry && self.reg.flag(FLAG_C) { 1u16 } else { 0 };
        let res = a as u16 + b as u16 + c;
        self.reg.set_flag(FLAG_Z, (res & 0xFF) == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg
            .set_flag(FLAG_H, (a & 0x0F) + (b & 0x0F) + c as u8 > 0x0F);
        self.reg.set_flag(FLAG_C, res > 0xFF);
        res as u8
    }
    fn sub8(&mut self, a: u8, b: u8, carry: bool) -> u8 {
        let c = if carry && self.reg.flag(FLAG_C) { 1i16 } else { 0 };
        let res = a as i16 - b as i16 - c;
        self.reg.set_flag(FLAG_Z, (res & 0xFF) == 0);
        self.reg.set_flag(FLAG_N, true);
        self.reg
            .set_flag(FLAG_H, (a as i16 & 0x0F) - (b as i16 & 0x0F) - c < 0);
        self.reg.set_flag(FLAG_C, res < 0);
        res as u8
    }
    fn and8(&mut self, a: u8, b: u8) -> u8 {
        let r = a & b;
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, true);
        self.reg.set_flag(FLAG_C, false);
        r
    }
    fn or8(&mut self, a: u8, b: u8) -> u8 {
        let r = a | b;
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, false);
        r
    }
    fn xor8(&mut self, a: u8, b: u8) -> u8 {
        let r = a ^ b;
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, false);
        r
    }
    fn cp8(&mut self, a: u8, b: u8) {
        self.sub8(a, b, false);
    }
    fn inc8(&mut self, v: u8) -> u8 {
        let r = v.wrapping_add(1);
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, (v & 0x0F) == 0x0F);
        r
    }
    fn dec8(&mut self, v: u8) -> u8 {
        let r = v.wrapping_sub(1);
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, true);
        self.reg.set_flag(FLAG_H, (v & 0x0F) == 0);
        r
    }
    fn add16(&mut self, a: u16, b: u16) -> u16 {
        let res = a as u32 + b as u32;
        self.reg.set_flag(FLAG_N, false);
        self.reg
            .set_flag(FLAG_H, (a & 0x0FFF) + (b & 0x0FFF) > 0x0FFF);
        self.reg.set_flag(FLAG_C, res > 0xFFFF);
        res as u16
    }
    fn add_sp_i8(&mut self, imm: i8) -> u16 {
        let sp = self.reg.sp;
        let v = imm as i16 as u16;
        let res = sp.wrapping_add(v);
        self.reg.set_flag(FLAG_Z, false);
        self.reg.set_flag(FLAG_N, false);
        self.reg
            .set_flag(FLAG_H, (sp & 0x0F) + (v & 0x0F) > 0x0F);
        self.reg
            .set_flag(FLAG_C, (sp & 0xFF) + (v & 0xFF) > 0xFF);
        res
    }

    fn rlc(&mut self, v: u8) -> u8 {
        let carry = v & 0x80 != 0;
        let r = v.rotate_left(1);
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, carry);
        r
    }
    fn rrc(&mut self, v: u8) -> u8 {
        let carry = v & 0x01 != 0;
        let r = v.rotate_right(1);
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, carry);
        r
    }
    fn rl(&mut self, v: u8) -> u8 {
        let old_c = self.reg.flag(FLAG_C) as u8;
        let carry = v & 0x80 != 0;
        let r = (v << 1) | old_c;
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, carry);
        r
    }
    fn rr(&mut self, v: u8) -> u8 {
        let old_c = self.reg.flag(FLAG_C) as u8;
        let carry = v & 0x01 != 0;
        let r = (v >> 1) | (old_c << 7);
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, carry);
        r
    }
    fn sla(&mut self, v: u8) -> u8 {
        let carry = v & 0x80 != 0;
        let r = v << 1;
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, carry);
        r
    }
    fn sra(&mut self, v: u8) -> u8 {
        let carry = v & 0x01 != 0;
        let r = (v >> 1) | (v & 0x80);
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, carry);
        r
    }
    fn srl(&mut self, v: u8) -> u8 {
        let carry = v & 0x01 != 0;
        let r = v >> 1;
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, carry);
        r
    }
    fn swap(&mut self, v: u8) -> u8 {
        let r = (v << 4) | (v >> 4);
        self.reg.set_flag(FLAG_Z, r == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, false);
        self.reg.set_flag(FLAG_C, false);
        r
    }
    fn bit(&mut self, v: u8, b: u8) {
        self.reg.set_flag(FLAG_Z, v & (1 << b) == 0);
        self.reg.set_flag(FLAG_N, false);
        self.reg.set_flag(FLAG_H, true);
    }

    fn get_r8(&self, mmu: &Mmu, idx: u8) -> u8 {
        match idx {
            0 => self.reg.b,
            1 => self.reg.c,
            2 => self.reg.d,
            3 => self.reg.e,
            4 => self.reg.h,
            5 => self.reg.l,
            6 => mmu.read(self.reg.hl()),
            _ => self.reg.a,
        }
    }
    fn set_r8(&mut self, mmu: &mut Mmu, idx: u8, val: u8) {
        match idx {
            0 => self.reg.b = val,
            1 => self.reg.c = val,
            2 => self.reg.d = val,
            3 => self.reg.e = val,
            4 => self.reg.h = val,
            5 => self.reg.l = val,
            6 => mmu.write(self.reg.hl(), val),
            _ => self.reg.a = val,
        }
    }

    fn execute(&mut self, mmu: &mut Mmu, opcode: u8) -> u32 {
        match opcode {
            0x00 => 1, // NOP
            0x10 => {
                // STOP
                let _ = self.fetch(mmu);
                if mmu.wants_speed_switch() {
                    mmu.commit_speed_switch();
                } else {
                    self.stopped = true;
                }
                1
            }
            0x76 => {
                // HALT
                let pending = mmu.ie & mmu.if_ & 0x1F;
                if !self.ime && pending != 0 {
                    self.halt_bug = true;
                } else {
                    self.halted = true;
                }
                1
            }
            0xF3 => {
                self.ime = false;
                self.ime_scheduled = false;
                1
            }
            0xFB => {
                self.ime_scheduled = true;
                1
            }
            0x27 => {
                // DAA
                let mut a = self.reg.a;
                let mut adjust = 0u8;
                let mut carry = self.reg.flag(FLAG_C);
                if self.reg.flag(FLAG_H) || (!self.reg.flag(FLAG_N) && (a & 0x0F) > 9) {
                    adjust |= 0x06;
                }
                if self.reg.flag(FLAG_C) || (!self.reg.flag(FLAG_N) && a > 0x99) {
                    adjust |= 0x60;
                    carry = true;
                }
                if self.reg.flag(FLAG_N) {
                    a = a.wrapping_sub(adjust);
                } else {
                    a = a.wrapping_add(adjust);
                }
                self.reg.a = a;
                self.reg.set_flag(FLAG_Z, a == 0);
                self.reg.set_flag(FLAG_H, false);
                self.reg.set_flag(FLAG_C, carry);
                1
            }
            0x2F => {
                self.reg.a = !self.reg.a;
                self.reg.set_flag(FLAG_N, true);
                self.reg.set_flag(FLAG_H, true);
                1
            }
            0x37 => {
                self.reg.set_flag(FLAG_N, false);
                self.reg.set_flag(FLAG_H, false);
                self.reg.set_flag(FLAG_C, true);
                1
            }
            0x3F => {
                let c = self.reg.flag(FLAG_C);
                self.reg.set_flag(FLAG_N, false);
                self.reg.set_flag(FLAG_H, false);
                self.reg.set_flag(FLAG_C, !c);
                1
            }
            // 8-bit loads: LD r,r'  (0x40-0x7F excluding 0x76 handled above)
            0x40..=0x7F => {
                let dst = (opcode >> 3) & 0x07;
                let src = opcode & 0x07;
                let v = self.get_r8(mmu, src);
                let cycles = if dst == 6 || src == 6 { 2 } else { 1 };
                self.set_r8(mmu, dst, v);
                cycles
            }
            // LD r,n
            0x06 | 0x0E | 0x16 | 0x1E | 0x26 | 0x2E | 0x36 | 0x3E => {
                let dst = (opcode >> 3) & 0x07;
                let n = self.fetch(mmu);
                self.set_r8(mmu, dst, n);
                if dst == 6 {
                    3
                } else {
                    2
                }
            }
            // ALU A,r  0x80-0xBF
            0x80..=0xBF => {
                let src = opcode & 0x07;
                let v = self.get_r8(mmu, src);
                let op = (opcode >> 3) & 0x07;
                self.alu_op(op, v);
                if src == 6 {
                    2
                } else {
                    1
                }
            }
            // ALU A,n
            0xC6 | 0xCE | 0xD6 | 0xDE | 0xE6 | 0xEE | 0xF6 | 0xFE => {
                let op = (opcode >> 3) & 0x07;
                let n = self.fetch(mmu);
                self.alu_op(op, n);
                2
            }
            // INC r
            0x04 | 0x0C | 0x14 | 0x1C | 0x24 | 0x2C | 0x34 | 0x3C => {
                let r = (opcode >> 3) & 0x07;
                let v = self.get_r8(mmu, r);
                let res = self.inc8(v);
                self.set_r8(mmu, r, res);
                if r == 6 {
                    3
                } else {
                    1
                }
            }
            // DEC r
            0x05 | 0x0D | 0x15 | 0x1D | 0x25 | 0x2D | 0x35 | 0x3D => {
                let r = (opcode >> 3) & 0x07;
                let v = self.get_r8(mmu, r);
                let res = self.dec8(v);
                self.set_r8(mmu, r, res);
                if r == 6 {
                    3
                } else {
                    1
                }
            }
            // 16-bit loads/incs
            0x01 => {
                let v = self.fetch16(mmu);
                self.reg.set_bc(v);
                3
            }
            0x11 => {
                let v = self.fetch16(mmu);
                self.reg.set_de(v);
                3
            }
            0x21 => {
                let v = self.fetch16(mmu);
                self.reg.set_hl(v);
                3
            }
            0x31 => {
                let v = self.fetch16(mmu);
                self.reg.sp = v;
                3
            }
            0x02 => {
                mmu.write(self.reg.bc(), self.reg.a);
                2
            }
            0x12 => {
                mmu.write(self.reg.de(), self.reg.a);
                2
            }
            0x22 => {
                mmu.write(self.reg.hl(), self.reg.a);
                self.reg.set_hl(self.reg.hl().wrapping_add(1));
                2
            }
            0x32 => {
                mmu.write(self.reg.hl(), self.reg.a);
                self.reg.set_hl(self.reg.hl().wrapping_sub(1));
                2
            }
            0x0A => {
                self.reg.a = mmu.read(self.reg.bc());
                2
            }
            0x1A => {
                self.reg.a = mmu.read(self.reg.de());
                2
            }
            0x2A => {
                self.reg.a = mmu.read(self.reg.hl());
                self.reg.set_hl(self.reg.hl().wrapping_add(1));
                2
            }
            0x3A => {
                self.reg.a = mmu.read(self.reg.hl());
                self.reg.set_hl(self.reg.hl().wrapping_sub(1));
                2
            }
            0x03 => {
                self.reg.set_bc(self.reg.bc().wrapping_add(1));
                2
            }
            0x13 => {
                self.reg.set_de(self.reg.de().wrapping_add(1));
                2
            }
            0x23 => {
                self.reg.set_hl(self.reg.hl().wrapping_add(1));
                2
            }
            0x33 => {
                self.reg.sp = self.reg.sp.wrapping_add(1);
                2
            }
            0x0B => {
                self.reg.set_bc(self.reg.bc().wrapping_sub(1));
                2
            }
            0x1B => {
                self.reg.set_de(self.reg.de().wrapping_sub(1));
                2
            }
            0x2B => {
                self.reg.set_hl(self.reg.hl().wrapping_sub(1));
                2
            }
            0x3B => {
                self.reg.sp = self.reg.sp.wrapping_sub(1);
                2
            }
            0x09 => {
                let r = self.add16(self.reg.hl(), self.reg.bc());
                self.reg.set_hl(r);
                2
            }
            0x19 => {
                let r = self.add16(self.reg.hl(), self.reg.de());
                self.reg.set_hl(r);
                2
            }
            0x29 => {
                let r = self.add16(self.reg.hl(), self.reg.hl());
                self.reg.set_hl(r);
                2
            }
            0x39 => {
                let r = self.add16(self.reg.hl(), self.reg.sp);
                self.reg.set_hl(r);
                2
            }
            0x08 => {
                let addr = self.fetch16(mmu);
                mmu.write16(addr, self.reg.sp);
                5
            }
            0xE8 => {
                let n = self.fetch(mmu) as i8;
                self.reg.sp = self.add_sp_i8(n);
                4
            }
            0xF8 => {
                let n = self.fetch(mmu) as i8;
                let r = self.add_sp_i8(n);
                self.reg.set_hl(r);
                3
            }
            0xF9 => {
                self.reg.sp = self.reg.hl();
                2
            }
            // LD (nn),A / LD A,(nn)
            0xEA => {
                let addr = self.fetch16(mmu);
                mmu.write(addr, self.reg.a);
                4
            }
            0xFA => {
                let addr = self.fetch16(mmu);
                self.reg.a = mmu.read(addr);
                4
            }
            // LDH
            0xE0 => {
                let n = self.fetch(mmu);
                mmu.write(0xFF00 + n as u16, self.reg.a);
                3
            }
            0xF0 => {
                let n = self.fetch(mmu);
                self.reg.a = mmu.read(0xFF00 + n as u16);
                3
            }
            0xE2 => {
                mmu.write(0xFF00 + self.reg.c as u16, self.reg.a);
                2
            }
            0xF2 => {
                self.reg.a = mmu.read(0xFF00 + self.reg.c as u16);
                2
            }
            // PUSH/POP
            0xC5 => {
                self.push(mmu, self.reg.bc());
                4
            }
            0xD5 => {
                self.push(mmu, self.reg.de());
                4
            }
            0xE5 => {
                self.push(mmu, self.reg.hl());
                4
            }
            0xF5 => {
                self.push(mmu, self.reg.af());
                4
            }
            0xC1 => {
                let v = self.pop(mmu);
                self.reg.set_bc(v);
                3
            }
            0xD1 => {
                let v = self.pop(mmu);
                self.reg.set_de(v);
                3
            }
            0xE1 => {
                let v = self.pop(mmu);
                self.reg.set_hl(v);
                3
            }
            0xF1 => {
                let v = self.pop(mmu);
                self.reg.set_af(v);
                3
            }
            // Rotates on A (no BIT check, flags Z always cleared)
            0x07 => {
                let r = self.rlc(self.reg.a);
                self.reg.a = r;
                self.reg.set_flag(FLAG_Z, false);
                1
            }
            0x0F => {
                let r = self.rrc(self.reg.a);
                self.reg.a = r;
                self.reg.set_flag(FLAG_Z, false);
                1
            }
            0x17 => {
                let r = self.rl(self.reg.a);
                self.reg.a = r;
                self.reg.set_flag(FLAG_Z, false);
                1
            }
            0x1F => {
                let r = self.rr(self.reg.a);
                self.reg.a = r;
                self.reg.set_flag(FLAG_Z, false);
                1
            }
            // Jumps
            0xC3 => {
                self.reg.pc = self.fetch16(mmu);
                4
            }
            0xE9 => {
                self.reg.pc = self.reg.hl();
                1
            }
            0xC2 | 0xD2 | 0xCA | 0xDA => {
                let addr = self.fetch16(mmu);
                if self.cond(opcode) {
                    self.reg.pc = addr;
                    4
                } else {
                    3
                }
            }
            0x18 => {
                let n = self.fetch(mmu) as i8;
                self.reg.pc = self.reg.pc.wrapping_add(n as i16 as u16);
                3
            }
            0x20 | 0x28 | 0x30 | 0x38 => {
                let n = self.fetch(mmu) as i8;
                if self.cond(opcode) {
                    self.reg.pc = self.reg.pc.wrapping_add(n as i16 as u16);
                    3
                } else {
                    2
                }
            }
            0xCD => {
                let addr = self.fetch16(mmu);
                self.push(mmu, self.reg.pc);
                self.reg.pc = addr;
                6
            }
            0xC4 | 0xD4 | 0xCC | 0xDC => {
                let addr = self.fetch16(mmu);
                if self.cond(opcode) {
                    self.push(mmu, self.reg.pc);
                    self.reg.pc = addr;
                    6
                } else {
                    3
                }
            }
            0xC9 => {
                self.reg.pc = self.pop(mmu);
                4
            }
            0xD9 => {
                self.reg.pc = self.pop(mmu);
                self.ime = true;
                4
            }
            0xC0 | 0xD0 | 0xC8 | 0xD8 => {
                if self.cond(opcode) {
                    self.reg.pc = self.pop(mmu);
                    5
                } else {
                    2
                }
            }
            0xC7 | 0xD7 | 0xE7 | 0xF7 | 0xCF | 0xDF | 0xEF | 0xFF => {
                let vector = (opcode & 0x38) as u16;
                self.push(mmu, self.reg.pc);
                self.reg.pc = vector;
                4
            }
            0xCB => {
                let cb = self.fetch(mmu);
                self.execute_cb(mmu, cb)
            }
            // unused/illegal opcodes: treat as NOP to avoid panics on buggy ROMs
            _ => 1,
        }
    }

    fn cond(&self, opcode: u8) -> bool {
        match opcode & 0x18 {
            0x00 => !self.reg.flag(FLAG_Z),
            0x08 => self.reg.flag(FLAG_Z),
            0x10 => !self.reg.flag(FLAG_C),
            _ => self.reg.flag(FLAG_C),
        }
    }

    fn alu_op(&mut self, op: u8, v: u8) {
        match op {
            0 => self.reg.a = self.add8(self.reg.a, v, false),
            1 => self.reg.a = self.add8(self.reg.a, v, true),
            2 => self.reg.a = self.sub8(self.reg.a, v, false),
            3 => self.reg.a = self.sub8(self.reg.a, v, true),
            4 => self.reg.a = self.and8(self.reg.a, v),
            5 => self.reg.a = self.xor8(self.reg.a, v),
            6 => self.reg.a = self.or8(self.reg.a, v),
            _ => self.cp8(self.reg.a, v),
        }
    }

    fn execute_cb(&mut self, mmu: &mut Mmu, opcode: u8) -> u32 {
        let r = opcode & 0x07;
        let op = (opcode >> 3) & 0x07;
        let group = opcode >> 6;
        let v = self.get_r8(mmu, r);
        let is_hl = r == 6;
        match group {
            0 => {
                let res = match op {
                    0 => self.rlc(v),
                    1 => self.rrc(v),
                    2 => self.rl(v),
                    3 => self.rr(v),
                    4 => self.sla(v),
                    5 => self.sra(v),
                    6 => self.swap(v),
                    _ => self.srl(v),
                };
                self.set_r8(mmu, r, res);
                if is_hl {
                    4
                } else {
                    2
                }
            }
            1 => {
                self.bit(v, op);
                if is_hl {
                    3
                } else {
                    2
                }
            }
            2 => {
                let res = v & !(1 << op);
                self.set_r8(mmu, r, res);
                if is_hl {
                    4
                } else {
                    2
                }
            }
            _ => {
                let res = v | (1 << op);
                self.set_r8(mmu, r, res);
                if is_hl {
                    4
                } else {
                    2
                }
            }
        }
    }
}
