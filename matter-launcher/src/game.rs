//! The game's files beside the launcher, its settings, and the running game.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::SystemTime;

pub struct Game {
    pub(crate) lab: PathBuf,
    pub preparing: bool,
    child: Option<Child>,
    pub since: Option<std::time::Instant>,
    /// What went wrong last, for the player to read.
    pub trouble: Option<String>,
}

pub struct World {
    pub folder: String,
    pub played: SystemTime,
}

impl Game {
    /// The folder the launcher lies in, or the first one above it that holds the game.
    pub fn find() -> Self {
        let exe = std::env::current_exe().unwrap_or_default();
        let dir = exe.parent().unwrap_or(Path::new("."));
        let existing = |p: &Path| {
            let res = p.join("horizon/.local/horizon-client/26.4.1");
            res.join("horizon-resources.json").is_file()
                && res.join("assets/minecraft/textures/gui/title/minecraft.png").is_file()
        };
        let lab = if existing(dir) {
            dir.to_owned()
        } else if let Some(path) = std::env::var_os("MATTER_HOME").map(PathBuf::from).filter(|p|p.is_absolute()) {
            path
        } else if let Some(path) = fs::read_to_string("W:/Matter/home.txt").ok()
            .map(|s|PathBuf::from(s.trim())).filter(|p|p.starts_with("W:/") && existing(p)) {
            path
        } else {
            dir.join("Matter")
        };
        Self { lab, preparing: false, child: None, since: None, trouble: None }
    }
    fn program(&self) -> PathBuf {
        crate::bundle::client(&self.lab)
    }
    fn resources(&self) -> PathBuf {
        self.lab.join("horizon/.local/horizon-client/26.4.1")
    }
    /// The title as the player's own Minecraft has it.
    pub fn title(&self) -> PathBuf {
        self.resources().join("assets/minecraft/textures/gui/title/minecraft.png")
    }
    pub fn home(&self) -> PathBuf {
        self.lab.join("play/home")
    }
    fn newest(&self) -> Option<SystemTime> {
        [self.program()].iter().filter_map(|p| fs::metadata(p).ok()?.modified().ok()).max()
    }
    /// When the game that Play starts was built.
    pub fn build_age(&self) -> Option<std::time::Duration> {
        SystemTime::now().duration_since(self.newest()?).ok()
    }
    /// What keeps the game from starting, if anything.
    pub fn missing(&self) -> Option<&'static str> {
        if self.preparing { return Some(crate::locale::pick("Preparing Matter files…", "Подготовка файлов Matter…")); }
        if self.newest().is_none() {
            return Some(crate::locale::pick("Could not extract the game client", "Не удалось распаковать клиент"));
        }
        (!self.resources().join("horizon-resources.json").is_file()).then_some(crate::locale::pick("Missing Minecraft 26.4.1 resources", "Нет ресурсов Minecraft 26.4.1"))
    }
    pub fn running(&mut self) -> bool {
        let Some(child) = &mut self.child else { return false };
        match child.try_wait() {
            Ok(None) => return true,
            Ok(Some(status)) if !status.success() => {
                self.trouble = Some(localized!("Game exited with an error ({status}). See console.", "Игра закрылась с ошибкой ({status}). Подробности в консоли."));
            }
            Ok(Some(_)) => {}
            Err(e) => self.trouble = Some(localized!("Cannot read game status: {e}", "Не вижу, что с игрой: {e}")),
        }
        (self.child, self.since) = (None, None);
        false
    }
    pub fn start(&mut self, world: Option<&str>) {
        self.trouble = None;
        if self.setting("options.txt","lang").is_none() { self.set("options.txt","lang","en_us"); }
        match self.try_start(world) {
            Ok(child) => (self.child, self.since) = (Some(child), Some(std::time::Instant::now())),
            Err(e) => self.trouble = Some(localized!("Launch failed: {e}", "Не запустилась: {e}")),
        }
    }
    fn try_start(&self, world: Option<&str>) -> std::io::Result<Child> {
        let play = self.lab.join("play");
        for d in ["bin", "home", "data", "config", "tmp"] {
            fs::create_dir_all(play.join(d))?;
        }
        let log = fs::File::create(play.join("game.log"))?;
        let mut command = Command::new(self.program());
        command.arg("--resources").arg(self.resources());
        if let Some(world) = world {
            command.arg("--world").arg(world);
        }
        command
            .current_dir(self.home())
            .env("HORIZON_HOME", self.home())
            .env("XDG_DATA_HOME", play.join("data"))
            .env("XDG_CONFIG_HOME", play.join("config"))
            .env("HORIZON_LAUNCHER_NO_SELF_UPDATE", "1")
            .env("TEMP", play.join("tmp"))
            .env("TMP", play.join("tmp"))
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console
        command.spawn()
    }
    pub fn worlds(&self) -> Vec<World> {
        let mut all: Vec<World> = fs::read_dir(self.home().join("saves"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let played = fs::metadata(e.path().join("level.dat")).ok()?.modified().ok()?;
                Some(World { folder: e.file_name().into_string().ok()?, played })
            })
            .collect();
        all.sort_by_key(|w| std::cmp::Reverse(w.played));
        all
    }
    /// The newest pictures the player took, newest first.
    pub fn pictures(&self, most: usize) -> Vec<PathBuf> {
        let mut all: Vec<(SystemTime, PathBuf)> = fs::read_dir(self.home().join("screenshots"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        all.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
        all.into_iter().take(most).map(|(_, p)| p).collect()
    }
    /// The end of the game's log.
    pub fn log(&self) -> Vec<String> {
        use std::io::{Read, Seek, SeekFrom};
        let read = || -> std::io::Result<Vec<u8>> {
            let mut f = fs::File::open(self.lab.join("play/game.log"))?;
            let size = f.metadata()?.len();
            f.seek(SeekFrom::Start(size.saturating_sub(24_000)))?;
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes)?;
            Ok(bytes)
        };
        let text = read().unwrap_or_default();
        String::from_utf8_lossy(&text).lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect()
    }
    pub fn open(&self, folder: &Path) {
        let _ = fs::create_dir_all(folder);
        let _ = Command::new("explorer").arg(folder).spawn();
    }

    pub fn setting(&self, file: &str, key: &str) -> Option<String> {
        let text = fs::read_to_string(self.home().join(file)).ok()?;
        text.lines().find_map(|l| Some(l.strip_prefix(key)?.strip_prefix(':')?.trim().to_owned()))
    }
    /// Changes one line and keeps every other. The game writes these files as it closes, so only
    /// while it is closed.
    pub fn set(&mut self, file: &str, key: &str, value: &str) {
        let path = self.home().join(file);
        let mut lines: Vec<String> = fs::read_to_string(&path).unwrap_or_default().lines().map(str::to_owned).collect();
        let line = format!("{key}:{value}");
        match lines.iter_mut().find(|l| l.strip_prefix(key).is_some_and(|r| r.starts_with(':'))) {
            Some(l) => *l = line,
            None => lines.push(line),
        }
        let write = || {
            fs::create_dir_all(self.home())?;
            let new = path.with_extension("txt.new");
            fs::write(&new, lines.join("\n") + "\n")?;
            fs::rename(new, &path)
        };
        if let Err(e) = write() {
            self.trouble = Some(localized!("Could not save setting: {e}", "Настройка не сохранилась: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_changes_its_own_line_only() {
        let lab = std::env::temp_dir().join(format!("matter-launcher-{}", std::process::id()));
        let mut g = Game { lab: lab.clone(), preparing: false, child: None, since: None, trouble: None };
        fs::create_dir_all(g.home()).unwrap();
        fs::write(g.home().join("options.txt"), "maxFps:260\nmaxFpsOther:1\nlang:ru_ru\n").unwrap();
        g.set("options.txt", "maxFps", "120");
        g.set("options.txt", "renderDistance", "16");
        assert_eq!(fs::read_to_string(g.home().join("options.txt")).unwrap(), "maxFps:120\nmaxFpsOther:1\nlang:ru_ru\nrenderDistance:16\n");
        assert_eq!(g.setting("options.txt", "maxFps").as_deref(), Some("120"));
        assert_eq!(g.setting("options.txt", "max"), None);
        assert!(g.trouble.is_none() && g.missing().is_some());
        fs::remove_dir_all(lab).unwrap();
    }
}
