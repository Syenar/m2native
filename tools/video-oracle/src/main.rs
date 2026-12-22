//! Decodes movies with the libtheora 1.0 code inside the player's own
//! rk_theora.dll and with m2-video, and compares every frame (Y, Cb and Cr of
//! the whole coded frame).
//!
//! Only the pure decoding functions are called (`th_decode_headerin`,
//! `th_decode_alloc`, `th_decode_packetin`, `th_decode_ycbcr_out`); the
//! track/Direct3D/DirectSound side of the DLL is never touched, so nothing is
//! shown or played. Loading the DLL runs its DllMain, which only sets up its
//! memory pools.
//!
//! ```text
//! cargo build --release --target i686-pc-windows-msvc --manifest-path tools/video-oracle/Cargo.toml
//! video-oracle PATH\TO\rk_theora.dll MOVIE.ogg...
//! ```

#[cfg(not(all(windows, target_arch = "x86")))]
fn main() {
    eprintln!("video-oracle must be built for i686-pc-windows-msvc (rk_theora.dll is 32-bit)");
    std::process::exit(2);
}

#[cfg(all(windows, target_arch = "x86"))]
fn main() {
    std::process::exit(oracle::run());
}

#[cfg(all(windows, target_arch = "x86"))]
mod oracle {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    use m2_video::ogg::{Demux, StreamKind};
    use m2_video::Movie;

    /// rk_theora.dll as shipped (PE time stamp) and where its functions are.
    const TIMESTAMP: u32 = 0x4b70_0f04;
    const IMAGE_BASE: usize = 0x1000_0000;
    const TH_DECODE_HEADERIN: usize = 0x1002_eeb0;
    const TH_DECODE_ALLOC: usize = 0x1002_e150;
    const TH_DECODE_PACKETIN: usize = 0x1002_e330;
    const TH_DECODE_YCBCR_OUT: usize = 0x1002_e820;

    #[repr(C)]
    struct OggPacket {
        packet: *const u8,
        bytes: i32,
        b_o_s: i32,
        e_o_s: i32,
        granulepos: i64,
        packetno: i64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ImgPlane {
        width: i32,
        height: i32,
        stride: i32,
        data: *const u8,
    }

    type HeaderIn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut *mut c_void, *const OggPacket) -> i32;
    type Alloc = unsafe extern "C" fn(*const c_void, *const c_void) -> *mut c_void;
    type PacketIn = unsafe extern "C" fn(*mut c_void, *const OggPacket, *mut i64) -> i32;
    type YcbcrOut = unsafe extern "C" fn(*mut c_void, *mut ImgPlane) -> i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn SetErrorMode(mode: u32) -> u32;
    }

    struct Dll {
        base: usize,
    }

    impl Dll {
        fn load(path: &str) -> Result<Dll, String> {
            let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            let pe = u32::from_le_bytes(bytes[0x3c..0x40].try_into().unwrap()) as usize;
            let ts = u32::from_le_bytes(bytes[pe + 8..pe + 12].try_into().unwrap());
            if ts != TIMESTAMP {
                return Err(format!("{path}: unexpected build (time stamp {ts:#x}, want {TIMESTAMP:#x})"));
            }
            let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(Some(0)).collect();
            // No error dialogs; resolve the DLL's imports next to it.
            unsafe { SetErrorMode(0x0001 | 0x8000) };
            let h = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), 0x0000_0008) };
            if h.is_null() {
                return Err(format!("{path}: LoadLibrary failed ({})", std::io::Error::last_os_error()));
            }
            Ok(Dll { base: h as usize })
        }

        unsafe fn func<T: Copy>(&self, addr: usize) -> T {
            let p = self.base + (addr - IMAGE_BASE);
            std::mem::transmute_copy(&p)
        }
    }

    struct Theora {
        packetin: PacketIn,
        ycbcr_out: YcbcrOut,
        dec: *mut c_void,
    }

    fn open_theora(dll: &Dll, packets: &[Vec<u8>]) -> Result<Theora, String> {
        unsafe {
            let headerin: HeaderIn = dll.func(TH_DECODE_HEADERIN);
            let alloc: Alloc = dll.func(TH_DECODE_ALLOC);
            let mut info = vec![0u8; 256];
            // th_info_init defaults: version 3.2.1, 4:2:0, keyframe shift 6.
            info[0] = 3;
            info[1] = 2;
            info[2] = 1;
            let mut comment = vec![0u8; 64];
            let mut setup: *mut c_void = std::ptr::null_mut();
            for (i, p) in packets.iter().take(3).enumerate() {
                let op = OggPacket { packet: p.as_ptr(), bytes: p.len() as i32, b_o_s: (i == 0) as i32, e_o_s: 0, granulepos: 0, packetno: i as i64 };
                let r = headerin(info.as_mut_ptr().cast(), comment.as_mut_ptr().cast(), &mut setup, &op);
                if r < 0 {
                    return Err(format!("th_decode_headerin failed on header {i}: {r}"));
                }
            }
            let dec = alloc(info.as_ptr().cast(), setup);
            if dec.is_null() {
                return Err("th_decode_alloc failed".into());
            }
            Ok(Theora { packetin: dll.func(TH_DECODE_PACKETIN), ycbcr_out: dll.func(TH_DECODE_YCBCR_OUT), dec })
        }
    }

    impl Theora {
        /// Decodes one packet; returns libtheora's result code.
        fn decode(&mut self, p: &[u8], packetno: i64, last: bool) -> i32 {
            let op = OggPacket { packet: p.as_ptr(), bytes: p.len() as i32, b_o_s: 0, e_o_s: last as i32, granulepos: -1, packetno };
            let mut gp = 0i64;
            unsafe { (self.packetin)(self.dec, &op, &mut gp) }
        }

        /// The current frame as three tightly packed top-down planes.
        fn planes(&mut self) -> [(usize, usize, Vec<u8>); 3] {
            let mut buf = [ImgPlane { width: 0, height: 0, stride: 0, data: std::ptr::null() }; 3];
            unsafe { (self.ycbcr_out)(self.dec, buf.as_mut_ptr()) };
            buf.map(|p| {
                let (w, h) = (p.width as usize, p.height as usize);
                let mut out = Vec::with_capacity(w * h);
                for y in 0..h {
                    let row = unsafe { p.data.offset(y as isize * p.stride as isize) };
                    out.extend_from_slice(unsafe { std::slice::from_raw_parts(row, w) });
                }
                (w, h, out)
            })
        }
    }

    fn compare_movie(dll: &Dll, path: &str) -> Result<(u64, u64), String> {
        let data = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let demux = Demux::scan(&data);
        let si = demux.first(StreamKind::Theora).ok_or("no Theora stream")?;
        let s = &demux.streams[si];
        let mut scratch = Vec::new();
        let packets: Vec<Vec<u8>> = (0..s.packets.len()).map(|i| s.packet(&data, i, &mut scratch).to_vec()).collect();
        let mut theirs = open_theora(dll, &packets)?;
        let mut ours = Movie::open(data.clone()).map_err(|e| e.to_string())?;
        let (mut frames, mut bad) = (0u64, 0u64);
        let n = packets.len();
        for (i, p) in packets.iter().enumerate().skip(3) {
            let r = theirs.decode(p, i as i64, i + 1 == n);
            let step = ours.next_frame();
            if r < 0 {
                if step.is_ok() {
                    println!("  frame {}: rk_theora error {r}, m2-video decoded it", i - 3);
                    bad += 1;
                }
                continue;
            }
            frames += 1;
            let planes = theirs.planes();
            let f = ours.frame().ok_or("no picture")?;
            let mine = [&f.y, &f.cb, &f.cr];
            let mut diff = 0usize;
            for (pli, ((w, h, t), o)) in planes.iter().zip(mine).enumerate() {
                if t.len() != o.len() {
                    return Err(format!("frame {}: plane {pli} is {w}x{h} in rk_theora", i - 3));
                }
                diff += t.iter().zip(o.iter()).filter(|(a, b)| a != b).count();
            }
            if diff > 0 {
                if bad < 5 {
                    println!("  frame {}: {diff} samples differ", i - 3);
                }
                bad += 1;
            }
        }
        Ok((frames, bad))
    }

    pub fn run() -> i32 {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let Some((dll_path, movies)) = args.split_first() else {
            eprintln!("usage: video-oracle rk_theora.dll MOVIE.ogg...");
            return 2;
        };
        let dll = match Dll::load(dll_path) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("{e}");
                return 2;
            }
        };
        let (mut total, mut total_bad, mut failed) = (0u64, 0u64, 0);
        for m in movies {
            let t = std::time::Instant::now();
            match compare_movie(&dll, m) {
                Ok((frames, bad)) => {
                    println!("{} {m}: {frames} frames, {bad} differ from rk_theora [{:.1} s]", if bad == 0 { "ok  " } else { "DIFF" }, t.elapsed().as_secs_f64());
                    total += frames;
                    total_bad += bad;
                    failed += (bad > 0) as u32;
                }
                Err(e) => {
                    println!("FAIL {m}: {e}");
                    failed += 1;
                }
            }
        }
        println!("{} movies, {total} frames compared with rk_theora.dll, {total_bad} differ", movies.len());
        (failed > 0) as i32
    }
}
