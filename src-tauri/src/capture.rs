use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[cfg(windows)]
mod windows_capture {
    use super::InputDevice;
    use cpal::{
        traits::{DeviceTrait, HostTrait, StreamTrait},
        Device, SampleFormat, Stream,
    };
    use image::{imageops::FilterType, DynamicImage, ImageFormat};
    use nokhwa::{
        pixel_format::RgbFormat,
        utils::{CameraIndex, RequestedFormat, RequestedFormatType, Resolution},
        Camera,
    };
    use std::{
        io::Cursor,
        sync::mpsc::{self, Receiver, Sender, SyncSender},
        sync::{Arc, Mutex},
        thread,
    };
    use tauri::{AppHandle, Emitter};

    pub struct MicCapture {
        commands: Option<Sender<MicCommand>>,
    }

    enum MicCommand {
        Stop(SyncSender<Result<String, String>>),
        Discard(SyncSender<Result<(), String>>),
    }

    impl MicCapture {
        pub fn new() -> Self {
            Self { commands: None }
        }

        pub fn start(
            &mut self,
            app: AppHandle,
            device_id: String,
            sensitivity: u8,
            capture_silence: bool,
        ) -> Result<(), String> {
            if self.commands.is_some() {
                return Ok(());
            }
            let (command_tx, command_rx) = mpsc::channel();
            let (ready_tx, ready_rx) = mpsc::sync_channel(0);
            thread::Builder::new()
                .name("aethermate-microphone".into())
                .spawn(move || {
                    capture_worker(
                        app,
                        device_id,
                        sensitivity,
                        capture_silence,
                        command_rx,
                        ready_tx,
                    )
                })
                .map_err(|error| format!("Could not start microphone worker: {error}"))?;
            ready_rx
                .recv()
                .map_err(|error| format!("Microphone worker stopped during startup: {error}"))??;
            self.commands = Some(command_tx);
            Ok(())
        }

        pub fn stop(&mut self) -> Result<String, String> {
            let Some(commands) = self.commands.take() else {
                return Err("The microphone is not recording".into());
            };
            let (reply_tx, reply_rx) = mpsc::sync_channel(0);
            commands
                .send(MicCommand::Stop(reply_tx))
                .map_err(|error| format!("Could not stop microphone: {error}"))?;
            reply_rx
                .recv()
                .map_err(|error| format!("Microphone worker stopped unexpectedly: {error}"))?
        }

        pub fn discard(&mut self) -> Result<(), String> {
            let Some(commands) = self.commands.take() else {
                return Ok(());
            };
            let (reply_tx, reply_rx) = mpsc::sync_channel(0);
            commands
                .send(MicCommand::Discard(reply_tx))
                .map_err(|error| format!("Could not discard microphone capture: {error}"))?;
            reply_rx
                .recv()
                .map_err(|error| format!("Microphone worker stopped unexpectedly: {error}"))?
        }
    }

    pub fn list_input_devices() -> Result<Vec<InputDevice>, String> {
        let host = cpal::default_host();
        let default_name = host
            .default_input_device()
            .and_then(|device| device.name().ok());
        let mut devices = vec![InputDevice {
            id: "default".into(),
            name: "System Default".into(),
            is_default: true,
        }];
        for device in host
            .input_devices()
            .map_err(|error| format!("Could not enumerate microphones: {error}"))?
        {
            let Ok(name) = device.name() else {
                continue;
            };
            if devices.iter().any(|entry| entry.id == name) {
                continue;
            }
            devices.push(InputDevice {
                id: name.clone(),
                is_default: default_name.as_deref() == Some(name.as_str()),
                name,
            });
        }
        Ok(devices)
    }

    fn capture_worker(
        app: AppHandle,
        device_id: String,
        sensitivity: u8,
        capture_silence: bool,
        commands: Receiver<MicCommand>,
        ready: SyncSender<Result<(), String>>,
    ) {
        let host = cpal::default_host();
        let default_device = host.default_input_device();
        let threshold = 0.002 + f64::from(10_u8.saturating_sub(sensitivity)) * 0.0015;
        let selected_setup = if device_id == "default" {
            default_device
                .as_ref()
                .ok_or_else(|| "No default microphone was found".to_string())
                .and_then(|device| create_audio_stream(device, &app, threshold, capture_silence))
        } else {
            host.input_devices()
                .map_err(|error| format!("Could not enumerate microphones: {error}"))
                .and_then(|devices| {
                    devices
                        .into_iter()
                        .find(|device| device.name().ok().as_deref() == Some(device_id.as_str()))
                        .ok_or_else(|| format!("Selected microphone '{device_id}' is unavailable"))
                })
                .and_then(|device| create_audio_stream(&device, &app, threshold, capture_silence))
        };
        let setup = match selected_setup {
            Ok(result) => Ok(result),
            Err(selected_error) => {
                let selected_was_default = device_id == "default"
                    || default_device
                        .as_ref()
                        .and_then(|device| device.name().ok())
                        .as_deref()
                        == Some(device_id.as_str());
                if selected_was_default {
                    Err(format!(
                        "Could not open system default microphone: {selected_error}"
                    ))
                } else if let Some(default_device) = default_device.as_ref() {
                    match create_audio_stream(default_device, &app, threshold, capture_silence) {
                        Ok(result) => {
                            let _ = app.emit(
                                "mic-diagnostic",
                                format!("Selected microphone failed; using System Default instead. {selected_error}"),
                            );
                            Ok(result)
                        }
                        Err(default_error) => Err(format!(
                            "Could not open selected microphone ({selected_error}) or system default ({default_error})"
                        )),
                    }
                } else {
                    Err(format!(
                        "Could not open selected microphone ({selected_error}); no system default is available"
                    ))
                }
            }
        };
        let (stream, samples, sample_rate) = match setup {
            Ok(result) => result,
            Err(error) => {
                let _ = ready.send(Err(error));
                return;
            }
        };
        if ready.send(Ok(())).is_err() {
            drop(stream);
            return;
        }

        match commands.recv() {
            Ok(MicCommand::Stop(reply)) => {
                let result = stream.pause().map_err(|error| error.to_string());
                drop(stream);
                let result = result.and_then(|()| {
                    let data =
                        std::mem::take(&mut *samples.lock().map_err(|error| error.to_string())?);
                    if data.is_empty() {
                        return Err("No microphone audio was captured".into());
                    }
                    let mono_16khz = resample_mono_16khz(&data, sample_rate);
                    let wav = make_wav(&mono_16khz, 16_000, 1);
                    Ok(base64::Engine::encode(
                        &base64::engine::general_purpose::STANDARD,
                        wav,
                    ))
                });
                let _ = reply.send(result);
            }
            Ok(MicCommand::Discard(reply)) => {
                let result = stream.pause().map_err(|error| error.to_string());
                drop(stream);
                if let Ok(mut buffer) = samples.lock() {
                    buffer.fill(0);
                    buffer.clear();
                }
                let _ = reply.send(result);
            }
            Err(_) => drop(stream),
        }
    }

    fn stream_error(app: AppHandle) -> impl FnMut(cpal::StreamError) + Send + 'static {
        move |error| {
            let _ = app.emit("mic-error", error.to_string());
        }
    }

    fn create_audio_stream(
        device: &Device,
        app: &AppHandle,
        threshold: f64,
        capture_silence: bool,
    ) -> Result<(Stream, Arc<Mutex<Vec<i16>>>, u32), String> {
        let supported = device
            .default_input_config()
            .map_err(|error| format!("Could not query microphone format: {error}"))?;
        let config = supported.config();
        let sample_rate = config.sample_rate.0;
        let channels = config.channels;
        let max_samples = sample_rate as usize * 20;
        let samples = Arc::new(Mutex::new(Vec::new()));
        let speaking = Arc::new(Mutex::new(false));
        let stream = match supported.sample_format() {
            SampleFormat::F32 => make_stream::<f32>(
                device,
                &config,
                Arc::clone(&samples),
                Arc::clone(&speaking),
                max_samples,
                channels,
                threshold,
                capture_silence,
                app.clone(),
                stream_error(app.clone()),
            )?,
            SampleFormat::I16 => make_stream::<i16>(
                device,
                &config,
                Arc::clone(&samples),
                Arc::clone(&speaking),
                max_samples,
                channels,
                threshold,
                capture_silence,
                app.clone(),
                stream_error(app.clone()),
            )?,
            SampleFormat::U16 => make_stream::<u16>(
                device,
                &config,
                Arc::clone(&samples),
                speaking,
                max_samples,
                channels,
                threshold,
                capture_silence,
                app.clone(),
                stream_error(app.clone()),
            )?,
            format => return Err(format!("Unsupported microphone format: {format:?}")),
        };
        stream
            .play()
            .map_err(|error| format!("Could not start microphone stream: {error}"))?;
        Ok((stream, samples, sample_rate))
    }

    fn make_stream<T>(
        device: &Device,
        config: &cpal::StreamConfig,
        samples: Arc<Mutex<Vec<i16>>>,
        speaking: Arc<Mutex<bool>>,
        max_samples: usize,
        channels: u16,
        threshold: f64,
        capture_silence: bool,
        app: AppHandle,
        on_error: impl FnMut(cpal::StreamError) + Send + 'static,
    ) -> Result<Stream, String>
    where
        T: cpal::SizedSample + Copy + IntoSample,
    {
        device
            .build_input_stream(
                config,
                move |input: &[T], _| {
                    let channel_count = usize::from(channels.max(1));
                    let mono: Vec<i16> = input
                        .chunks_exact(channel_count)
                        .map(|frame| {
                            let sum: i32 =
                                frame.iter().map(|sample| i32::from(sample.to_i16())).sum();
                            (sum / channel_count as i32) as i16
                        })
                        .collect();
                    let rms = if mono.is_empty() {
                        0.0
                    } else {
                        (mono
                            .iter()
                            .map(|value| (*value as f64).powi(2))
                            .sum::<f64>()
                            / mono.len() as f64)
                            .sqrt()
                            / i16::MAX as f64
                    };
                    let active = rms > threshold;
                    if let Ok(mut flag) = speaking.lock() {
                        if *flag != active {
                            *flag = active;
                            let _ = app.emit("mic-vad", active);
                        }
                    }
                    if capture_silence || active {
                        if let Ok(mut buffer) = samples.lock() {
                            let remaining = max_samples.saturating_sub(buffer.len());
                            buffer.extend(mono.into_iter().take(remaining));
                        }
                    }
                },
                on_error,
                None,
            )
            .map_err(|error| error.to_string())
    }

    trait IntoSample {
        fn to_i16(self) -> i16;
    }
    impl IntoSample for f32 {
        fn to_i16(self) -> i16 {
            (self.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
        }
    }
    impl IntoSample for i16 {
        fn to_i16(self) -> i16 {
            self
        }
    }
    impl IntoSample for u16 {
        fn to_i16(self) -> i16 {
            (self as i32 - 32768) as i16
        }
    }

    fn resample_mono_16khz(samples: &[i16], source_rate: u32) -> Vec<i16> {
        const TARGET_RATE: u32 = 16_000;
        if samples.is_empty() || source_rate == 0 {
            return Vec::new();
        }
        if source_rate == TARGET_RATE {
            return samples.to_vec();
        }
        let output_len =
            (samples.len() as u64 * u64::from(TARGET_RATE) / u64::from(source_rate)) as usize;
        (0..output_len)
            .map(|index| {
                let source_position =
                    index as f64 * f64::from(source_rate) / f64::from(TARGET_RATE);
                let first = source_position.floor() as usize;
                let fraction = (source_position - first as f64) as f32;
                let left = f32::from(samples[first.min(samples.len() - 1)]);
                let right = f32::from(samples[(first + 1).min(samples.len() - 1)]);
                (left + (right - left) * fraction)
                    .round()
                    .clamp(i16::MIN as f32, i16::MAX as f32) as i16
            })
            .collect()
    }

    fn make_wav(samples: &[i16], sample_rate: u32, channels: u16) -> Vec<u8> {
        debug_assert_eq!(channels, 1);
        debug_assert_eq!(sample_rate, 16_000);
        let mut wav = Vec::with_capacity(44 + samples.len() * 2);
        let data_len = (samples.len() * 2) as u32;
        let channels = channels.max(1);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
        wav.extend_from_slice(&(channels * 2).to_le_bytes());
        wav.extend_from_slice(&16_u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        wav
    }

    pub fn capture_camera_jpeg() -> Result<Vec<u8>, String> {
        let mut camera = Camera::new(
            CameraIndex::Index(0),
            RequestedFormat::new::<RgbFormat>(RequestedFormatType::HighestResolution(
                Resolution::new(320, 240),
            )),
        )
        .map_err(|error| format!("Could not open camera: {error}"))?;
        camera
            .open_stream()
            .map_err(|error| format!("Could not start camera: {error}"))?;
        let frame = camera
            .frame()
            .map_err(|error| format!("Could not capture camera frame: {error}"))?;
        let decoded = frame
            .decode_image::<RgbFormat>()
            .map_err(|error| format!("Could not decode camera frame: {error}"))?;
        let rgb = image::RgbImage::from_raw(decoded.width(), decoded.height(), decoded.into_raw())
            .ok_or("Camera returned an invalid image buffer")?;
        let small = DynamicImage::ImageRgb8(rgb).resize_exact(320, 240, FilterType::Triangle);
        encode_jpeg(small)
    }

    pub fn capture_screen_jpeg() -> Result<Vec<u8>, String> {
        let monitor = xcap::Monitor::all()
            .map_err(|error| format!("Could not enumerate displays: {error}"))?
            .into_iter()
            .next()
            .ok_or("No display was found")?;
        let frame = monitor
            .capture_image()
            .map_err(|error| format!("Could not capture display: {error}"))?;
        let small = DynamicImage::ImageRgba8(frame).resize(960, 540, FilterType::Triangle);
        encode_jpeg(small)
    }

    fn encode_jpeg(image: DynamicImage) -> Result<Vec<u8>, String> {
        let mut bytes = Cursor::new(Vec::new());
        image
            .write_to(&mut bytes, ImageFormat::Jpeg)
            .map_err(|error| error.to_string())?;
        Ok(bytes.into_inner())
    }

    #[cfg(test)]
    mod tests {
        use super::{make_wav, resample_mono_16khz};

        #[test]
        fn resamples_and_keeps_quiet_samples_in_a_mono_16khz_wav() {
            let source = vec![0_i16, 1, 2, 3, 4, 5, 6, 7];
            let output = resample_mono_16khz(&source, 8_000);
            assert_eq!(output.len(), 16);
            assert_eq!(output[0], 0);
            assert_eq!(output[1], 1);
            let wav = make_wav(&output, 16_000, 1);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1);
            assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
            assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16);
            assert_eq!(&wav[36..40], b"data");
        }
    }
}

#[cfg(not(windows))]
mod windows_capture {
    use tauri::AppHandle;
    pub struct MicCapture;
    impl MicCapture {
        pub fn new() -> Self {
            Self
        }
        pub fn start(
            &mut self,
            _app: AppHandle,
            _device_id: String,
            _sensitivity: u8,
            _capture_silence: bool,
        ) -> Result<(), String> {
            Err("Audio capture is supported on Windows only".into())
        }
        pub fn stop(&mut self) -> Result<String, String> {
            Err("Audio capture is supported on Windows only".into())
        }
        pub fn discard(&mut self) -> Result<(), String> {
            Ok(())
        }
    }
    pub fn capture_camera_jpeg() -> Result<Vec<u8>, String> {
        Err("Camera capture is supported on Windows only".into())
    }
    pub fn capture_screen_jpeg() -> Result<Vec<u8>, String> {
        Err("Screen capture is supported on Windows only".into())
    }
    pub fn list_input_devices() -> Result<Vec<InputDevice>, String> {
        Ok(vec![InputDevice {
            id: "default".into(),
            name: "System Default".into(),
            is_default: true,
        }])
    }
}

pub use windows_capture::{
    capture_camera_jpeg, capture_screen_jpeg, list_input_devices, MicCapture,
};
