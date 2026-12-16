use image::RgbaImage;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};

pub struct File {
    ffmpeg: Child,
    /// What ffmpeg says went wrong, read as it comes so that its pipe never fills up.
    errors: Option<std::thread::JoinHandle<String>>,
}

impl File {
    pub fn create(path: &Path, w: u32, h: u32, per_second: u32) -> Result<Self, String> {
        let mut ffmpeg = Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
            ])
            .args(["-s", &format!("{w}x{h}"), "-r", &per_second.to_string()])
            .args([
                "-i",
                "-",
                "-vf",
                "scale=out_color_matrix=bt709:out_range=tv",
            ])
            .args(["-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709"])
            .args(["-color_trc", "bt709", "-movflags", "+faststart"])
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| "videos need ffmpeg. Install it, or save a GIF".to_owned())?;
        let mut stderr = ffmpeg.stderr.take();
        let errors = std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(stderr) = &mut stderr {
                let _ = std::io::Read::read_to_string(stderr, &mut text);
            }
            text
        });
        Ok(Self {
            ffmpeg,
            errors: Some(errors),
        })
    }

    pub fn add(&mut self, frame: &RgbaImage) -> Result<(), String> {
        let input = self.ffmpeg.stdin.as_mut().ok_or("ffmpeg is gone")?;
        input
            .write_all(frame.as_raw())
            .map_err(|e| format!("ffmpeg stopped: {e}"))
    }

    pub fn finish(mut self) -> Result<(), String> {
        drop(self.ffmpeg.stdin.take());
        let status = self.ffmpeg.wait();
        let errors = self.errors.take().and_then(|e| e.join().ok());
        let errors = errors.unwrap_or_default();
        match status {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => match errors.lines().map(str::trim).rfind(|l| !l.is_empty()) {
                Some(said) => Err(format!("ffmpeg ended with {status}: {said}")),
                None => Err(format!("ffmpeg ended with {status}")),
            },
            Err(e) => Err(e.to_string()),
        }
    }
}

impl Drop for File {
    fn drop(&mut self) {
        // Does nothing if it has ended.
        let _ = self.ffmpeg.kill();
        let _ = self.ffmpeg.wait();
    }
}
