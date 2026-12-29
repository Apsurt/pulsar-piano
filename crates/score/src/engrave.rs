//! Runs LilyPond.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// Engravings kept on disk.
const KEPT: usize = 60;
/// Even a very long song takes well under this.
const LONGEST: Duration = Duration::from_secs(180);

/// A LilyPond installation, and where what it draws is kept.
pub struct Lilypond {
    program: PathBuf,
    cache: PathBuf,
}

impl Lilypond {
    /// The LilyPond in `folder`, laid out as its own archives unpack. Drawings are kept in `cache`.
    pub fn open(folder: &Path, cache: PathBuf) -> Option<Self> {
        let name = if cfg!(windows) {
            "lilypond.exe"
        } else {
            "lilypond"
        };
        let program = folder.join("bin").join(name);
        program.is_file().then_some(Self { program, cache })
    }

    /// The LilyPond in a `.tar.gz` that came with the app, unpacked into a folder of its own in `home` the
    /// first time. Unpacking keeps the files' dates, which LilyPond goes by to trust its compiled parts.
    pub fn unpack(archive: &Path, home: &Path, cache: PathBuf) -> Result<Self, String> {
        let size = archive
            .metadata()
            .map_err(|_| "This copy of Pulsar came without LilyPond, which draws the sheet music")?
            .len();
        // Another version of the app may bring another archive.
        let folder = home.join(format!("{size:x}"));
        if let Some(ready) = Self::open(&folder, cache.clone()) {
            return Ok(ready);
        }
        let failed = |e: std::io::Error| format!("LilyPond couldn't be unpacked: {e}");
        // Only a finished unpacking gets the folder's name.
        let _ = std::fs::remove_dir_all(home);
        let part = home.join("part");
        std::fs::create_dir_all(&part).map_err(failed)?;
        let file = std::fs::File::open(archive).map_err(failed)?;
        let file = std::io::BufReader::with_capacity(1 << 16, file);
        tar::Archive::new(flate2::bufread::GzDecoder::new(file))
            .unpack(&part)
            .map_err(failed)?;
        let top = std::fs::read_dir(&part)
            .map_err(failed)?
            .flatten()
            .map(|f| f.path())
            .find(|p| p.join("bin").is_dir())
            .ok_or("LilyPond's archive isn't laid out as expected")?;
        std::fs::rename(top, &folder).map_err(failed)?;
        let _ = std::fs::remove_dir_all(&part);
        Self::open(&folder, cache).ok_or_else(|| "LilyPond's archive has no LilyPond in it".into())
    }

    /// Draws LilyPond source as an SVG of one tall page. The same source is only drawn once.
    pub fn engrave(&self, source: &str) -> Result<String, String> {
        let kept = self.cache.join(format!("{:016x}.svg", hash(source)));
        if let Ok(svg) = std::fs::read_to_string(&kept) {
            // Used again, so it's the last to be cleared out.
            if let Ok(file) = std::fs::File::options().append(true).open(&kept) {
                let _ = file.set_modified(SystemTime::now());
            }
            return Ok(svg);
        }
        static RUN: AtomicU32 = AtomicU32::new(0);
        let run = RUN.fetch_add(1, Ordering::Relaxed);
        let work = self
            .cache
            .join(format!("work-{}-{run}", std::process::id()));
        std::fs::create_dir_all(&work)
            .map_err(|e| format!("can't write {}: {e}", work.display()))?;
        let drawn = self.run(source, &work);
        if drawn.is_ok() && std::fs::rename(work.join("score.svg"), &kept).is_ok() {
            clear_old(&self.cache);
        }
        let _ = std::fs::remove_dir_all(&work);
        drawn
    }

    fn run(&self, source: &str, work: &Path) -> Result<String, String> {
        let io = |e: std::io::Error| format!("LilyPond couldn't be run: {e}");
        std::fs::write(work.join("score.ly"), source).map_err(io)?;
        let log = std::fs::File::create(work.join("log.txt")).map_err(io)?;
        let mut command = Command::new(&self.program);
        // Names without folders: LilyPond doesn't get along with every character a user's folder can have.
        command
            .current_dir(work)
            .args(["-dbackend=cairo", "--svg", "-dno-point-and-click"])
            .args(["--loglevel=ERROR", "-o", "score", "score.ly"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window.
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn().map_err(io)?;
        let began = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(io)? {
                break status;
            }
            if began.elapsed() > LONGEST {
                let _ = child.kill();
                let _ = child.wait();
                return Err("LilyPond took too long with this song".into());
            }
            std::thread::sleep(Duration::from_millis(15));
        };
        let svg = std::fs::read_to_string(work.join("score.svg"));
        match svg {
            Ok(svg) if status.success() => Ok(svg),
            _ => {
                let log = std::fs::read_to_string(work.join("log.txt")).unwrap_or_default();
                let why = log
                    .lines()
                    .find(|l| l.contains("error"))
                    .unwrap_or("no output");
                Err(format!("LilyPond couldn't draw this song: {why}"))
            }
        }
    }
}

/// FNV-1a: the same on every build, unlike the standard library's.
pub fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Deletes the engravings not used for longest.
fn clear_old(cache: &Path) {
    let Ok(files) = std::fs::read_dir(cache) else {
        return;
    };
    let mut svgs: Vec<(SystemTime, PathBuf)> = files
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "svg"))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .collect();
    svgs.sort();
    for (_, old) in svgs.iter().rev().skip(KEPT) {
        let _ = std::fs::remove_file(old);
    }
}
