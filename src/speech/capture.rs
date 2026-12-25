//! The caller owns the recording thread. Nothing opens an input device until
//! record() is called; recognition never runs in a WinMM callback.
use std::sync::atomic::AtomicBool;

pub(super) const RATE: usize = 16_000;

#[cfg(not(windows))]
pub(crate) fn record(
    _stop: &AtomicBool,
    _on_frame: impl FnMut(usize, f64),
    _on_chunk: impl FnMut(Vec<i16>) -> Result<(), String>,
) -> Result<(), String> {
    Err("当前平台暂不支持麦克风录音".into())
}

#[cfg(any(windows, test))]
mod segmentation {
    use super::RATE;
    pub(super) const FRAME: usize = RATE / 50; // 20 ms
    const LEAD: usize = FRAME * 12;
    const END_GAP: usize = FRAME * 32;
    const SHORT_GAP: usize = FRAME * 6;
    const LIMIT: usize = RATE * 18;
    const LOOKBACK: usize = RATE * 5;

    // Keep classification independent of splitting: tests can follow source
    // indices through every cut without opening a microphone or creating audio.
    #[derive(Default)]
    pub(super) struct Segments<T> {
        held: Vec<T>,
        voice_end: usize,
        pause: Option<usize>,
    }

    impl<T: Copy> Segments<T> {
        pub(super) fn push(&mut self, frame: &[T], voice: bool) -> Option<Vec<T>> {
            debug_assert!(!frame.is_empty() && frame.len() <= FRAME);
            self.held.extend_from_slice(frame);
            let len = self.held.len();
            if voice {
                self.voice_end = len;
            } else if self.voice_end == 0 {
                // Idle indefinitely with only a small rolling pre-roll.
                if len > LEAD {
                    self.held.drain(..len - LEAD);
                }
                return None;
            }
            let gap = len - self.voice_end;
            if gap >= SHORT_GAP {
                self.pause = Some(len - gap / 2);
            }
            let cut = if gap >= END_GAP {
                // Give the current phrase 400 ms of tail and reserve the
                // remaining 240 ms exclusively for the following onset.
                len - LEAD
            } else if len >= LIMIT {
                self.pause
                    .filter(|&at| at >= LIMIT - LOOKBACK)
                    .unwrap_or(LIMIT)
            } else {
                return None;
            };
            let rest = self.held.split_off(cut);
            self.voice_end = self.voice_end.saturating_sub(cut);
            self.pause = None;
            Some(std::mem::replace(&mut self.held, rest))
        }

        pub(super) fn finish(self) -> Option<Vec<T>> {
            (self.voice_end != 0).then_some(self.held)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        // Tokens are monotonically increasing source positions, not PCM.
        fn feed(s: &mut Segments<usize>, pos: &mut usize, voice: bool) -> Option<Vec<usize>> {
            let block: [usize; FRAME] = std::array::from_fn(|i| *pos + i);
            *pos += FRAME;
            s.push(&block, voice)
        }

        #[test]
        fn idle_is_bounded_and_stop_keeps_a_short_digit_and_partial_frame() {
            let mut s = Segments::default();
            let mut pos = 0;
            for _ in 0..5_000 {
                assert!(feed(&mut s, &mut pos, false).is_none());
                assert!(s.held.len() <= LEAD);
            }
            let start = pos - LEAD;
            assert!(feed(&mut s, &mut pos, true).is_none());
            assert!(s.push(&[pos, pos + 1], true).is_none());
            assert!(s.finish().unwrap().into_iter().eq(start..pos + 2));
        }

        #[test]
        fn one_thousand_short_entries_have_disjoint_head_and_tail_padding() {
            let mut s = Segments::default();
            let mut pos = 0;
            let mut expected = 0;
            for _ in 0..1_000 {
                for _ in 0..3 {
                    assert!(feed(&mut s, &mut pos, true).is_none());
                }
                for _ in 0..END_GAP / FRAME - 1 {
                    assert!(feed(&mut s, &mut pos, false).is_none());
                }
                let entry = feed(&mut s, &mut pos, false).unwrap();
                assert!(entry.into_iter().eq(expected..pos - LEAD));
                expected = pos - LEAD;
            }
            assert!(s.finish().is_none());
        }

        #[test]
        fn recent_pause_then_forced_cuts_preserve_the_entire_sequence() {
            let mut s = Segments::default();
            let mut pos = 0;
            let mut expected = 0;
            let mut ends = Vec::new();
            while pos < LIMIT * 4 {
                let pause = (RATE * 14..RATE * 14 + SHORT_GAP).contains(&pos)
                    || (RATE * 16..RATE * 16 + SHORT_GAP).contains(&pos);
                if let Some(entry) = feed(&mut s, &mut pos, !pause) {
                    assert!(!entry.is_empty() && entry.len() <= LIMIT);
                    let end = expected + entry.len();
                    assert!(entry.into_iter().eq(expected..end));
                    expected = end;
                    ends.push(end);
                }
                assert!(s.held.len() < LIMIT);
            }
            assert_eq!(ends[0], RATE * 16 + SHORT_GAP / 2);
            assert!(ends.windows(2).all(|w| w[1] - w[0] == LIMIT));
            assert!(s.finish().unwrap().into_iter().eq(expected..pos));
        }
    }
}

#[cfg(windows)]
pub(crate) fn record(
    stop: &AtomicBool,
    mut on_frame: impl FnMut(usize, f64),
    mut on_chunk: impl FnMut(Vec<i16>) -> Result<(), String>,
) -> Result<(), String> {
    use segmentation::{FRAME, Segments};
    use std::sync::atomic::Ordering;

    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut segments = Segments::default();
    let mut noise = 40.0_f64;
    let mut accept = |samples: &[i16]| -> Result<(), String> {
        for frame in samples.chunks(FRAME) {
            // AC energy ignores a steady DC bias. Only quiet frames update the
            // noise floor; no minimum utterance length discards short numbers.
            let mut sum = 0.;
            let mut squared = 0.;
            for &sample in frame {
                let x = f64::from(sample);
                sum += x;
                squared += x * x;
            }
            let n = frame.len() as f64;
            let rms = (squared / n - (sum / n).powi(2)).max(0.).sqrt();
            // Report only the existing scalar measurement, before segmentation
            // can discard silence or retain the pre-roll for a later phrase.
            on_frame(frame.len(), rms);
            let voice = rms > (noise * 2.7).clamp(100., 700.);
            if !voice {
                noise += (rms - noise) * 0.05;
            }
            if let Some(chunk) = segments.push(frame, voice) {
                on_chunk(chunk)?;
            }
        }
        Ok(())
    };
    let mut mic = winmm::Input::open()?;
    let mut samples = Vec::with_capacity(FRAME);
    while !stop.load(Ordering::Acquire) {
        samples.clear();
        mic.read(&mut samples)?;
        accept(&samples)?;
    }
    // Free the device before handing off even the final, incomplete frame.
    samples.clear();
    mic.drain(&mut samples)?;
    accept(&samples)?;
    if let Some(chunk) = segments.finish() {
        on_chunk(chunk)?;
    }
    Ok(())
}

#[cfg(windows)]
mod winmm {
    use super::{RATE, segmentation::FRAME};
    use std::{
        cell::UnsafeCell,
        ptr::{null, null_mut},
        sync::atomic::{AtomicBool, Ordering},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_FAILED},
        Media::{Audio::*, MM_WIM_DATA},
        System::Threading::{CreateEventW, SetEvent, WaitForSingleObject},
    };

    const HEADER: u32 = size_of::<WAVEHDR>() as u32;
    const SLOTS: usize = 64;

    fn check(code: u32, action: &str) -> Result<(), String> {
        if code == 0 {
            return Ok(());
        }
        let mut msg = [0_u16; 256];
        unsafe { waveInGetErrorTextW(code, msg.as_mut_ptr(), msg.len() as u32) };
        let n = msg.iter().position(|&c| c == 0).unwrap_or(msg.len());
        Err(format!(
            "麦克风{action}失败（{code}）：{}。请检查默认输入设备、录音权限及设备占用。",
            String::from_utf16_lossy(&msg[..n])
        ))
    }

    // The driver's only work on return is publishing the completed slot and
    // waking the owner. No allocation, application callback or waveIn call.
    unsafe extern "system" fn returned(
        _: HWAVEIN,
        message: u32,
        event: usize,
        header: usize,
        _: usize,
    ) {
        if message == MM_WIM_DATA {
            // SAFETY: only our prepared headers reach this callback. The
            // ready flags and event outlive all outstanding input buffers.
            unsafe {
                let ready = (*(header as *const WAVEHDR)).dwUser as *const AtomicBool;
                (*ready).store(true, Ordering::Release);
                SetEvent(event as HANDLE);
            }
        }
    }

    #[repr(C, align(8))]
    struct Slot {
        header: UnsafeCell<WAVEHDR>,
        samples: UnsafeCell<[i16; FRAME]>,
        ready: AtomicBool,
    }

    pub(super) struct Input {
        wave: HWAVEIN,
        event: HANDLE,
        slots: Vec<Slot>,
        next: usize,
        last: Instant,
    }

    impl Input {
        pub(super) fn open() -> Result<Self, String> {
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: (RATE * 2) as u32,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            // Allocate once before publishing any pointers. Moving Input never
            // moves the backing array, which remains fixed until waveInClose.
            let slots = (0..SLOTS)
                .map(|_| Slot {
                    header: UnsafeCell::new(WAVEHDR::default()),
                    samples: UnsafeCell::new([0; FRAME]),
                    ready: AtomicBool::new(false),
                })
                .collect();
            let event = unsafe { CreateEventW(null(), 0, 0, null()) };
            if event.is_null() {
                return Err(format!(
                    "无法创建麦克风通知：{}",
                    std::io::Error::last_os_error()
                ));
            }
            let mut input = Self {
                event,
                wave: null_mut(),
                slots,
                next: 0,
                last: Instant::now(),
            };
            let mut wave = null_mut();
            // SAFETY: WinMM only writes to queued headers and PCM inside
            // UnsafeCell. The owner reads them after return or a full reset.
            unsafe {
                check(
                    waveInOpen(
                        &mut wave,
                        WAVE_MAPPER,
                        &format,
                        returned as *const () as usize,
                        event as usize,
                        CALLBACK_FUNCTION,
                    ),
                    "打开",
                )?;
                input.wave = wave;
                for slot in &input.slots {
                    let h = slot.header.get();
                    (*h).lpData = slot.samples.get().cast();
                    (*h).dwBufferLength = (FRAME * 2) as u32;
                    (*h).dwUser = (&raw const slot.ready) as usize;
                    check(waveInPrepareHeader(wave, h, HEADER), "初始化缓冲区")?;
                    check(waveInAddBuffer(wave, h, HEADER), "提交缓冲区")?;
                }
                check(waveInStart(wave), "开始录音")?;
            }
            input.last = Instant::now();
            Ok(input)
        }

        pub(super) fn read(&mut self, samples: &mut Vec<i16>) -> Result<(), String> {
            let slot = &self.slots[self.next];
            // Multiple completions may coalesce into one event. Always inspect
            // the next slot first and consume the ring in recording order.
            if !slot.ready.load(Ordering::Acquire) {
                if unsafe { WaitForSingleObject(self.event, 40) } == WAIT_FAILED {
                    return Err(format!(
                        "麦克风通知失败：{}",
                        std::io::Error::last_os_error()
                    ));
                }
                if !slot.ready.load(Ordering::Acquire) {
                    if self.last.elapsed() > Duration::from_secs(4) {
                        return Err("麦克风没有返回数据，请检查设备连接和录音权限".into());
                    }
                    return Ok(());
                }
            }
            // SAFETY: this slot has been returned and is not requeued until
            // its recorded prefix has been copied to application memory.
            unsafe {
                copy_recorded(slot, samples)?;
                if samples.is_empty() {
                    return Err("麦克风输入中断，请检查设备连接".into());
                }
                (*slot.header.get()).dwBytesRecorded = 0;
                slot.ready.store(false, Ordering::Relaxed);
                check(
                    waveInAddBuffer(self.wave, slot.header.get(), HEADER),
                    "续录",
                )?;
            }
            self.next = (self.next + 1) % SLOTS;
            self.last = Instant::now();
            Ok(())
        }

        pub(super) fn drain(self, samples: &mut Vec<i16>) -> Result<(), String> {
            // SAFETY: Stop returns the partially filled buffer. Reset returns
            // the rest, including any pending completions not yet consumed.
            unsafe {
                check(waveInStop(self.wave), "停止录音")?;
                check(waveInReset(self.wave), "取回录音")?;
                for i in 0..SLOTS {
                    copy_recorded(&self.slots[(self.next + i) % SLOTS], samples)?;
                }
            }
            Ok(())
        }
    }

    // SAFETY: caller has verified that this slot no longer belongs to WinMM.
    unsafe fn copy_recorded(slot: &Slot, out: &mut Vec<i16>) -> Result<(), String> {
        let bytes = unsafe { (*slot.header.get()).dwBytesRecorded as usize };
        if bytes > FRAME * 2 || !bytes.is_multiple_of(2) {
            return Err("麦克风返回的录音长度异常".into());
        }
        let data = unsafe { &*slot.samples.get() };
        out.extend_from_slice(&data[..bytes / 2]);
        Ok(())
    }

    impl Drop for Input {
        fn drop(&mut self) {
            // Also runs after a partial open, device error, or rejected chunk.
            unsafe {
                if !self.wave.is_null() {
                    waveInReset(self.wave);
                    for slot in &self.slots {
                        waveInUnprepareHeader(self.wave, slot.header.get(), HEADER);
                    }
                    if waveInClose(self.wave) != 0 {
                        // A faulty driver may still own pointers into this
                        // pool. Never free memory or reuse its event handle.
                        std::mem::forget(std::mem::take(&mut self.slots));
                        return;
                    }
                }
                CloseHandle(self.event);
            }
        }
    }
}
