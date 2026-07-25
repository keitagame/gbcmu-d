use clap::Parser;
use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind},
    execute, queue,
    style::{Color, Print, ResetColor, SetForegroundColor, SetBackgroundColor},
    terminal::{self, ClearType},
};
use gb_core::joypad::JoypadState;
use gb_core::GameBoy;
use std::fs;
use std::io::{stdout, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Rust Game Boy(Color) emulator - CUI frontend
#[derive(Parser, Debug)]
#[command(author, version, about)]
struct Args {
    /// Path to .gb / .gbc ROM file
    rom: PathBuf,

    /// Frame skip (render every Nth frame to reduce terminal flicker/cost)
    #[arg(long, default_value_t = 1)]
    frameskip: u32,
}

fn save_path(rom_path: &PathBuf) -> PathBuf {
    rom_path.with_extension("sav")
}

fn main() {
    let args = Args::parse();
    let rom = fs::read(&args.rom).expect("ROMファイルを読み込めませんでした");
    let mut gb = GameBoy::new(rom, 44100);

    if gb.has_battery() {
        if let Ok(data) = fs::read(save_path(&args.rom)) {
            gb.load_ram(&data);
        }
    }

    terminal::enable_raw_mode().unwrap();
    let mut out = stdout();
    execute!(out, terminal::EnterAlternateScreen, cursor::Hide).unwrap();

    let mut state = JoypadState::default();
    let mut frame_count: u32 = 0;
    let frame_duration = Duration::from_secs_f64(1.0 / 59.7275);
    let mut last_frame = Instant::now();
    let mut quit = false;

    let mut prev_buf: Vec<(Color, Color, char)> = Vec::new();

    while !quit {
        // Handle input (non-blocking poll)
        while event::poll(Duration::from_millis(0)).unwrap() {
            if let Event::Key(key) = event::read().unwrap() {
                let pressed = key.kind != KeyEventKind::Release;
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => quit = true,
                    KeyCode::Up | KeyCode::Char('w') => state.up = pressed,
                    KeyCode::Down | KeyCode::Char('s') => state.down = pressed,
                    KeyCode::Left | KeyCode::Char('a') => state.left = pressed,
                    KeyCode::Right | KeyCode::Char('d') => state.right = pressed,
                    KeyCode::Char('k') | KeyCode::Char('z') => state.a = pressed,
                    KeyCode::Char('j') | KeyCode::Char('x') => state.b = pressed,
                    KeyCode::Enter => state.start = pressed,
                    KeyCode::Char(' ') => state.select = pressed,
                    _ => {}
                }
            }
        }
        if quit {
            break;
        }

        gb.set_joypad(state);
        gb.run_frame();
        frame_count += 1;

        if frame_count % args.frameskip == 0 {
            render_frame(&mut out, gb.framebuffer(), &mut prev_buf);
        }

        // simple frame pacing
        let elapsed = last_frame.elapsed();
        if elapsed < frame_duration {
            std::thread::sleep(frame_duration - elapsed);
        }
        last_frame = Instant::now();
    }

    execute!(out, cursor::Show, terminal::LeaveAlternateScreen).unwrap();
    terminal::disable_raw_mode().unwrap();

    if gb.has_battery() {
        let _ = fs::write(save_path(&args.rom), gb.ram_data());
    }
}

/// Renders the 160x144 framebuffer using half-block characters ('▀') with
/// truecolor foreground/background, giving 160x72 effective terminal cells.
fn render_frame(out: &mut impl Write, fb: &[u32], prev: &mut Vec<(Color, Color, char)>) {
    const W: usize = 160;
    const H: usize = 144;
    let out_h = H / 2;

    if prev.len() != W * out_h {
        *prev = vec![(Color::Black, Color::Black, ' '); W * out_h];
        queue!(out, terminal::Clear(ClearType::All)).unwrap();
    }

    queue!(out, cursor::MoveTo(0, 0)).unwrap();
    for row in 0..out_h {
        queue!(out, cursor::MoveTo(0, row as u16)).unwrap();
        let mut last_fg = None;
        let mut last_bg = None;
        for col in 0..W {
            let top = fb[(row * 2) * W + col];
            let bot = fb[(row * 2 + 1) * W + col];
            let fg = px_to_color(top);
            let bg = px_to_color(bot);
            let cell = (fg, bg, '\u{2580}'); // ▀
            let idx = row * W + col;
            if prev[idx] == cell {
                continue;
            }
            prev[idx] = cell;
            queue!(out, cursor::MoveTo(col as u16, row as u16)).unwrap();
            if last_fg != Some(fg) {
                queue!(out, SetForegroundColor(fg)).unwrap();
                last_fg = Some(fg);
            }
            if last_bg != Some(bg) {
                queue!(out, SetBackgroundColor(bg)).unwrap();
                last_bg = Some(bg);
            }
            queue!(out, Print('\u{2580}')).unwrap();
        }
    }
    queue!(out, ResetColor).unwrap();
    out.flush().unwrap();
}

fn px_to_color(p: u32) -> Color {
    let r = ((p >> 16) & 0xFF) as u8;
    let g = ((p >> 8) & 0xFF) as u8;
    let b = (p & 0xFF) as u8;
    Color::Rgb { r, g, b }
}
