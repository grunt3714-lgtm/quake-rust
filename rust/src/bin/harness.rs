//! The parity harness runner: feeds the port the same cases the C harness
//! (ref/harness/common_harness.c) gets and prints the same output format.
//!
//! Protocol (one line per case, hex everywhere):
//!   input : <group> <op> <hexarg>...
//!   output: the hex bytes the operation produces, then '\n'
//!
//! This file is protected: it defines the API the ported modules must
//! fill in, so a PR cannot make itself pass by changing the harness.

use std::io::{Read, Write};

use quake_rust::common::{byteorder, msg, parse, strings};
use quake_rust::engine::sound;

const MAX_MSGLEN: usize = 8000;

struct H {
    sb: msg::SizeBuf,
    rs: msg::ReadState,
    out: Vec<u8>,
}

fn phex(out: &mut Vec<u8>, data: &[u8]) {
    for b in data {
        out.push(b"0123456789abcdef"[(b >> 4) as usize]);
        out.push(b"0123456789abcdef"[(b & 15) as usize]);
    }
}

fn out_i(out: &mut Vec<u8>, v: i32) {
    phex(out, &v.to_le_bytes());
}

fn out_f(out: &mut Vec<u8>, f: f32) {
    phex(out, &f.to_bits().to_le_bytes());
}

fn unhex(s: &[u8]) -> Vec<u8> {
    if s == b"-" {
        return Vec::new(); // an empty argument, written as "-" by gen.py
    }
    let mut v = Vec::with_capacity(s.len() / 2);
    let mut i = 0;
    while i + 1 < s.len() {
        let d = |c: u8| -> u8 {
            match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => panic!("unhex: bad digit"),
            }
        };
        v.push(d(s[i]) << 4 | d(s[i + 1]));
        i += 2;
    }
    v
}

fn u16(b: &[u8]) -> usize {
    (b[0] as u16 | (b[1] as u16) << 8) as usize
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("read stdin");

    let mut h = H {
        // SZ_Alloc(&net_message, MAX_MSGLEN) in the C harness: zeroed,
        // min 256. The port's own alloc() is not involved at startup.
        sb: msg::SizeBuf {
            data: vec![0u8; MAX_MSGLEN],
            maxsize: MAX_MSGLEN,
            cursize: 0,
            allowoverflow: false,
            overflowed: false,
        },
        rs: msg::ReadState::default(),
        out: Vec::new(),
    };

    for line in input.lines() {
        let mut toks = line.split(' ').filter(|t| !t.is_empty());
        let group = toks.next().unwrap_or("");
        let op = toks.next().unwrap_or("");
        if group == "sound" {
            // A sound case is one line holding a whole script of operations
            // separated by ";"; sound.rs owns the tokenizer, the per-case
            // state reset and the dump. The generic hex-argument parsing
            // below does not apply to it (its args are decimal ints, float
            // bit patterns and hex names), so dispatch before it runs.
            let status = sound::run_case(&line[5..], &mut h.out);
            if status != 0 {
                h.out.extend_from_slice(format!("status {}", status).as_bytes());
            }
            h.out.push(b'\n');
            continue;
        }
        let args: Vec<Vec<u8>> = toks.map(|t| unhex(t.as_bytes())).collect();
        if group.is_empty() || op.is_empty() {
            continue;
        }

        match (group, op) {
            // ------------------------------------------------------------
            ("strings", "memset") => {
                let (buf, fill, count) = (&args[0], args[1][0] as i32, u16(&args[2]));
                // count may exceed the argument (the C harness writes past it
                // and prints only the argument's length), so size for both
                let mut dest = vec![0u8; buf.len().max(count)];
                dest[..buf.len()].copy_from_slice(buf);
                strings::q_memset(&mut dest, fill, count);
                phex(&mut h.out, &dest[..buf.len()]);
            }
            ("strings", "memcpy") => {
                let mut dest = args[0].clone();
                strings::q_memcpy(&mut dest, &args[1]);
                phex(&mut h.out, &dest);
            }
            ("strings", "memcmp") => {
                let count = u16(&args[2]);
                out_i(&mut h.out, strings::q_memcmp(&args[0], &args[1], count));
            }
            ("strings", "strcpy_len") => {
                let src = &args[0];
                let mut dest = vec![0u8; src.len()];
                strings::q_strcpy(&mut dest, src);
                out_i(&mut h.out, strings::q_strlen(&dest));
            }
            ("strings", "strncpy") => {
                let count = u16(&args[1]);
                let mut dest = vec![0u8; count];
                strings::q_strncpy(&mut dest, &args[0], count);
                phex(&mut h.out, &dest);
            }
            ("strings", "strlen") => {
                out_i(&mut h.out, strings::q_strlen(&args[0]));
            }
            ("strings", "strrchr") => {
                match strings::q_strrchr(&args[0], args[1][0]) {
                    None => h.out.push(b'0'),
                    Some(i) => {
                        h.out.push(b'1');
                        phex(&mut h.out, &args[0][i..]);
                    }
                }
            }
            ("strings", "strcat") => {
                // a ends in NUL: strip it, append b (which brings its own)
                let mut dest = args[0][..args[0].len() - 1].to_vec();
                strings::q_strcat(&mut dest, &args[1]);
                phex(&mut h.out, &dest);
            }
            ("strings", "strcmp") => {
                out_i(&mut h.out, strings::q_strcmp(&args[0], &args[1]));
            }
            ("strings", "strncmp") => {
                out_i(&mut h.out, strings::q_strncmp(&args[0], &args[1], u16(&args[2])));
            }
            ("strings", "strncasecmp") => {
                out_i(&mut h.out, strings::q_strncasecmp(&args[0], &args[1], u16(&args[2])));
            }
            ("strings", "strcasecmp") => {
                out_i(&mut h.out, strings::q_strcasecmp(&args[0], &args[1]));
            }
            ("strings", "atoi") => {
                out_i(&mut h.out, strings::q_atoi(&args[0]));
            }
            ("strings", "atof") => {
                out_f(&mut h.out, strings::q_atof(&args[0]));
            }
            ("strings", "memsearch") => {
                out_i(&mut h.out, strings::memsearch(&args[0], args[1][0]));
            }
            // ------------------------------------------------------------
            ("byteorder", "shortswap") => {
                let v = i16::from_le_bytes([args[0][0], args[0][1]]);
                phex(&mut h.out, &byteorder::short_swap(v).to_le_bytes());
            }
            ("byteorder", "longswap") => {
                let v = i32::from_le_bytes([args[0][0], args[0][1], args[0][2], args[0][3]]);
                phex(&mut h.out, &byteorder::long_swap(v).to_le_bytes());
            }
            ("byteorder", "floatswap") => {
                let v = f32::from_bits(u32::from_le_bytes([
                    args[0][0], args[0][1], args[0][2], args[0][3],
                ]));
                out_f(&mut h.out, byteorder::float_swap(v));
            }
            // ------------------------------------------------------------
            ("msg", "run") => {
                h.sb.cursize = 0;
                h.sb.overflowed = false;
                h.rs.begin();

                let mut i = 0;
                while i < args.len() {
                    let o = args[i].clone();
                    let o = String::from_utf8(o).unwrap();
                    i += 1;
                    match o.as_str() {
                        "wchar" => msg::msg_write_char(&mut h.sb, args[i][0] as i8 as i32),
                        "wbyte" => msg::msg_write_byte(&mut h.sb, args[i][0] as i32),
                        "wshort" => {
                            msg::msg_write_short(&mut h.sb, i16::from_le_bytes([args[i][0], args[i][1]]) as i32)
                        }
                        "wlong" => msg::msg_write_long(
                            &mut h.sb,
                            i32::from_le_bytes([args[i][0], args[i][1], args[i][2], args[i][3]]),
                        ),
                        "wfloat" => msg::msg_write_float(
                            &mut h.sb,
                            f32::from_bits(u32::from_le_bytes([
                                args[i][0], args[i][1], args[i][2], args[i][3],
                            ])),
                        ),
                        "wcoord" => msg::msg_write_coord(
                            &mut h.sb,
                            f32::from_bits(u32::from_le_bytes([
                                args[i][0], args[i][1], args[i][2], args[i][3],
                            ])),
                        ),
                        "wangle" => msg::msg_write_angle(
                            &mut h.sb,
                            f32::from_bits(u32::from_le_bytes([
                                args[i][0], args[i][1], args[i][2], args[i][3],
                            ])),
                        ),
                        "wstring" => msg::msg_write_string(&mut h.sb, &args[i]),
                        "rchar" => out_i(&mut h.out, msg::msg_read_char(&h.sb, &mut h.rs)),
                        "rbyte" => out_i(&mut h.out, msg::msg_read_byte(&h.sb, &mut h.rs)),
                        "rshort" => out_i(&mut h.out, msg::msg_read_short(&h.sb, &mut h.rs)),
                        "rlong" => out_i(&mut h.out, msg::msg_read_long(&h.sb, &mut h.rs)),
                        "rfloat" => out_f(&mut h.out, msg::msg_read_float(&h.sb, &mut h.rs)),
                        "rstring" => {
                            let s = msg::msg_read_string(&h.sb, &mut h.rs);
                            phex(&mut h.out, &s);
                            phex(&mut h.out, &[0]);
                        }
                        "rcoord" => out_f(&mut h.out, msg::msg_read_coord(&h.sb, &mut h.rs)),
                        "rangle" => out_f(&mut h.out, msg::msg_read_angle(&h.sb, &mut h.rs)),
                        _ => panic!("unknown msg op {}", o),
                    }
                    // write ops carry one argument, read ops none
                    if o.starts_with('w') {
                        i += 1;
                    }
                }
                out_i(&mut h.out, h.rs.readcount as i32);
                h.out.push(if h.rs.badread { b'1' } else { b'0' });
            }
            // ------------------------------------------------------------
            ("parse", "com_parse") => {
                let mut data = args[0].clone();
                data.push(0); // the C harness NUL-terminates its copy
                let mut pos = 0usize;
                let mut token = Vec::new();
                loop {
                    token.clear();
                    if !parse::com_parse(&data, &mut pos, &mut token) {
                        break;
                    }
                    phex(&mut h.out, &token);
                    // the C harness prints the token's NUL as the hex
                    // digits '00' (phex(com_token, strlen+1)); mirror that
                    h.out.extend_from_slice(b"00");
                    h.out.push(b'|');
                }
                h.out.push(b'~');
            }
            ("parse", "va") => {
                let fmt = &args[0];
                // pair conversions with the arguments that follow, exactly
                // as the C harness's va_collect does (at most 8)
                let mut convs = Vec::new();
                let mut ai = 1usize;
                let mut k = 0;
                while k < fmt.len() && convs.len() < 8 {
                    // spec end: skip flags, width and precision, as the C
                    // harness's va_spec_end does; "%%" consumes both bytes
                    let mut e: Option<usize> = None;
                    if fmt[k] == b'%' {
                        let mut j = k + 1;
                        if j < fmt.len() && fmt[j] == b'%' {
                            k += 1;
                        } else {
                            while j < fmt.len() && b"-+ #0".contains(&fmt[j]) {
                                j += 1;
                            }
                            while j < fmt.len() && fmt[j].is_ascii_digit() {
                                j += 1;
                            }
                            if j < fmt.len() && fmt[j] == b'.' {
                                j += 1;
                                while j < fmt.len() && fmt[j].is_ascii_digit() {
                                    j += 1;
                                }
                            }
                            if j < fmt.len() && fmt[j] != 0 && b"diuoxXcsp".contains(&fmt[j]) {
                                e = Some(j);
                            }
                        }
                    }
                    if let Some(j) = e {
                        let c = fmt[j];
                        k = j;
                        if ai >= args.len() {
                            break;
                        }
                        convs.push(if c == b's' {
                            parse::VaArg::Str(args[ai].clone())
                        } else if c == b'c' {
                            parse::VaArg::Char(args[ai][0])
                        } else {
                            parse::VaArg::Int(i32::from_le_bytes([
                                args[ai][0], args[ai][1], args[ai][2], args[ai][3],
                            ]))
                        });
                        ai += 1;
                    }
                    k += 1;
                }
                let res = parse::va(fmt, &convs);
                phex(&mut h.out, &res);
                // phex(res, strlen(res)+1) on the C side: the NUL is '00'
                h.out.extend_from_slice(b"00");
            }
            ("parse", "skippath") => {
                let i = parse::com_skip_path(&args[0]);
                phex(&mut h.out, &args[0][i..]);
            }
            ("parse", "stripext") => {
                let mut out = Vec::new();
                parse::com_strip_extension(&args[0], &mut out);
                phex(&mut h.out, &out);
                h.out.extend_from_slice(b"00");
            }
            ("parse", "fileext") => {
                let i = parse::com_file_extension(&args[0]);
                phex(&mut h.out, &args[0][i..]);
            }
            ("parse", "filebase") => {
                let mut out = Vec::new();
                parse::com_file_base(&args[0], &mut out);
                phex(&mut h.out, &out);
                h.out.extend_from_slice(b"00");
            }
            ("parse", "defext") => {
                let mut path = args[0].clone();
                path.pop(); // trailing NUL, as the C harness strips it
                parse::com_default_extension(&mut path, &args[1]);
                phex(&mut h.out, &path);
                h.out.extend_from_slice(b"00");
            }
            _ => panic!("unknown case {} {}", group, op),
        }
        h.out.push(b'\n');
    }

    std::io::stdout().write_all(&h.out).expect("write stdout");
}