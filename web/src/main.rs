use clap::Parser;
use gb_core::joypad::JoypadState;
use gb_core::ppu::{SCREEN_H, SCREEN_W};
use gb_core::GameBoy;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::{accept, Message};

/// Rust Game Boy(Color) emulator - Web frontend (server-side emulation,
/// streamed to the browser over WebSocket; static client served over HTTP).
#[derive(Parser, Debug)]
#[command(author, version, about)]
struct Args {
    /// HTTP port for serving the client page
    #[arg(long, default_value_t = 8080)]
    http_port: u16,

    /// WebSocket port for the emulator stream (defaults to http_port + 1)
    #[arg(long)]
    ws_port: Option<u16>,

    /// Bind address
    #[arg(long, default_value = "0.0.0.0")]
    bind: String,
}

const INDEX_HTML: &str = include_str!("../static/index.html");

fn main() {
    let args = Args::parse();
    let ws_port = args.ws_port.unwrap_or(args.http_port + 1);

    let http_bind = format!("{}:{}", args.bind, args.http_port);
    let ws_bind = format!("{}:{}", args.bind, ws_port);

    println!("gb-web: HTTPサーバー起動 http://{}", http_bind);
    println!("gb-web: WebSocketサーバー起動 ws://{}", ws_bind);
    println!("ブラウザで http://localhost:{}/ を開いてください", args.http_port);

    let http_handle = thread::spawn(move || run_http_server(&http_bind));
    let ws_handle = thread::spawn(move || run_ws_server(&ws_bind));

    http_handle.join().ok();
    ws_handle.join().ok();
}

fn run_http_server(bind: &str) {
    let server = tiny_http::Server::http(bind).expect("HTTPサーバーの起動に失敗しました");
    for request in server.incoming_requests() {
        let response = tiny_http::Response::from_string(INDEX_HTML)
            .with_header(
                tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..])
                    .unwrap(),
            );
        let _ = request.respond(response);
    }
}

fn run_ws_server(bind: &str) {
    let listener = TcpListener::bind(bind).expect("WebSocketサーバーの起動に失敗しました");
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                thread::spawn(move || {
                    if let Err(e) = handle_connection(stream) {
                        eprintln!("接続処理エラー: {e}");
                    }
                });
            }
            Err(e) => eprintln!("接続受付エラー: {e}"),
        }
    }
}

const SAMPLE_RATE: u32 = 44100;

fn handle_connection(stream: TcpStream) -> Result<(), Box<dyn std::error::Error>> {
    stream.set_nodelay(true).ok();
    let mut websocket = accept(stream)?;

    // First message from client must be the ROM upload (tag 0).
    let rom = loop {
        match websocket.read()? {
            Message::Binary(data) if !data.is_empty() && data[0] == 0 => {
                break data[1..].to_vec();
            }
            Message::Close(_) => return Ok(()),
            _ => continue,
        }
    };

    let mut gb = GameBoy::new(rom, SAMPLE_RATE);
    let title = gb.title();
    println!("ROM読込: {title:?}");

    // Send title to client.
    let mut title_msg = vec![2u8];
    title_msg.extend_from_slice(title.as_bytes());
    websocket.send(Message::Binary(title_msg))?;

    let mut joypad = JoypadState::default();
    let mut rgba = vec![0u8; SCREEN_W * SCREEN_H * 4];
    let frame_duration = Duration::from_secs_f64(1.0 / 59.7275);
    let mut last_frame = Instant::now();

    websocket.get_mut().set_nonblocking(true).ok();

    loop {
        // Drain any pending input/control messages without blocking.
        loop {
            match websocket.read() {
                Ok(Message::Binary(data)) if !data.is_empty() => match data[0] {
                    1 if data.len() >= 2 => {
                        let bits = data[1];
                        joypad = JoypadState {
                            up: bits & 1 != 0,
                            down: bits & 2 != 0,
                            left: bits & 4 != 0,
                            right: bits & 8 != 0,
                            a: bits & 16 != 0,
                            b: bits & 32 != 0,
                            start: bits & 64 != 0,
                            select: bits & 128 != 0,
                        };
                    }
                    _ => {}
                },
                Ok(Message::Close(_)) => return Ok(()),
                Ok(_) => continue,
                Err(tungstenite::Error::Io(ref e)) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    break;
                }
                Err(_) => return Ok(()),
            }
        }

        gb.set_joypad(joypad);
        gb.run_frame();

        // Encode framebuffer as RGBA8888 and send.
        for (i, &px) in gb.framebuffer().iter().enumerate() {
            let r = ((px >> 16) & 0xFF) as u8;
            let g = ((px >> 8) & 0xFF) as u8;
            let b = (px & 0xFF) as u8;
            let o = i * 4;
            rgba[o] = r;
            rgba[o + 1] = g;
            rgba[o + 2] = b;
            rgba[o + 3] = 255;
        }
        let mut frame_msg = Vec::with_capacity(1 + rgba.len());
        frame_msg.push(0u8);
        frame_msg.extend_from_slice(&rgba);
        if websocket.send(Message::Binary(frame_msg)).is_err() {
            return Ok(());
        }

        // Audio.
        let samples = gb.drain_audio();
        if !samples.is_empty() {
            let mut audio_msg = Vec::with_capacity(1 + samples.len() * 4);
            audio_msg.push(1u8);
            for s in &samples {
                audio_msg.extend_from_slice(&s.to_le_bytes());
            }
            if websocket.send(Message::Binary(audio_msg)).is_err() {
                return Ok(());
            }
        }

        // Frame pacing.
        let elapsed = last_frame.elapsed();
        if elapsed < frame_duration {
            thread::sleep(frame_duration - elapsed);
        }
        last_frame = Instant::now();
    }
}

// Silence unused import warning when Read trait is not otherwise invoked directly.
#[allow(dead_code)]
fn _unused(_r: &mut dyn Read) {}
