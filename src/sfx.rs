use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SfxEvent {
    SlideInRight,
    ChainRight,
    SlideOutRight,
    SlideInLeft,
    ChainLeft,
    SlideOutLeft,
    Drop,
    Wrap,
    Complete,
}

#[derive(Clone)]
struct SharedBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slice()
    }
}

pub struct SfxPlayer {
    _stream: Option<rodio::OutputStream>,
    handle: Option<rodio::OutputStreamHandle>,
    buffers: HashMap<SfxEvent, Arc<Vec<u8>>>,
    volume: f32,
}

impl SfxPlayer {
    pub fn disabled() -> Self {
        Self {
            _stream: None,
            handle: None,
            buffers: HashMap::new(),
            volume: 0.0,
        }
    }

    pub fn from_dir(dir: Option<&Path>, enabled: bool, volume: f32) -> Self {
        if !enabled {
            return Self::disabled();
        }
        let Some(dir) = dir else {
            return Self::disabled();
        };
        if !dir.is_dir() {
            return Self::disabled();
        }

        let mut buffers = HashMap::new();
        let candidates: [(SfxEvent, &[&str]); 9] = [
            (
                SfxEvent::SlideInRight,
                &[
                    "0032 SE_CRANE_SLIDE_TO_RIGHT_IN_LEFT.wav",
                    "SE_CRANE_SLIDE_TO_RIGHT_IN_LEFT.wav",
                    "slide_in_right.wav",
                    "slide.wav",
                ],
            ),
            (
                SfxEvent::ChainRight,
                &[
                    "0033 SE_CRANE_SLIDE_TO_RIGHT_IN_CENTER.wav",
                    "SE_CRANE_SLIDE_TO_RIGHT_IN_CENTER.wav",
                    "chain_right.wav",
                    "chain.wav",
                ],
            ),
            (
                SfxEvent::SlideOutRight,
                &[
                    "0034 SE_CRANE_SLIDE_TO_RIGHT_IN_RIGHT.wav",
                    "SE_CRANE_SLIDE_TO_RIGHT_IN_RIGHT.wav",
                    "slide_out_right.wav",
                    "slide.wav",
                ],
            ),
            (
                SfxEvent::SlideInLeft,
                &[
                    "0035 SE_CRANE_SLIDE_TO_LEFT_IN_RIGHT.wav",
                    "SE_CRANE_SLIDE_TO_LEFT_IN_RIGHT.wav",
                    "slide_in_left.wav",
                    "slide.wav",
                ],
            ),
            (
                SfxEvent::ChainLeft,
                &[
                    "0036 SE_CRANE_SLIDE_TO_LEFT_IN_CENTER.wav",
                    "SE_CRANE_SLIDE_TO_LEFT_IN_CENTER.wav",
                    "chain_left.wav",
                    "chain.wav",
                ],
            ),
            (
                SfxEvent::SlideOutLeft,
                &[
                    "0037 SE_CRANE_SLIDE_TO_LEFT_IN_LEFT.wav",
                    "SE_CRANE_SLIDE_TO_LEFT_IN_LEFT.wav",
                    "slide_out_left.wav",
                    "slide.wav",
                ],
            ),
            (
                SfxEvent::Drop,
                &["0043 SE_CANDY_DROP.wav", "SE_CANDY_DROP.wav", "drop.wav"],
            ),
            (
                SfxEvent::Wrap,
                &["0044 SE_WRAPPING.wav", "SE_WRAPPING.wav", "wrap.wav"],
            ),
            (
                SfxEvent::Complete,
                &[
                    "0045 SE_DOWNLOAD_COMPLETE.wav",
                    "SE_DOWNLOAD_COMPLETE.wav",
                    "complete.wav",
                ],
            ),
        ];

        for (ev, names) in candidates {
            for name in names {
                let p = dir.join(name);
                if p.is_file() {
                    if let Ok(bytes) = fs::read(&p) {
                        buffers.insert(ev, Arc::new(bytes));
                        break;
                    }
                }
            }
        }

        if buffers.is_empty() {
            return Self::disabled();
        }

        match rodio::OutputStream::try_default() {
            Ok((stream, handle)) => Self {
                _stream: Some(stream),
                handle: Some(handle),
                buffers,
                volume: volume.clamp(0.0, 1.0),
            },
            Err(_) => Self::disabled(),
        }
    }

    pub fn play(&self, event: SfxEvent) {
        let (Some(handle), Some(bytes)) = (&self.handle, self.buffers.get(&event)) else {
            return;
        };
        if self.volume <= 0.001 {
            return;
        }
        let cursor = Cursor::new(SharedBytes(Arc::clone(bytes)));
        if let Ok(source) = rodio::Decoder::new(cursor) {
            if let Ok(sink) = rodio::Sink::try_new(handle) {
                sink.set_volume(self.volume);
                sink.append(source);
                sink.detach();
            }
        }
    }
}
