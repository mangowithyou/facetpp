use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::process;
use std::thread;
use std::time::{Duration, Instant};

const DEFAULT_CAP_TOKEN: &str = "gempp-cap-ovl-ipc-01";

/// Pure std SHA-1 (RFC 3174) for RFC 6455 WebSocket handshake accept key.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            let b = i * 4;
            w[i] = u32::from_be_bytes([chunk[b], chunk[b + 1], chunk[b + 2], chunk[b + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }
    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn b64_encode(input: &[u8]) -> String {
    const LUT: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for ch in input.chunks(3) {
        let b0 = ch[0] as u32;
        let b1 = if ch.len() > 1 { ch[1] as u32 } else { 0 };
        let b2 = if ch.len() > 2 { ch[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(LUT[((triple >> 18) & 0x3F) as usize] as char);
        out.push(LUT[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if ch.len() > 1 { LUT[((triple >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if ch.len() > 2 { LUT[(triple & 0x3F) as usize] as char } else { '=' });
    }
    out
}

fn ws_send_text(stream: &mut TcpStream, text: &str) -> std::io::Result<()> {
    let payload = text.as_bytes();
    let mut hdr = vec![0x81u8]; // FIN + text frame
    if payload.len() < 126 {
        hdr.push(payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        hdr.push(126);
        hdr.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        hdr.push(127);
        hdr.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    stream.write_all(&hdr)?;
    stream.write_all(payload)?;
    stream.flush()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn json_escape(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len());
    for c in msg.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            _ => out.push(c),
        }
    }
    out
}

fn json_err(code: &str, msg: &str) {
    eprintln!("{{\"ok\":false,\"err\":\"{}\",\"msg\":\"{}\"}}", code, json_escape(msg));
}

/// Extract top-level JSON object string/primitive fields safely (immune to escaped substrings inside values).
fn extract_top_level_fields(line: &str) -> Vec<(String, String)> {
    let b = line.as_bytes();
    let mut i = 0usize;
    let skip_ws = |p: &mut usize| {
        while *p < b.len() && b[*p].is_ascii_whitespace() {
            *p += 1;
        }
    };
    let read_str = |p: &mut usize| -> Option<String> {
        if b.get(*p) != Some(&b'"') {
            return None;
        }
        *p += 1;
        let mut raw = Vec::new();
        while *p < b.len() {
            let c = b[*p];
            *p += 1;
            if c == b'"' {
                return String::from_utf8(raw).ok();
            }
            if c == b'\\' {
                let esc = *b.get(*p)?;
                *p += 1;
                match esc {
                    b'"' => raw.push(b'"'),
                    b'\\' => raw.push(b'\\'),
                    b'/' => raw.push(b'/'),
                    b'n' => raw.push(b'\n'),
                    b'r' => raw.push(b'\r'),
                    b't' => raw.push(b'\t'),
                    x => raw.push(x),
                }
            } else {
                raw.push(c);
            }
        }
        None
    };
    let mut out = Vec::new();
    skip_ws(&mut i);
    if b.get(i) != Some(&b'{') {
        return out;
    }
    i += 1;
    loop {
        skip_ws(&mut i);
        if b.get(i) == Some(&b'}') || i >= b.len() {
            break;
        }
        let Some(key) = read_str(&mut i) else {
            break;
        };
        skip_ws(&mut i);
        if b.get(i) != Some(&b':') {
            break;
        }
        i += 1;
        skip_ws(&mut i);
        let val = match b.get(i) {
            Some(b'"') => match read_str(&mut i) {
                Some(s) => s,
                None => break,
            },
            Some(b'{') | Some(b'[') => {
                let mut depth = 0usize;
                let mut in_str = false;
                let mut esc = false;
                let start = i;
                while i < b.len() {
                    let c = b[i];
                    i += 1;
                    if in_str {
                        if esc {
                            esc = false;
                        } else if c == b'\\' {
                            esc = true;
                        } else if c == b'"' {
                            in_str = false;
                        }
                    } else if c == b'"' {
                        in_str = true;
                    } else if c == b'{' || c == b'[' {
                        depth += 1;
                    } else if c == b'}' || c == b']' {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                }
                String::from_utf8_lossy(&b[start..i]).to_string()
            }
            Some(_) => {
                let start = i;
                while i < b.len() && b[i] != b',' && b[i] != b'}' && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                String::from_utf8_lossy(&b[start..i]).to_string()
            }
            None => break,
        };
        out.push((key, val));
        skip_ws(&mut i);
        if b.get(i) == Some(&b',') {
            i += 1;
        } else {
            break;
        }
    }
    out
}

fn read_line_bounded<R: BufRead>(reader: &mut R, out: &mut String, max_bytes: usize) -> std::io::Result<usize> {
    out.clear();
    let n = reader.take((max_bytes + 1) as u64).read_line(out)?;
    if n > max_bytes {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "line exceeds max length"));
    }
    Ok(n)
}

/// Validates capability token and handles one JSON-line cursor steering frame.
fn process_cursor_msg(line: &str, expected_cap: &str) -> String {
    let fields = extract_top_level_fields(line);
    let get_field = |key: &str| -> Option<&str> {
        fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    };
    let authorized = get_field("cap")
        .map(|tok| ct_eq(tok.as_bytes(), expected_cap.as_bytes()))
        .unwrap_or(false);
    if !authorized {
        return "{\"ok\":false,\"err\":\"E_CAP_DENIED\"}".into();
    }
    let seq: i64 = get_field("seq").and_then(|s| s.parse().ok()).unwrap_or(0);
    let x: f64 = get_field("x").and_then(|s| s.parse().ok()).filter(|v: &f64| v.is_finite()).unwrap_or(0.5);
    let y: f64 = get_field("y").and_then(|s| s.parse().ok()).filter(|v: &f64| v.is_finite()).unwrap_or(0.5);
    let state = get_field("state").unwrap_or("idle");
    let pulse: i64 = get_field("pulse").and_then(|s| s.parse().ok()).unwrap_or(0);
    format!(
        "{{\"ok\":true,\"ack\":{},\"x\":{},\"y\":{},\"state\":\"{}\",\"pulse\":{}}}",
        seq, x, y, json_escape(state), pulse
    )
}

#[cfg(unix)]
fn run_unix_server(sock_path: &str, cap: String, max_msgs: usize) -> Result<(), String> {
    let _ = std::fs::remove_file(sock_path);
    let listener = UnixListener::bind(sock_path).map_err(|e| format!("bind unix socket: {}", e))?;
    println!("{{\"ok\":true,\"mode\":\"unix_server\",\"sock\":\"{}\"}}", json_escape(sock_path));
    let mut handled = 0usize;
    for conn in listener.incoming() {
        let stream = match conn {
            Ok(s) => s,
            Err(_) => continue,
        };
        let cloned = match stream.try_clone() {
            Ok(c) => c,
            Err(_) => continue,
        };
        let mut reader = BufReader::new(cloned);
        let mut writer = stream;
        let mut line = String::new();
        while matches!(read_line_bounded(&mut reader, &mut line, 65536), Ok(n) if n > 0) {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                let ack = process_cursor_msg(trimmed, &cap);
                let _ = writeln!(writer, "{}", ack);
                let _ = writer.flush();
                handled += 1;
                if max_msgs > 0 && handled >= max_msgs {
                    let _ = std::fs::remove_file(sock_path);
                    return Ok(());
                }
            }
            line.clear();
        }
    }
    Ok(())
}

#[cfg(unix)]
fn run_unix_driver(sock_path: &str, cap: &str, frames: usize) -> Result<(), String> {
    let mut stream = UnixStream::connect(sock_path).map_err(|e| format!("connect unix socket: {}", e))?;
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| format!("clone socket: {}", e))?);
    let states = ["idle", "thinking", "pointing", "click"];
    let mut rtts_us = Vec::with_capacity(frames);
    let mut acks = 0usize;

    // 1 negative auth check first
    let _ = writeln!(stream, "{{\"cap\":\"bad-token\",\"seq\":0,\"x\":0,\"y\":0,\"state\":\"idle\"}}");
    let _ = stream.flush();
    let mut resp = String::new();
    let _ = read_line_bounded(&mut reader, &mut resp, 65536);
    let auth_rejected = resp.contains("E_CAP_DENIED");

    for i in 1..=frames {
        let t = i as f32 / frames.max(1) as f32;
        let ang = t * std::f32::consts::TAU * 2.0;
        let x = 0.5 + ang.cos() * 0.30;
        let y = 0.5 + (ang * 1.5).sin() * 0.24;
        let glow = 0.75 + 0.35 * (ang * 3.0).sin().abs();
        let st = states[i % states.len()];
        let pulse = if i % 8 == 0 { 1 } else { 0 };
        let msg = format!(
            "{{\"cap\":\"{}\",\"seq\":{},\"x\":{:.4},\"y\":{:.4},\"glow\":{:.3},\"trail\":18,\"state\":\"{}\",\"pulse\":{}}}",
            cap, i, x, y, glow, st, pulse
        );
        let t0 = Instant::now();
        writeln!(stream, "{}", msg).map_err(|e| format!("write frame: {}", e))?;
        stream.flush().map_err(|e| format!("flush frame: {}", e))?;
        let n = read_line_bounded(&mut reader, &mut resp, 65536).map_err(|e| format!("read ack: {}", e))?;
        if n > 0 && resp.contains("\"ok\":true") {
            acks += 1;
        }
        rtts_us.push(t0.elapsed().as_secs_f64() * 1_000_000.0);
    }

    rtts_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let avg_us = rtts_us.iter().sum::<f64>() / rtts_us.len().max(1) as f64;
    let p99_us = rtts_us
        .get(((rtts_us.len() as f64 * 0.99) as usize).min(rtts_us.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0.0);
    println!(
        "{{\"ok\":true,\"mode\":\"unix_loopback\",\"frames\":{},\"acks\":{},\"auth_rejected\":{},\"rtt_avg_us\":{:.1},\"rtt_p99_us\":{:.1}}}",
        frames, acks, auth_rejected, avg_us, p99_us
    );
    Ok(())
}

fn run_tcp_server(addr: &str, cap: String, max_msgs: usize) -> Result<(), String> {
    let listener = TcpListener::bind(addr).map_err(|e| format!("bind tcp loopback: {}", e))?;
    let local = listener.local_addr().map_err(|e| format!("local_addr: {}", e))?;
    println!("{{\"ok\":true,\"mode\":\"tcp_server\",\"addr\":\"{}\"}}", json_escape(&local.to_string()));
    let mut handled = 0usize;
    for conn in listener.incoming() {
        let stream = match conn {
            Ok(s) => s,
            Err(_) => continue,
        };
        let _ = stream.set_nodelay(true);
        let cloned = match stream.try_clone() {
            Ok(c) => c,
            Err(_) => continue,
        };
        let mut reader = BufReader::new(cloned);
        let mut writer = stream;
        let mut line = String::new();
        while matches!(read_line_bounded(&mut reader, &mut line, 65536), Ok(n) if n > 0) {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                let ack = process_cursor_msg(trimmed, &cap);
                let _ = writeln!(writer, "{}", ack);
                let _ = writer.flush();
                handled += 1;
                if max_msgs > 0 && handled >= max_msgs {
                    return Ok(());
                }
            }
            line.clear();
        }
    }
    Ok(())
}

fn run_tcp_driver(addr: &str, cap: &str, frames: usize) -> Result<(), String> {
    let mut stream = TcpStream::connect(addr).map_err(|e| format!("connect tcp loopback: {}", e))?;
    let _ = stream.set_nodelay(true);
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| format!("clone tcp: {}", e))?);
    let states = ["idle", "thinking", "pointing", "click"];
    let mut rtts_us = Vec::with_capacity(frames);
    let mut acks = 0usize;
    let _ = writeln!(stream, "{{\"cap\":\"bad-token\",\"seq\":0,\"x\":0,\"y\":0,\"state\":\"idle\"}}");
    let _ = stream.flush();
    let mut resp = String::new();
    let _ = read_line_bounded(&mut reader, &mut resp, 65536);
    let auth_rejected = resp.contains("E_CAP_DENIED");
    for i in 1..=frames {
        let t = i as f32 / frames.max(1) as f32;
        let ang = t * std::f32::consts::TAU * 2.0;
        let msg = format!(
            "{{\"cap\":\"{}\",\"seq\":{},\"x\":{:.4},\"y\":{:.4},\"glow\":{:.3},\"trail\":18,\"state\":\"{}\",\"pulse\":{}}}",
            cap, i, 0.5 + ang.cos() * 0.30, 0.5 + (ang * 1.5).sin() * 0.24,
            0.75 + 0.35 * (ang * 3.0).sin().abs(), states[i % states.len()], if i % 8 == 0 { 1 } else { 0 }
        );
        let t0 = Instant::now();
        writeln!(stream, "{}", msg).map_err(|e| format!("write frame: {}", e))?;
        stream.flush().map_err(|e| format!("flush frame: {}", e))?;
        if read_line_bounded(&mut reader, &mut resp, 65536).map_err(|e| format!("read ack: {}", e))? > 0 && resp.contains("\"ok\":true") {
            acks += 1;
        }
        rtts_us.push(t0.elapsed().as_secs_f64() * 1_000_000.0);
    }
    rtts_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let avg_us = rtts_us.iter().sum::<f64>() / rtts_us.len().max(1) as f64;
    let p99_us = rtts_us.get(((rtts_us.len() as f64 * 0.99) as usize).min(rtts_us.len().saturating_sub(1))).copied().unwrap_or(0.0);
    println!(
        "{{\"ok\":true,\"mode\":\"tcp_loopback\",\"frames\":{},\"acks\":{},\"auth_rejected\":{},\"rtt_avg_us\":{:.1},\"rtt_p99_us\":{:.1}}}",
        frames, acks, auth_rejected, avg_us, p99_us
    );
    Ok(())
}

fn default_sock_path() -> String {
    env::temp_dir().join("facetpp_cursor.sock").display().to_string()
}

fn run_ws_server(addr: &str) -> Result<(), String> {
    let listener = TcpListener::bind(addr).map_err(|e| format!("bind ws tcp: {}", e))?;
    println!("{{\"ok\":true,\"mode\":\"ws_server\",\"url\":\"ws://{}/\"}}", json_escape(addr));
    for conn in listener.incoming() {
        let mut stream = match conn {
            Ok(s) => s,
            Err(_) => continue,
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        thread::spawn(move || {
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                return;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let key = req
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("sec-websocket-key:"))
                .and_then(|l| l.split_once(':'))
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_default();
            if key.is_empty() {
                return;
            }
            let accept_src = format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", key);
            let accept = b64_encode(&sha1(accept_src.as_bytes()));
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                accept
            );
            if stream.write_all(resp.as_bytes()).is_err() {
                return;
            }
            let states = ["orbit", "scan", "point", "pulse"];
            let mut seq = 0u64;
            loop {
                seq += 1;
                let ang = seq as f32 * 0.14;
                let x = 0.5 + ang.cos() * 0.30;
                let y = 0.5 + (ang * 1.6).sin() * 0.22;
                let glow = 0.8 + 0.35 * (ang * 2.5).sin().abs();
                let st = states[(seq as usize / 20) % states.len()];
                let pulse = if seq % 30 == 0 { 1 } else { 0 };
                let msg = format!(
                    "{{\"seq\":{},\"x\":{:.4},\"y\":{:.4},\"glow\":{:.3},\"trail\":20,\"state\":\"{}\",\"pulse\":{}}}",
                    seq, x, y, glow, st, pulse
                );
                if ws_send_text(&mut stream, &msg).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(33));
            }
        });
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "usage: facet-ipc <loopback [--frames N] | tcp-loopback [--frames N] | serve <sock|addr> [--max N] | drive <sock|addr> [--frames N] | ws-serve [127.0.0.1:8787]>"
        );
        process::exit(2);
    }
    let cap = args
        .windows(2)
        .find(|w| w[0] == "--cap")
        .map(|w| w[1].clone())
        .unwrap_or_else(|| DEFAULT_CAP_TOKEN.to_string());

    let res: Result<(), String> = match args[1].as_str() {
        "serve" => {
            let def_sock = default_sock_path();
            let sock = args.get(2).map(|s| s.as_str()).unwrap_or(&def_sock);
            let max_msgs = args
                .windows(2)
                .find(|w| w[0] == "--max")
                .and_then(|w| w[1].parse().ok())
                .unwrap_or(0);
            #[cfg(unix)]
            { run_unix_server(sock, cap, max_msgs) }
            #[cfg(not(unix))]
            { run_tcp_server(if sock.contains(':') { sock } else { "127.0.0.1:8786" }, cap, max_msgs) }
        }
        "drive" => {
            let def_sock = default_sock_path();
            let sock = args.get(2).map(|s| s.as_str()).unwrap_or(&def_sock);
            let frames = args
                .windows(2)
                .find(|w| w[0] == "--frames")
                .and_then(|w| w[1].parse().ok())
                .unwrap_or(64);
            #[cfg(unix)]
            { run_unix_driver(sock, &cap, frames) }
            #[cfg(not(unix))]
            { run_tcp_driver(if sock.contains(':') { sock } else { "127.0.0.1:8786" }, &cap, frames) }
        }
        "loopback" => {
            let frames = args
                .windows(2)
                .find(|w| w[0] == "--frames")
                .and_then(|w| w[1].parse().ok())
                .unwrap_or(64);
            #[cfg(unix)]
            {
                let sock = env::temp_dir()
                    .join(format!("facetpp_loop_{}.sock", process::id()))
                    .display()
                    .to_string();
                let sock_srv = sock.clone();
                let cap_srv = cap.clone();
                let h = thread::spawn(move || run_unix_server(&sock_srv, cap_srv, frames + 1));
                for _ in 0..50 {
                    if std::path::Path::new(&sock).exists() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                let r = run_unix_driver(&sock, &cap, frames);
                let _ = h.join();
                let _ = std::fs::remove_file(&sock);
                r
            }
            #[cfg(not(unix))]
            {
                let addr_res = TcpListener::bind("127.0.0.1:0")
                    .and_then(|l| l.local_addr().map(|a| a.to_string()))
                    .map_err(|e| format!("bind loopback: {}", e));
                match addr_res {
                    Ok(addr) => {
                        let addr_srv = addr.clone();
                        let cap_srv = cap.clone();
                        let h = thread::spawn(move || run_tcp_server(&addr_srv, cap_srv, frames + 1));
                        thread::sleep(Duration::from_millis(30));
                        let r = run_tcp_driver(&addr, &cap, frames);
                        let _ = h.join();
                        r
                    }
                    Err(e) => Err(e),
                }
            }
        }
        "tcp-loopback" => {
            let frames = args
                .windows(2)
                .find(|w| w[0] == "--frames")
                .and_then(|w| w[1].parse().ok())
                .unwrap_or(64);
            let addr_res = TcpListener::bind("127.0.0.1:0")
                .and_then(|l| l.local_addr().map(|a| a.to_string()))
                .map_err(|e| format!("bind loopback: {}", e));
            match addr_res {
                Ok(addr) => {
                    let addr_srv = addr.clone();
                    let cap_srv = cap.clone();
                    let h = thread::spawn(move || run_tcp_server(&addr_srv, cap_srv, frames + 1));
                    thread::sleep(Duration::from_millis(30));
                    let r = run_tcp_driver(&addr, &cap, frames);
                    let _ = h.join();
                    r
                }
                Err(e) => Err(e),
            }
        }
        "ws-serve" => {
            let addr = args.get(2).map(|s| s.as_str()).unwrap_or("127.0.0.1:8787");
            run_ws_server(addr)
        }
        other => {
            json_err("E_ARG", &format!("unknown subcommand {}", other));
            process::exit(2);
        }
    };
    if let Err(e) = res {
        json_err("E_IPC", &e);
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sha1_rfc3174_vector() {
        let dig = sha1(b"abc");
        let hex: String = dig.iter().map(|b| format!("{:02x}", b)).collect();
        assert_eq!(hex, "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn test_ws_accept_key_rfc6455_vector() {
        let key = "dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
        assert_eq!(b64_encode(&sha1(key.as_bytes())), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }

    #[test]
    fn test_cap_auth_rejects_embedded_token_outside_cap_field() {
        let spoof = format!("{{\"cap\":\"bad\",\"state\":\"{}\",\"seq\":1}}", DEFAULT_CAP_TOKEN);
        assert!(process_cursor_msg(&spoof, DEFAULT_CAP_TOKEN).contains("E_CAP_DENIED"));
        let spoof_nested = format!("{{\"note\":\"\\\"cap\\\":\\\"{}\\\"\",\"cap\":\"bad\"}}", DEFAULT_CAP_TOKEN);
        assert!(process_cursor_msg(&spoof_nested, DEFAULT_CAP_TOKEN).contains("E_CAP_DENIED"));
        let spoof_missing = format!("{{\"note\":\"\\\"cap\\\":\\\"{}\\\"\",\"seq\":1}}", DEFAULT_CAP_TOKEN);
        assert!(process_cursor_msg(&spoof_missing, DEFAULT_CAP_TOKEN).contains("E_CAP_DENIED"));
        let valid = format!("{{\"cap\":\"{}\",\"state\":\"idle\",\"seq\":7}}", DEFAULT_CAP_TOKEN);
        assert!(process_cursor_msg(&valid, DEFAULT_CAP_TOKEN).contains("\"ack\":7"));
    }

    #[test]
    fn test_process_cursor_msg_sanitizes_json_fields() {
        let msg = format!("{{\"cap\":\"{}\",\"seq\":\"1,\\\"ok\\\":false\",\"x\":NaN,\"state\":\"a\\\"b\\nc\"}}", DEFAULT_CAP_TOKEN);
        let ack = process_cursor_msg(&msg, DEFAULT_CAP_TOKEN);
        assert!(ack.contains("\"ack\":0"));
        assert!(ack.contains("\"x\":0.5"));
        assert!(ack.contains("\"state\":\"a\\\"b\\nc\""));
    }
}
