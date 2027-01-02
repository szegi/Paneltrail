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
    /// A WebM file gets VP9, anything else H.264.
    pub fn create(path: &Path, w: u32, h: u32, per_second: u32) -> Result<Self, String> {
        let webm = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("webm"));
        let mut command = Command::new("ffmpeg");
        command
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
            .args(["-colorspace", "bt709", "-color_primaries", "bt709"])
            .args(["-color_trc", "bt709", "-pix_fmt", "yuv420p"]);
        if webm {
            // Constant quality; `-b:v 0` lets the quality alone decide the size.
            command.args(["-c:v", "libvpx-vp9", "-crf", "30", "-b:v", "0"]);
            command.args(["-row-mt", "1", "-deadline", "good", "-cpu-used", "4"]);
        } else {
            command.args(["-c:v", "libx264", "-crf", "18", "-movflags", "+faststart"]);
        }
        let missing = if webm {
            "WebM videos need ffmpeg. Install it, or save an MP4"
        } else {
            "videos need ffmpeg. Install it, or save a GIF"
        };
        // Without its own console window popping up.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let mut ffmpeg = command
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| missing.to_owned())?;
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
        let Err(e) = input.write_all(frame.as_raw()) else {
            return Ok(());
        };
        // It hung up, and has said why.
        self.end()?;
        Err(format!("ffmpeg stopped: {e}"))
    }

    pub fn finish(mut self) -> Result<(), String> {
        self.end()
    }

    fn end(&mut self) -> Result<(), String> {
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
