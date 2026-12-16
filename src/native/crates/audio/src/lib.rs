//! Physical WASAPI audio engine for CleanChannel Lite mode.
//!
//! The MVP renders test tones and an opt-in microphone preview through
//! physical output devices. It does not capture arbitrary application audio
//! or expose virtual endpoints; those require a separate virtual-driver
//! layer.

mod dsp;

use anyhow::{anyhow, Context};
use arc_swap::ArcSwap;
use cleanchannel_core::{Core, EqSettings, Snapshot, StateObserver};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, StreamConfig};
use dsp::{mix_sample, Bus};
use parking_lot::Mutex;
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Fixed logical channel ids mapped to DSP slots.
pub const CHANNEL_IDS: [&str; 4] = ["sound", "chat", "game", "mic"];
const TONE_FREQUENCIES: [f32; 4] = [220.0, 330.0, 440.0, 0.0];
const MIC_SLOT: usize = 3;
const MONITOR_INTERVAL: Duration = Duration::from_millis(100);
const REBUILD_RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// A physical endpoint visible through the CPAL/WASAPI host.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// `output` or `input`.
    pub direction: String,
}

/// Enumerate physical render and capture endpoints without starting audio.
pub fn enumerate_devices() -> anyhow::Result<Vec<AudioDevice>> {
    let host = cpal::default_host();
    let default_output = host
        .default_output_device()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    let default_input = host
        .default_input_device()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    let mut devices = Vec::new();

    for device in host.output_devices().context("enumerate output devices")? {
        if let (Ok(id), Ok(description)) = (device.id(), device.description()) {
            let id = id.to_string();
            devices.push(AudioDevice {
                is_default: default_output.as_deref() == Some(id.as_str()),
                id,
                name: description.name().to_owned(),
                direction: "output".into(),
            });
        }
    }
    for device in host.input_devices().context("enumerate input devices")? {
        if let (Ok(id), Ok(description)) = (device.id(), device.description()) {
            let id = id.to_string();
            devices.push(AudioDevice {
                is_default: default_input.as_deref() == Some(id.as_str()),
                id,
                name: description.name().to_owned(),
                direction: "input".into(),
            });
        }
    }
    Ok(devices)
}

fn routing_key(snapshot: &Snapshot) -> String {
    let mut key = format!("mic_preview={};", snapshot.settings.preview_mic);
    for id in CHANNEL_IDS {
        if let Some(channel) = snapshot.settings.channels.get(id) {
            key.push_str(id);
            key.push('=');
            key.push_str(channel.output.as_deref().unwrap_or(""));
            key.push(';');
        }
    }
    key
}

fn channel_slot(id: &str) -> Option<usize> {
    CHANNEL_IDS.iter().position(|candidate| *candidate == id)
}

struct Streams {
    _outputs: Vec<cpal::Stream>,
    _capture: Option<cpal::Stream>,
}

struct Shared {
    snapshot: ArcSwap<Snapshot>,
    routing: Mutex<String>,
    dirty: AtomicBool,
    stop: AtomicBool,
    streams: Mutex<Option<Streams>>,
}

struct ParameterObserver {
    shared: Arc<Shared>,
}

impl StateObserver for ParameterObserver {
    fn state_changed(&self, core: &Core) {
        let snapshot = core.snapshot();
        let key = routing_key(&snapshot);
        let route_changed = {
            let mut routing = self.shared.routing.lock();
            if *routing != key {
                *routing = key;
                true
            } else {
                false
            }
        };
        self.shared.snapshot.store(Arc::new(snapshot));
        if route_changed {
            self.shared.dirty.store(true, Ordering::Release);
        }
    }
}

/// Physical audio engine sharing validated state with the control plane.
pub struct AudioEngine {
    core: Core,
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
    /// Loopback listener used only as an exclusive cross-process audio-host
    /// ownership token for the MVP.
    instance_lock: Mutex<Option<TcpListener>>,
}

impl AudioEngine {
    pub fn new(core: Core) -> Arc<Self> {
        let snapshot = core.snapshot();
        let shared = Arc::new(Shared {
            routing: Mutex::new(routing_key(&snapshot)),
            snapshot: ArcSwap::from_pointee(snapshot),
            dirty: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            streams: Mutex::new(None),
        });
        core.subscribe(Arc::new(ParameterObserver {
            shared: shared.clone(),
        }));
        Arc::new(Self {
            core,
            shared,
            worker: Mutex::new(None),
            instance_lock: Mutex::new(None),
        })
    }

    pub fn devices(&self) -> anyhow::Result<Vec<AudioDevice>> {
        enumerate_devices()
    }

    pub fn is_running(&self) -> bool {
        self.worker.lock().is_some()
    }

    /// Open physical streams and start monitoring for routing/device changes.
    pub fn start(self: &Arc<Self>) -> anyhow::Result<()> {
        if self.worker.lock().is_some() {
            return Ok(());
        }
        let lock = TcpListener::bind((Ipv4Addr::LOCALHOST, 47832)).context(
            "another CleanChannel audio host is already running; close it before starting audio here",
        )?;
        *self.instance_lock.lock() = Some(lock);
        self.shared.stop.store(false, Ordering::Release);
        self.shared.snapshot.store(Arc::new(self.core.snapshot()));
        if let Err(error) = rebuild_streams(&self.core, &self.shared) {
            self.instance_lock.lock().take();
            return Err(error);
        }

        let shared = self.shared.clone();
        let core = self.core.clone();
        let handle = thread::Builder::new()
            .name("cleanchannel-audio-device-watch".into())
            .spawn(move || {
                let mut last_failure: Option<Instant> = None;
                let mut reload_error_logged = false;
                while !shared.stop.load(Ordering::Acquire) {
                    match core.reload_if_changed() {
                        Ok(_) => reload_error_logged = false,
                        Err(error) => {
                            if !reload_error_logged {
                                tracing::warn!(%error, "could not reload settings file");
                                reload_error_logged = true;
                            }
                        }
                    }
                    let due_for_retry =
                        last_failure.is_some_and(|at| at.elapsed() >= REBUILD_RETRY_INTERVAL);
                    if shared.dirty.swap(false, Ordering::AcqRel) || due_for_retry {
                        match rebuild_streams(&core, &shared) {
                            Ok(()) => last_failure = None,
                            Err(error) => {
                                core.set_audio_state(
                                    false,
                                    format!("Audio output unavailable: {error}"),
                                );
                                last_failure = Some(Instant::now());
                            }
                        }
                    }
                    thread::park_timeout(MONITOR_INTERVAL);
                }
                shared.streams.lock().take();
            })
            .context("could not start audio device monitor")?;
        *self.worker.lock() = Some(handle);
        Ok(())
    }

    /// Stop streams and the monitor thread.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.lock().take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
        self.shared.streams.lock().take();
        self.instance_lock.lock().take();
        self.core
            .set_audio_state(false, "Audio engine stopped".into());
    }

    /// Enable an audible test oscillator on one channel, starting the engine
    /// if needed. The tone is processed by that channel's gain, mute, and EQ.
    pub fn play_test_tone(self: &Arc<Self>, channel_id: &str) -> anyhow::Result<()> {
        channel_slot(channel_id)
            .filter(|slot| *slot != MIC_SLOT)
            .ok_or_else(|| anyhow!("test tone supports sound, chat, or game channels"))?;
        if !self
            .core
            .snapshot()
            .settings
            .channels
            .contains_key(channel_id)
        {
            return Err(anyhow!("unknown channel: {channel_id}"));
        }
        if !self.is_running() {
            self.start()?;
        }
        self.core.set_test_channel(Some(channel_id.to_owned()))?;
        Ok(())
    }

    /// Disable the test oscillator without stopping physical streams.
    pub fn stop_test_tone(&self) -> anyhow::Result<()> {
        self.core.set_test_channel(None)?;
        Ok(())
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.lock().take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
        self.shared.streams.lock().take();
        self.instance_lock.lock().take();
    }
}

fn rebuild_streams(core: &Core, shared: &Arc<Shared>) -> anyhow::Result<()> {
    // Release existing streams before reopening physical devices.
    shared.streams.lock().take();

    let host = cpal::default_host();
    let default_device = host
        .default_output_device()
        .ok_or_else(|| anyhow!("no default physical output device"))?;
    let default_id = default_device
        .id()
        .context("default output has no stable id")?
        .to_string();

    let mut available: Vec<(String, cpal::Device)> = Vec::new();
    for device in host.output_devices().context("enumerate output devices")? {
        if let Ok(id) = device.id() {
            available.push((id.to_string(), device));
        }
    }

    let snapshot = shared.snapshot.load_full();
    // Stable ordering by output device id; mask bits select channel slots.
    let mut groups: BTreeMap<String, (u8, cpal::Device)> = BTreeMap::new();
    for (slot, id) in CHANNEL_IDS.iter().enumerate() {
        if slot == MIC_SLOT && !snapshot.settings.preview_mic {
            continue;
        }
        let Some(channel) = snapshot.settings.channels.get(*id) else {
            continue;
        };
        let requested = channel.output.clone();
        let target_id = requested.clone().unwrap_or_else(|| default_id.clone());
        let device = available
            .iter()
            .find(|(candidate, _)| *candidate == target_id)
            .map(|(_, device)| device.clone())
            .or_else(|| (target_id == default_id).then(|| default_device.clone()))
            .ok_or_else(|| anyhow!("configured output device is unavailable: {target_id}"))?;
        groups
            .entry(target_id)
            .and_modify(|(mask, _)| *mask |= 1 << slot)
            .or_insert((1 << slot, device));
    }
    if groups.is_empty() {
        return Err(anyhow!("no enabled channels route to a physical output"));
    }

    // Build an opt-in microphone preview only when the default input format
    // matches the output device that carries the mic channel.
    let mic_group_id = groups
        .iter()
        .find(|(_, (mask, _))| mask & (1 << MIC_SLOT) != 0)
        .map(|(id, _)| id.clone());
    let mut capture: Option<cpal::Stream> = None;
    let mut mic_consumer: Option<HeapCons<f32>> = None;
    let mut preview_note = String::new();
    if snapshot.settings.preview_mic {
        match mic_group_id.as_deref() {
            Some(id) => {
                if let Some(device) = groups.get(id).map(|(_, device)| device) {
                    match build_capture(device) {
                        Ok(Some((stream, consumer))) => {
                            capture = Some(stream);
                            mic_consumer = Some(consumer);
                            preview_note = " · mic preview active".into();
                        }
                        Ok(None) => {
                            preview_note =
                                " · mic preview unavailable (default input/output formats differ or input is unsupported)".into();
                        }
                        Err(error) => {
                            preview_note = format!(" · mic preview unavailable: {error}");
                        }
                    }
                }
            }
            None => preview_note = " · mic preview unavailable (no output route)".into(),
        }
    }

    let mut outputs = Vec::new();
    for (device_id, (mask, device)) in &groups {
        let has_mic = mask & (1 << MIC_SLOT) != 0;
        let consumer = if has_mic { mic_consumer.take() } else { None };
        let stream = build_output(device, shared.clone(), *mask, consumer, device_id)
            .with_context(|| format!("open output stream on {device_id}"))?;
        stream
            .play()
            .with_context(|| format!("start output stream on {device_id}"))?;
        outputs.push(stream);
    }

    *shared.streams.lock() = Some(Streams {
        _outputs: outputs,
        _capture: capture,
    });

    let mut status = format!(
        "Physical WASAPI output active on {} device{}",
        groups.len(),
        if groups.len() == 1 { "" } else { "s" }
    );
    status.push_str(&preview_note);
    if let Some(channel) = snapshot.settings.test_channel.as_deref() {
        status.push_str(&format!(" · test tone: {channel}"));
    }
    core.set_audio_state(true, status);
    Ok(())
}

struct OutputProcessor {
    sample_rate: f32,
    buses: [Bus; 4],
    mic: Option<HeapCons<f32>>,
}

impl OutputProcessor {
    fn new(sample_rate: f32, mic: Option<HeapCons<f32>>) -> Self {
        let flat = EqSettings::default();
        Self {
            sample_rate,
            buses: [
                Bus::new(sample_rate, &flat, 0.0, true, TONE_FREQUENCIES[0]),
                Bus::new(sample_rate, &flat, 0.0, true, TONE_FREQUENCIES[1]),
                Bus::new(sample_rate, &flat, 0.0, true, TONE_FREQUENCIES[2]),
                Bus::new(sample_rate, &flat, 0.0, true, TONE_FREQUENCIES[3]),
            ],
            mic,
        }
    }

    fn prepare(&mut self, snapshot: &Snapshot, mask: u8) {
        for (slot, id) in CHANNEL_IDS.iter().enumerate() {
            if mask & (1 << slot) == 0 {
                continue;
            }
            match snapshot.settings.channels.get(*id) {
                Some(channel) => {
                    self.buses[slot].update(&channel.eq, channel.volume, channel.muted)
                }
                None => {
                    let flat = EqSettings::default();
                    self.buses[slot].update(&flat, 0.0, true)
                }
            }
        }
    }

    #[inline]
    fn next_frame(&mut self, mask: u8, tones: &[bool; 4]) -> f32 {
        let external_mic = if mask & (1 << MIC_SLOT) != 0 {
            self.mic
                .as_mut()
                .and_then(|consumer| consumer.try_pop())
                .unwrap_or(0.0)
        } else {
            0.0
        };
        mix_sample(&mut self.buses, self.sample_rate, mask, tones, external_mic)
    }
}

fn build_output(
    device: &cpal::Device,
    shared: Arc<Shared>,
    mask: u8,
    mic: Option<HeapCons<f32>>,
    label: &str,
) -> anyhow::Result<cpal::Stream> {
    let supported = device
        .default_output_config()
        .context("read default output format")?;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.config();
    let sample_rate = config.sample_rate as f32;
    let channels = (config.channels as usize).max(1);
    let error_label = label.to_owned();
    let error_callback = move |error| {
        tracing::warn!(device = %error_label, %error, "physical output stream error");
    };

    macro_rules! build {
        ($sample:ty) => {{
            let mut processor = OutputProcessor::new(sample_rate, mic);
            let shared = shared.clone();
            device
                .build_output_stream::<$sample, _, _>(
                    config.clone(),
                    move |data: &mut [$sample], _| {
                        let snapshot = shared.snapshot.load();
                        let silent = snapshot.runtime.full_mute || snapshot.runtime.full_off;
                        let mut tones = [false; 4];
                        if !silent {
                            if let Some(slot) = snapshot
                                .settings
                                .test_channel
                                .as_deref()
                                .and_then(channel_slot)
                            {
                                if mask & (1 << slot) != 0 && slot != MIC_SLOT {
                                    tones[slot] = true;
                                }
                            }
                            processor.prepare(&snapshot, mask);
                        }
                        for frame in data.chunks_mut(channels) {
                            let sample = if silent {
                                0.0
                            } else {
                                processor.next_frame(mask, &tones)
                            };
                            let converted = <$sample as Sample>::from_sample(sample);
                            for output in frame.iter_mut() {
                                *output = converted;
                            }
                        }
                    },
                    error_callback,
                    None,
                )
                .context("build physical output stream")
        }};
    }

    match sample_format {
        SampleFormat::F32 => build!(f32),
        SampleFormat::I16 => build!(i16),
        SampleFormat::U16 => build!(u16),
        SampleFormat::I32 => build!(i32),
        SampleFormat::U32 => build!(u32),
        SampleFormat::F64 => build!(f64),
        other => Err(anyhow!("unsupported output sample format: {other:?}")),
    }
}

fn build_capture(
    output_device: &cpal::Device,
) -> anyhow::Result<Option<(cpal::Stream, HeapCons<f32>)>> {
    let host = cpal::default_host();
    let Some(input) = host.default_input_device() else {
        return Ok(None);
    };
    let input_supported = input
        .default_input_config()
        .context("read default input format")?;
    if input_supported.sample_format() != SampleFormat::F32 {
        return Ok(None);
    }
    let output_rate = output_device
        .default_output_config()
        .context("read output format for mic preview")?
        .sample_rate();
    if input_supported.sample_rate() != output_rate {
        return Ok(None);
    }
    let config: StreamConfig = input_supported.config();
    let channels = (config.channels as usize).max(1);
    let ring = HeapRb::<f32>::new(output_rate as usize);
    let (mut producer, consumer): (HeapProd<f32>, HeapCons<f32>) = ring.split();
    let stream = input
        .build_input_stream::<f32, _, _>(
            config,
            move |data: &[f32], _| {
                for frame in data.chunks(channels) {
                    if let Some(sample) = frame.first() {
                        let _ = producer.try_push(*sample);
                    }
                }
            },
            |error| tracing::warn!(%error, "physical microphone capture error"),
            None,
        )
        .context("build microphone capture stream")?;
    stream.play().context("start microphone capture stream")?;
    Ok(Some((stream, consumer)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cleanchannel_core::Settings;

    #[test]
    fn routing_key_changes_with_output_and_preview() {
        let mut settings = Settings::default();
        let snapshot = Snapshot {
            settings: settings.clone(),
            runtime: Default::default(),
        };
        let initial = routing_key(&snapshot);
        settings.channels.get_mut("game").unwrap().output = Some("device-1".into());
        let changed = Snapshot {
            settings: settings.clone(),
            runtime: Default::default(),
        };
        assert_ne!(initial, routing_key(&changed));
        settings.preview_mic = true;
        let preview = Snapshot {
            settings,
            runtime: Default::default(),
        };
        assert_ne!(routing_key(&changed), routing_key(&preview));
    }

    #[test]
    fn channel_slots_are_stable() {
        assert_eq!(channel_slot("sound"), Some(0));
        assert_eq!(channel_slot("mic"), Some(3));
        assert_eq!(channel_slot("unknown"), None);
    }
}
