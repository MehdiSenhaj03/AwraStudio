//! Windows: what each sound device allows, shared and exclusive
//! (`cargo run -p studio-engine --example wasapi_probe --release`).

#[cfg(not(windows))]
fn main() {
    println!("Windows only");
}

#[cfg(windows)]
fn main() {
    use windows::core::PCWSTR;
    use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
    use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

    let ms = |hns: i64| hns as f64 / 10_000.0;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        let all = en.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE).unwrap();
        for i in 0..all.GetCount().unwrap() {
            let d = all.Item(i).unwrap();
            let store = d.OpenPropertyStore(STGM_READ).unwrap();
            let v = store.GetValue(&DEVPKEY_Device_FriendlyName as *const _ as *const PROPERTYKEY).unwrap();
            let raw = &v.as_raw().Anonymous.Anonymous;
            let name = if raw.vt == VT_LPWSTR.0 {
                PCWSTR(*(&raw.Anonymous as *const _ as *const *const u16)).to_string().unwrap_or_default()
            } else {
                "?".into()
            };
            println!("\n== {name}");
            let c: IAudioClient = d.Activate(CLSCTX_ALL, None).unwrap();
            let (mut def, mut min) = (0i64, 0i64);
            c.GetDevicePeriod(Some(&mut def), Some(&mut min)).unwrap();
            let mix = c.GetMixFormat().unwrap();
            let m = std::ptr::read_unaligned(mix);
            println!(
                "  mix {} Hz, {} ch, {} bits | device period default {:.2} ms, exclusive min {:.2} ms",
                { m.nSamplesPerSec },
                { m.nChannels },
                { m.wBitsPerSample },
                ms(def),
                ms(min)
            );
            // shared: the engine's latency for this stream
            let c2: IAudioClient = d.Activate(CLSCTX_ALL, None).unwrap();
            if c2.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 0, 0, mix, None).is_ok() {
                println!(
                    "  shared: buffer {} frames, stream latency {:.2} ms",
                    c2.GetBufferSize().unwrap_or(0),
                    ms(c2.GetStreamLatency().unwrap_or(0))
                );
            }
            // exclusive: which formats, and the smallest period that opens
            for rate in [48000u32, 44100, 96000] {
                for (bits, valid, float) in [(32u16, 32u16, true), (32, 24, false), (24, 24, false), (16, 16, false)] {
                    for ch in [m.nChannels, 2, 1] {
                        let mut x: WAVEFORMATEXTENSIBLE = std::mem::zeroed();
                        x.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE as u16;
                        x.Format.nChannels = ch;
                        x.Format.nSamplesPerSec = rate;
                        x.Format.wBitsPerSample = bits;
                        x.Format.nBlockAlign = ch * bits / 8;
                        x.Format.nAvgBytesPerSec = rate * x.Format.nBlockAlign as u32;
                        x.Format.cbSize = 22;
                        x.Samples.wValidBitsPerSample = valid;
                        x.dwChannelMask = if ch == 1 { 4 } else { 3 };
                        x.SubFormat = if float { KSDATAFORMAT_SUBTYPE_IEEE_FLOAT } else { KSDATAFORMAT_SUBTYPE_PCM };
                        let f = &x as *const _ as *const WAVEFORMATEX;
                        if c.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, f, None) != windows::Win32::Foundation::S_OK {
                            continue;
                        }
                        // try the minimum period, then larger ones
                        let mut opened = None;
                        for period in [min, min * 2, 30_000, 50_000, def] {
                            let e: IAudioClient = d.Activate(CLSCTX_ALL, None).unwrap();
                            let mut p = period;
                            let mut r = e.Initialize(
                                AUDCLNT_SHAREMODE_EXCLUSIVE,
                                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                                p,
                                p,
                                f,
                                None,
                            );
                            if let Err(err) = &r {
                                if err.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
                                    let frames = e.GetBufferSize().unwrap_or(0);
                                    p = (10_000_000.0 * frames as f64 / rate as f64 + 0.5) as i64;
                                    let e2: IAudioClient = d.Activate(CLSCTX_ALL, None).unwrap();
                                    r = e2.Initialize(
                                        AUDCLNT_SHAREMODE_EXCLUSIVE,
                                        AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                                        p,
                                        p,
                                        f,
                                        None,
                                    );
                                    if r.is_ok() {
                                        opened = Some((p, e2.GetBufferSize().unwrap_or(0), e2.GetStreamLatency().unwrap_or(0)));
                                        break;
                                    }
                                }
                            }
                            if r.is_ok() {
                                opened = Some((p, e.GetBufferSize().unwrap_or(0), e.GetStreamLatency().unwrap_or(0)));
                                break;
                            }
                        }
                        match opened {
                            Some((p, frames, lat)) => println!(
                                "  exclusive OK {rate} Hz {ch} ch {}{valid}/{bits}: period {:.2} ms, buffer {frames} frames, stream latency {:.2} ms",
                                if float { "f" } else { "i" },
                                ms(p),
                                ms(lat)
                            ),
                            None => println!("  exclusive {rate} Hz {ch} ch {valid}/{bits}: format OK but no period opens"),
                        }
                    }
                }
            }
            CoTaskMemFree(Some(mix as *const _));
        }
    }
}
