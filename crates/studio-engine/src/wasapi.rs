//! Windows: the shortest microphone-to-ears path WASAPI allows.
//!
//! cpal opens shared streams at the audio engine's default period (10 ms)
//! whatever buffer size is asked, keeps the whole output buffer full (22
//! ms on common USB devices), and its priority boost doesn't take (it
//! passes a thread id as a handle). Here each stream runs on its own
//! thread registered with MMCSS "Pro Audio":
//!
//! - shared mode goes through IAudioClient3 at the smallest engine period
//!   the driver offers (often 128 frames, 2.7 ms, on standard drivers; 10
//!   ms on USB class drivers), and the output keeps a single period
//!   queued, more only if it ever runs dry;
//! - exclusive mode (DeviceChoice::exclusive) bypasses the audio engine:
//!   the device's own minimum period (3 ms on USB), but the device is the
//!   application's alone meanwhile; a device another application holds
//!   opens shared instead, and the caller is told.
//!
//! Anything that fails here returns its state so that cpal opens the
//! device the ordinary way (exclusive falls back on shared first).
//!
//! SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use anyhow::{anyhow, Result};
use windows::core::{w, PCWSTR};
use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, S_OK, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    eCapture, eRender, EDataFlow, IAudioCaptureClient, IAudioClient, IAudioClient3, IAudioRenderClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED,
    AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, DEVICE_STATE_ACTIVE, WAVEFORMATEX,
    WAVEFORMATEXTENSIBLE,
};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, AvSetMmThreadPriority, CreateEventW, WaitForSingleObject, AVRT_PRIORITY_HIGH,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

use crate::{InState, Rt, Shared};

/// Registers the calling thread with MMCSS as pro audio (the scheduler
/// then gives it the processor before ordinary threads). Also used on
/// cpal's own threads.
pub fn boost_thread() {
    unsafe {
        let mut idx = 0u32;
        let h = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut idx)
            .or_else(|_| AvSetMmThreadCharacteristicsW(w!("Audio"), &mut idx));
        if let Ok(h) = h {
            let _ = AvSetMmThreadPriority(h, AVRT_PRIORITY_HIGH);
        }
    }
}

fn debug() -> bool {
    std::env::var("AWRA_STUDIO_AUDIO_DEBUG").is_ok()
}

/// A running stream: its thread stops when this is dropped.
pub struct Stream {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fmt {
    F32,
    I16,
    /// 24 bits packed in 3 bytes.
    I24,
    /// 32-bit integers (24 valid bits left-justified read the same way).
    I32,
}

impl Fmt {
    fn bytes(self) -> usize {
        match self {
            Fmt::I16 => 2,
            Fmt::I24 => 3,
            Fmt::F32 | Fmt::I32 => 4,
        }
    }
}

/// The stream's format, held by value.
struct Mix {
    ext: WAVEFORMATEXTENSIBLE,
    channels: usize,
    rate: u32,
    fmt: Fmt,
}

impl Mix {
    fn ptr(&self) -> *const WAVEFORMATEX {
        &self.ext as *const _ as *const WAVEFORMATEX
    }

    fn new(fmt: Fmt, channels: u16, rate: u32) -> Mix {
        let mut x: WAVEFORMATEXTENSIBLE = unsafe { std::mem::zeroed() };
        let bits = fmt.bytes() as u16 * 8;
        x.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE as u16;
        x.Format.nChannels = channels;
        x.Format.nSamplesPerSec = rate;
        x.Format.wBitsPerSample = bits;
        x.Format.nBlockAlign = channels * bits / 8;
        x.Format.nAvgBytesPerSec = rate * x.Format.nBlockAlign as u32;
        x.Format.cbSize = 22;
        x.Samples.wValidBitsPerSample = if fmt == Fmt::I32 { 24 } else { bits };
        x.dwChannelMask = if channels == 1 { 4 } else { 3 };
        x.SubFormat = if fmt == Fmt::F32 { KSDATAFORMAT_SUBTYPE_IEEE_FLOAT } else { KSDATAFORMAT_SUBTYPE_PCM };
        Mix { ext: x, channels: channels as usize, rate, fmt }
    }
}

/// The audio engine's own format (shared mode works in it).
unsafe fn mix_format(client: &IAudioClient) -> Result<Mix> {
    let ptr = client.GetMixFormat()?;
    let f = std::ptr::read_unaligned(ptr);
    let mut ext: WAVEFORMATEXTENSIBLE = std::mem::zeroed();
    let size = (std::mem::size_of::<WAVEFORMATEX>() + f.cbSize as usize).min(std::mem::size_of_val(&ext));
    std::ptr::copy_nonoverlapping(ptr as *const u8, &mut ext as *mut _ as *mut u8, size);
    CoTaskMemFree(Some(ptr as *const _));
    let tag = f.wFormatTag as u32;
    let float = if tag == WAVE_FORMAT_EXTENSIBLE {
        let sub = ext.SubFormat;
        sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
    } else {
        tag == WAVE_FORMAT_IEEE_FLOAT
    };
    let fmt = match (float, f.wBitsPerSample) {
        (true, 32) => Fmt::F32,
        (false, 16) => Fmt::I16,
        (false, 24) => Fmt::I24,
        (false, 32) => Fmt::I32,
        _ => return Err(anyhow!("format du moteur audio non géré ({} bits)", { f.wBitsPerSample })),
    };
    Ok(Mix { ext, channels: f.nChannels.max(1) as usize, rate: f.nSamplesPerSec, fmt })
}

unsafe fn friendly_name(d: &IMMDevice) -> Option<String> {
    let store = d.OpenPropertyStore(STGM_READ).ok()?;
    let v = store.GetValue(&DEVPKEY_Device_FriendlyName as *const _ as *const PROPERTYKEY).ok()?;
    let raw = &v.as_raw().Anonymous.Anonymous;
    if raw.vt != VT_LPWSTR.0 {
        return None;
    }
    let p = *(&raw.Anonymous as *const _ as *const *const u16);
    PCWSTR(p).to_string().ok()
}

/// The active endpoint of that flow with that name (cpal's names).
unsafe fn find(flow: EDataFlow, name: &str) -> Result<IMMDevice> {
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let all = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
    for i in 0..all.GetCount()? {
        let d = all.Item(i)?;
        if friendly_name(&d).as_deref() == Some(name) {
            return Ok(d);
        }
    }
    Err(anyhow!("« {name} » introuvable dans WASAPI"))
}

/// A client initialised at the smallest period near the wish, with its
/// event, format and period (frames).
struct Opened {
    client: IAudioClient,
    event: HANDLE,
    mix: Mix,
    period: u32,
    exclusive: bool,
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.event);
        }
    }
}

unsafe fn with_event(client: IAudioClient, mix: Mix, period: u32, exclusive: bool) -> Result<Opened> {
    let event = CreateEventW(None, false, false, None)?;
    if let Err(e) = client.SetEventHandle(event) {
        let _ = CloseHandle(event);
        return Err(e.into());
    }
    Ok(Opened { client, event, mix, period, exclusive })
}

/// Shared mode at the smallest engine period near the wish.
unsafe fn open_shared(dev: &IMMDevice, name: &str, want: u32) -> Result<Opened> {
    let c3: IAudioClient3 = dev.Activate(CLSCTX_ALL, None)?;
    let client: IAudioClient = windows::core::Interface::cast(&c3)?;
    let mix = mix_format(&client)?;
    let (mut def, mut fund, mut min, mut max) = (0u32, 0u32, 0u32, 0u32);
    c3.GetSharedModeEnginePeriod(mix.ptr(), &mut def, &mut fund, &mut min, &mut max)?;
    let fund = fund.max(1);
    // the wish at the device's rate (the setting counts at 48 kHz), rounded
    // up to what the engine can do; 0: as small as it goes
    let want = if want == 0 { min } else { (want as u64 * mix.rate as u64 / 48000) as u32 };
    let period = (want.div_ceil(fund) * fund).clamp(min.max(fund), max.max(min).max(fund));
    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
    let period = match c3.InitializeSharedAudioStream(flags, period, mix.ptr(), None) {
        Ok(()) => period,
        // another application already set the engine's period: share it
        Err(_) => {
            let mut cur_fmt: *mut WAVEFORMATEX = std::ptr::null_mut();
            let mut cur = 0u32;
            c3.GetCurrentSharedModeEnginePeriod(&mut cur_fmt, &mut cur)?;
            if !cur_fmt.is_null() {
                CoTaskMemFree(Some(cur_fmt as *const _));
            }
            c3.InitializeSharedAudioStream(flags, cur, mix.ptr(), None)?;
            cur
        }
    };
    if debug() {
        eprintln!(
            "awra-studio: WASAPI partagé « {name} » {} Hz, période {period} trames (min {min}, défaut {def}, pas {fund})",
            mix.rate
        );
    }
    with_event(client, mix, period, false)
}

/// Exclusive mode: the first format the device takes (its engine's rate,
/// float first), at its smallest period or the wish.
unsafe fn open_exclusive(dev: &IMMDevice, name: &str, want: u32) -> Result<Opened> {
    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
    let shared = mix_format(&client)?;
    let mut chans = vec![shared.channels as u16, 2, 1];
    chans.dedup();
    let mix = chans
        .iter()
        .flat_map(|&ch| [Fmt::F32, Fmt::I32, Fmt::I24, Fmt::I16].map(|f| Mix::new(f, ch, shared.rate)))
        .find(|m| client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, m.ptr(), None) == S_OK)
        .ok_or_else(|| anyhow!("aucun format exclusif accepté"))?;
    let (mut def, mut min) = (0i64, 0i64);
    client.GetDevicePeriod(Some(&mut def), Some(&mut min))?;
    let hns = |frames: u32| (10_000_000.0 * frames as f64 / mix.rate as f64 + 0.5) as i64;
    let mut period = if want == 0 { min } else { hns(want).max(min) };
    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
    let mut client = client;
    if let Err(e) = client.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, flags, period, period, mix.ptr(), None) {
        if e.code() != AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
            return Err(e.into());
        }
        // the device wants whole packets: its aligned size, on a new client
        period = hns(client.GetBufferSize()?);
        client = dev.Activate(CLSCTX_ALL, None)?;
        client.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, flags, period, period, mix.ptr(), None)?;
    }
    let frames = client.GetBufferSize()?;
    if debug() {
        eprintln!(
            "awra-studio: WASAPI exclusif « {name} » {} Hz {} canaux {:?}, période {frames} trames ({:.2} ms, min {:.2} ms)",
            mix.rate,
            mix.channels,
            mix.fmt,
            period as f64 / 10_000.0,
            min as f64 / 10_000.0
        );
    }
    with_event(client, mix, frames, true)
}

unsafe fn open(flow: EDataFlow, name: &str, want: u32, exclusive: bool) -> Result<Opened> {
    let dev = find(flow, name)?;
    if exclusive {
        match open_exclusive(&dev, name, want) {
            Ok(o) => return Ok(o),
            Err(e) => eprintln!("awra-studio: mode exclusif impossible pour « {name} » ({e}) : mode partagé"),
        }
    }
    open_shared(&dev, name, want)
}

fn com_init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

/// Writes interleaved f32 into a device buffer of that format.
unsafe fn write_samples(fmt: Fmt, src: &[f32], dst: *mut u8) {
    match fmt {
        Fmt::F32 => std::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut f32, src.len()),
        Fmt::I16 => {
            let d = std::slice::from_raw_parts_mut(dst as *mut i16, src.len());
            for (o, x) in d.iter_mut().zip(src) {
                *o = (x.clamp(-1.0, 1.0) * 32767.0) as i16;
            }
        }
        Fmt::I24 => {
            let d = std::slice::from_raw_parts_mut(dst, src.len() * 3);
            for (o, x) in d.as_chunks_mut::<3>().0.iter_mut().zip(src) {
                let v = (x.clamp(-1.0, 1.0) * 8_388_607.0) as i32;
                o.copy_from_slice(&v.to_le_bytes()[..3]);
            }
        }
        Fmt::I32 => {
            let d = std::slice::from_raw_parts_mut(dst as *mut i32, src.len());
            for (o, x) in d.iter_mut().zip(src) {
                *o = (x.clamp(-1.0, 1.0) as f64 * 2_147_483_647.0) as i32;
            }
        }
    }
}

/// Reads a device buffer of that format into interleaved f32.
unsafe fn read_samples(fmt: Fmt, src: *const u8, len: usize, dst: &mut Vec<f32>) {
    dst.clear();
    match fmt {
        Fmt::F32 => dst.extend_from_slice(std::slice::from_raw_parts(src as *const f32, len)),
        Fmt::I16 => dst.extend(std::slice::from_raw_parts(src as *const i16, len).iter().map(|&x| x as f32 / 32768.0)),
        Fmt::I24 => dst.extend(
            std::slice::from_raw_parts(src, len * 3)
                .as_chunks::<3>()
                .0
                .iter()
                .map(|b| i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2_147_483_648.0),
        ),
        Fmt::I32 => {
            dst.extend(std::slice::from_raw_parts(src as *const i32, len).iter().map(|&x| x as f32 / 2_147_483_648.0))
        }
    }
}

/// Opens the output on its own thread; on failure the state comes back.
/// Returns the stream, the device's rate and whether it is exclusive.
#[allow(clippy::result_large_err)]
pub(crate) fn open_output(
    name: &str,
    want: u32,
    exclusive: bool,
    rt: Rt,
) -> Result<(Stream, u32, bool), (anyhow::Error, Rt)> {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(u32, bool), (anyhow::Error, Rt)>>(1);
    let name = name.to_string();
    let thread = std::thread::Builder::new()
        .name("awra-studio-wasapi-out".into())
        .spawn(move || {
            com_init();
            boost_thread();
            let mut rt = rt;
            let started = unsafe {
                (|| -> Result<(Opened, IAudioRenderClient, u32)> {
                    let o = open(eRender, &name, want, exclusive)?;
                    let render: IAudioRenderClient = o.client.GetService()?;
                    let size = o.client.GetBufferSize()?;
                    if o.exclusive {
                        // exclusive starts with a full buffer of silence
                        render.GetBuffer(size)?;
                        render.ReleaseBuffer(size, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
                    }
                    o.client.Start()?;
                    Ok((o, render, size))
                })()
            };
            let (o, render, size) = match started {
                Ok(x) => x,
                Err(e) => {
                    let _ = tx.send(Err((e, rt)));
                    return;
                }
            };
            rt.device_rate = o.mix.rate as f64;
            rt.shared.device_rate.store(o.mix.rate, Ordering::Relaxed);
            let _ = tx.send(Ok((o.mix.rate, o.exclusive)));
            let ch = o.mix.channels;
            let mut scratch = vec![0.0f32; size as usize * ch];
            // shared: one period queued is enough when the thread wakes on
            // time (measured: no dropout with every core busy); each dropout
            // adds a quarter period, up to two. AWRA_STUDIO_OUT_TARGET (% of
            // a period) fixes it instead. Exclusive: the whole buffer (one
            // period) at each event.
            let fixed: Option<u32> = std::env::var("AWRA_STUDIO_OUT_TARGET").ok().and_then(|v| v.parse().ok());
            let mut target = (o.period * fixed.unwrap_or(100) / 100).clamp(1, size);
            // the device runs dry when it takes less than real time asks:
            // what it consumed against the wall clock (the stream's own
            // position stops while starved, so it can't tell)
            let t0 = std::time::Instant::now();
            let (mut consumed, mut last, mut deficit_min, mut wakes) = (0u64, 0u32, f64::MAX, 0u64);
            // the baseline may creep up by 1000 ppm (clock drift), never jump
            let creep = o.period as f64 * 0.001;
            while !s2.load(Ordering::Relaxed) {
                if unsafe { WaitForSingleObject(o.event, 200) } != WAIT_OBJECT_0 {
                    continue;
                }
                wakes += 1;
                let res = unsafe {
                    (|| -> Result<()> {
                        let (padding, n) = if o.exclusive {
                            consumed += size as u64;
                            (0, size)
                        } else {
                            let padding = o.client.GetCurrentPadding()?;
                            consumed += last.saturating_sub(padding) as u64;
                            (padding, target.saturating_sub(padding))
                        };
                        last = padding + n;
                        // settled after half a second; half a period more
                        // missing than the baseline is a dropout
                        if wakes > (o.mix.rate as u64 / 2) / o.period.max(1) as u64 {
                            let deficit = t0.elapsed().as_secs_f64() * o.mix.rate as f64 - consumed as f64;
                            if deficit_min != f64::MAX && deficit > deficit_min + o.period as f64 / 2.0 {
                                rt.shared.out_glitches.fetch_add(1, Ordering::Relaxed);
                                deficit_min = deficit;
                                if fixed.is_none() && !o.exclusive {
                                    target = (target + o.period / 4).min((o.period * 2).min(size));
                                }
                            }
                            deficit_min =
                                if deficit_min == f64::MAX { deficit } else { (deficit_min + creep).min(deficit) };
                        }
                        rt.shared.out_queued.store(padding + n, Ordering::Relaxed);
                        if n == 0 {
                            return Ok(());
                        }
                        let p = render.GetBuffer(n)?;
                        let len = n as usize * ch;
                        if o.mix.fmt == Fmt::F32 {
                            rt.fill(std::slice::from_raw_parts_mut(p as *mut f32, len), ch);
                        } else {
                            rt.fill(&mut scratch[..len], ch);
                            write_samples(o.mix.fmt, &scratch[..len], p);
                        }
                        render.ReleaseBuffer(n, 0)?;
                        Ok(())
                    })()
                };
                if let Err(e) = res {
                    eprintln!("awra-studio: erreur de flux audio : {e}");
                    break;
                }
            }
        })
        .expect("audio thread");
    match rx.recv() {
        Ok(Ok((rate, ex))) => Ok((Stream { stop, thread: Some(thread) }, rate, ex)),
        Ok(Err((e, rt))) => {
            let _ = thread.join();
            Err((e, rt))
        }
        Err(_) => unreachable!("the output thread always answers"),
    }
}

/// Opens the microphone on its own thread; on failure the state comes
/// back. Returns the stream, the device's rate and whether it is
/// exclusive.
pub(crate) fn open_input(
    name: &str,
    want: u32,
    exclusive: bool,
    project_rate: u32,
    st: InState,
    shared: Arc<Shared>,
) -> Result<(Stream, u32, bool), (anyhow::Error, InState)> {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(u32, bool), (anyhow::Error, InState)>>(1);
    let name = name.to_string();
    let thread = std::thread::Builder::new()
        .name("awra-studio-wasapi-in".into())
        .spawn(move || {
            com_init();
            boost_thread();
            let mut st = st;
            let started = unsafe {
                (|| -> Result<(Opened, IAudioCaptureClient)> {
                    let o = open(eCapture, &name, want, exclusive)?;
                    let cap: IAudioCaptureClient = o.client.GetService()?;
                    o.client.Start()?;
                    Ok((o, cap))
                })()
            };
            let (o, cap) = match started {
                Ok(x) => x,
                Err(e) => {
                    let _ = tx.send(Err((e, st)));
                    return;
                }
            };
            st.set_rates(o.mix.rate, project_rate);
            shared.input_rate.store(o.mix.rate, Ordering::Relaxed);
            let _ = tx.send(Ok((o.mix.rate, o.exclusive)));
            let ch = o.mix.channels;
            let mut buf: Vec<f32> = Vec::with_capacity(o.period as usize * ch * 4);
            while !s2.load(Ordering::Relaxed) {
                if unsafe { WaitForSingleObject(o.event, 200) } != WAIT_OBJECT_0 {
                    continue;
                }
                let res = unsafe {
                    (|| -> Result<()> {
                        while cap.GetNextPacketSize()? > 0 {
                            let mut p: *mut u8 = std::ptr::null_mut();
                            let (mut n, mut flags) = (0u32, 0u32);
                            cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                            let len = n as usize * ch;
                            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                                buf.clear();
                                buf.resize(len, 0.0);
                            } else {
                                read_samples(o.mix.fmt, p, len, &mut buf);
                            }
                            st.feed(&buf, ch, &shared);
                            cap.ReleaseBuffer(n)?;
                        }
                        Ok(())
                    })()
                };
                if let Err(e) = res {
                    eprintln!("awra-studio: erreur d'entrée audio : {e}");
                    break;
                }
            }
        })
        .expect("audio thread");
    match rx.recv() {
        Ok(Ok((rate, ex))) => Ok((Stream { stop, thread: Some(thread) }, rate, ex)),
        Ok(Err((e, st))) => {
            let _ = thread.join();
            Err((e, st))
        }
        Err(_) => unreachable!("the input thread always answers"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_formats_round_trip() {
        let src = [0.0f32, 0.5, -0.5, 0.999, -1.0, 0.123_456];
        for fmt in [Fmt::I16, Fmt::I24, Fmt::I32, Fmt::F32] {
            let mut raw = vec![0u8; src.len() * fmt.bytes()];
            let mut back = Vec::new();
            unsafe {
                write_samples(fmt, &src, raw.as_mut_ptr());
                read_samples(fmt, raw.as_ptr(), src.len(), &mut back);
            }
            for (a, b) in src.iter().zip(&back) {
                assert!((a - b).abs() < 1e-4, "{fmt:?}: {a} -> {b}");
            }
        }
    }
}
