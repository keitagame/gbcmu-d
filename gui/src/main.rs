use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use gb_core::joypad::JoypadState;
use gb_core::ppu::{SCREEN_H, SCREEN_W};
use gb_core::GameBoy;
use minifb::{Key, Scale, Window, WindowOptions};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Rust Game Boy(Color) emulator - GUI frontend
#[derive(Parser, Debug)]
#[command(author, version, about)]
struct Args {
    /// Path to .gb / .gbc ROM file
    rom: PathBuf,

    /// Window pixel scale factor
    #[arg(long, default_value_t = 4)]
    scale: u32,
}

fn save_path(rom_path: &PathBuf) -> PathBuf {
    rom_path.with_extension("sav")
}

fn main() {
    let args = Args::parse();
    let rom = fs::read(&args.rom).expect("ROMファイルを読み込めませんでした");

    let sample_rate = 44100u32;
    let mut gb = GameBoy::new(rom, sample_rate);

    if gb.has_battery() {
        if let Ok(data) = fs::read(save_path(&args.rom)) {
            gb.load_ram(&data);
        }
    }

    let title = format!("GB Emu - {}", gb.title());

    let scale = match args.scale {
        1 => Scale::X1,
        2 => Scale::X2,
        4 => Scale::X4,
        8 => Scale::X8,
        _ => Scale::X4,
    };

    let mut window = Window::new(
        &title,
        SCREEN_W,
        SCREEN_H,
        WindowOptions {
            scale,
            ..WindowOptions::default()
        },
    )
    .expect("ウィンドウの作成に失敗しました");

    window.limit_update_rate(Some(std::time::Duration::from_micros(16_742))); // ~59.7Hz

    // --- Audio setup ---
    let audio_buf: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
    let stream = setup_audio(sample_rate, audio_buf.clone());

    let mut buffer: Vec<u32> = vec![0; SCREEN_W * SCREEN_H];

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let state = read_input(&window);
        gb.set_joypad(state);
        gb.run_frame();

        buffer.copy_from_slice(gb.framebuffer());
        window
            .update_with_buffer(&buffer, SCREEN_W, SCREEN_H)
            .unwrap();

        let samples = gb.drain_audio();
        if !samples.is_empty() {
            let mut buf = audio_buf.lock().unwrap();
            buf.extend_from_slice(&samples);
            // prevent runaway growth if audio device stalls
            let max_len = sample_rate as usize * 2; // 1 second stereo
            if buf.len() > max_len {
                let excess = buf.len() - max_len;
                buf.drain(0..excess);
            }
        }
    }

    drop(stream);

    if gb.has_battery() {
        let _ = fs::write(save_path(&args.rom), gb.ram_data());
    }
}

fn read_input(window: &Window) -> JoypadState {
    JoypadState {
        up: window.is_key_down(Key::Up) || window.is_key_down(Key::W),
        down: window.is_key_down(Key::Down) || window.is_key_down(Key::S),
        left: window.is_key_down(Key::Left) || window.is_key_down(Key::A),
        right: window.is_key_down(Key::Right) || window.is_key_down(Key::D),
        a: window.is_key_down(Key::K) || window.is_key_down(Key::Z),
        b: window.is_key_down(Key::J) || window.is_key_down(Key::X),
        start: window.is_key_down(Key::Enter),
        select: window.is_key_down(Key::Space),
    }
}

fn setup_audio(sample_rate: u32, buf: Arc<Mutex<Vec<f32>>>) -> Option<cpal::Stream> {
    let host = cpal::default_host();
    let device = host.default_output_device()?;
    let config = cpal::StreamConfig {
        channels: 2,
        sample_rate: cpal::SampleRate(sample_rate),
        buffer_size: cpal::BufferSize::Default,
    };

    let stream = device
        .build_output_stream(
            &config,
            move |data: &mut [f32], _| {
                let mut b = buf.lock().unwrap();
                let n = data.len().min(b.len());
                data[..n].copy_from_slice(&b[..n]);
                for s in data[n..].iter_mut() {
                    *s = 0.0;
                }
                b.drain(0..n);
            },
            |err| eprintln!("audio stream error: {err}"),
            None,
        )
        .ok()?;
    stream.play().ok()?;
    Some(stream)
}
