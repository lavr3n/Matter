//! Owner-checked, on-demand download. Microsoft sign-in stays in the upstream launcher.
//! Only the public device prompt is shown in the UI, never token or session data.
use crate::locale::pick;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, Read, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::Sender,
    },
    time::Duration,
};
type Result<T> = std::result::Result<T, String>;
const CLI: &str = "https://github.com/horizon-rust/horizon/releases/download/launcher%400.2.110/horizon-launcher-windows-x64.zip";
const CLI_ZIP: &str = "7fee5bb42751653da2b6334171cdb6bc9ec551aaa0e60493d8a4446b024b2f92";
const CLI_SHA: &str = "4fa633631efbe21919f08ef38f763fcaf2471095a2f4fc1227d3b8060cdc4d3c";
const JAR: &str =
    "https://piston-data.mojang.com/v1/objects/c51ee711a01fe08367403248f57ab6be85b372ac/client.jar";
const INDEX: &str =
    "https://piston-meta.mojang.com/v1/packages/0ce67b61b37acccf33b9851b92095c2b8343f9a9/36.json";
const JAR_SHA: &str = "32a48281531d930e37901a7dda4bfa945f4ad92cbd3bd00308bfcc63a52809a1";
const INDEX_SHA: &str = "f5359d2cfc662ba0683ceeffc92a7d23ceaaa31ab4cf59cb2c6b7d8ca2ec8698";
pub enum Event {
    Line(String),
    Assets(usize, usize),
    Installing,
    Prompt(Option<String>),
}
#[derive(Clone)]
pub struct Job {
    pub tx: Sender<Event>,
    pub stop: Arc<AtomicBool>,
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn digest(data: &[u8], hash: &str) -> bool {
    if hash.len() == 40 {
        format!("{:x}", Sha1::digest(data)) == hash
    } else {
        format!("{:x}", Sha256::digest(data)) == hash
    }
}
fn commit(file: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(err)?
    }
    let tmp = file.with_extension(format!("{}.part", std::process::id()));
    let mut f = fs::File::create(&tmp).map_err(err)?;
    f.write_all(data).map_err(err)?;
    drop(f);
    fs::rename(tmp, file).map_err(err)
}
impl Job {
    fn line(&self, s: impl Into<String>) {
        let _ = self.tx.send(Event::Line(s.into()));
    }
    fn check(&self) -> Result<()> {
        if self.stop.load(Ordering::Relaxed) {
            Err(pick("Download cancelled", "Загрузка отменена").into())
        } else {
            Ok(())
        }
    }
    fn fetch(
        &self,
        agent: &ureq::Agent,
        url: &str,
        path: &Path,
        sha: &str,
        size: usize,
        caption: &str,
    ) -> Result<()> {
        self.check()?;
        if fs::metadata(path).is_ok_and(|m| m.len() == size as u64)
            && fs::read(path).is_ok_and(|b| digest(&b, sha))
        {
            return Ok(());
        }
        let mut last = String::new();
        for attempt in 0..3 {
            self.check()?;
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(600 * attempt));
            }
            let request = || -> Result<Vec<u8>> {
                let response = agent.get(url).call().map_err(|e| match e {
                    ureq::Error::Status(code, _) => format!("HTTP {code}"),
                    _ => pick("Network error", "Ошибка сети").into(),
                })?;
                let mut stream = response.into_reader().take(size as u64 + 1);
                let mut buf = [0u8; 65536];
                let mut bytes = Vec::with_capacity(size);
                let mut last = 0;
                loop {
                    self.check()?;
                    let n = stream.read(&mut buf).map_err(err)?;
                    if n == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&buf[..n]);
                    if !caption.is_empty()
                        && (bytes.len() - last >= 2_000_000 || bytes.len() == size)
                    {
                        last = bytes.len();
                        self.line(format!(
                            "{caption}   {:.1} / {:.1} MB",
                            last as f64 / 1e6,
                            size as f64 / 1e6
                        ));
                    }
                }
                if bytes.len() != size || !digest(&bytes, sha) {
                    return Err(pick("Invalid download", "Файл повреждён").into());
                }
                Ok(bytes)
            };
            match request() {
                Ok(bytes) => return commit(path, &bytes),
                Err(e) => last = e,
            }
        }
        Err(format!(
            "{} — {last}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ))
    }
    fn authorize(&self, root: &Path, agent: &ureq::Agent) -> Result<()> {
        self.line(pick(
            "Checking the Horizon sign-in helper…",
            "Проверка модуля входа Horizon…",
        ));
        let dir = root.join("play/account");
        fs::create_dir_all(root.join("play/tmp")).map_err(err)?;
        fs::create_dir_all(&dir).map_err(err)?;
        let exe = dir.join("horizon-launcher.exe");
        if !crate::bundle::valid(&exe, CLI_SHA) {
            let file = dir.join("helper.zip");
            self.fetch(agent, CLI, &file, CLI_ZIP, 28193281, "Horizon")?;
            let mut archive =
                zip::ZipArchive::new(fs::File::open(file).map_err(err)?).map_err(err)?;
            let mut bytes = Vec::new();
            archive
                .by_name("horizon-launcher.exe")
                .map_err(err)?
                .take(85678593)
                .read_to_end(&mut bytes)
                .map_err(err)?;
            if !digest(&bytes, CLI_SHA) {
                return Err("Invalid helper".into());
            }
            commit(&exe, &bytes)?;
        }
        let cmd = || {
            let mut c = Command::new(&exe);
            c.current_dir(&dir)
                .env("HORIZON_LAUNCHER_HOME", dir.join("data"))
                .env("HORIZON_LAUNCHER_NO_SELF_UPDATE", "1")
                .env("TEMP", root.join("play/tmp"))
                .env("TMP", root.join("play/tmp"))
                .env_remove("HORIZON_MSA_CLIENT_ID")
                .creation_flags(0x08000000)
                .stdin(Stdio::null());
            c
        };
        let owner = || -> Result<bool> {
            let list = cmd()
                .args(["--json", "account", "list"])
                .output()
                .map_err(err)?;
            if !list.status.success() {
                return Err(pick(
                    "Could not start the Horizon account helper.",
                    "Не удалось запустить модуль входа Horizon.",
                )
                .into());
            }
            let info: serde_json::Value = serde_json::from_slice(&list.stdout)
                .map_err(|_| pick("Account check failed", "Ошибка проверки аккаунта"))?;
            if info["sign_in_configured"] == false {
                return Err(pick(
                    "Microsoft sign-in is unavailable. Import a local Minecraft installation.",
                    "Вход Microsoft недоступен. Используй установленную копию Minecraft.",
                )
                .into());
            }
            let Some(uuid) = info["accounts"]
                .as_array()
                .and_then(|arr| arr.iter().find(|v| v["selected"] == true))
                .and_then(|v| v["uuid"].as_str())
            else {
                return Ok(false);
            };
            if info["owner"] != true
                || uuid.is_empty()
                || !uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
            {
                return Ok(false);
            }
            let refreshed = cmd()
                .args(["account", "refresh", uuid])
                .output()
                .map_err(err)?;
            Ok(refreshed.status.success())
        };
        if owner()? {
            return self.check();
        }
        self.check()?;
        self.line(pick(
            "Sign in to Microsoft via Horizon with an account that owns Java Edition.",
            "Войди в Microsoft через Horizon с аккаунтом владельца Java Edition.",
        ));
        let mut child = cmd()
            .args(["account", "sign-in"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(err)?;
        let stderr = child.stderr.take().ok_or("Sign-in unavailable")?;
        let tx = self.tx.clone();
        let reader = std::thread::spawn(move || {
            for line in io::BufReader::new(stderr).lines().map_while(|r| r.ok()) {
                if let Some(code) = line
                    .strip_prefix("To sign in, open ")
                    .and_then(|s| s.split_once(" and enter the code "))
                    .map(|v| v.1)
                    && (6..=16).contains(&code.len())
                    && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    let _ = tx.send(Event::Prompt(Some(code.to_owned())));
                }
            }
        });
        let start = std::time::Instant::now();
        let success = loop {
            if let Some(status) = child.try_wait().map_err(err)? {
                break status.success();
            }
            if self.check().is_err() || start.elapsed().as_secs() > 900 {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let _ = reader.join();
        let _ = self.tx.send(Event::Prompt(None));
        self.check()?;
        if !success || !owner()? {
            return Err(pick("Could not verify Java Edition ownership. Retry or import your installation.","Нет подтверждения лицензии Java Edition. Повтори вход или используй свою установку.").into());
        }
        Ok(())
    }
    pub fn download(&self, root: &Path) -> Result<()> {
        let agent = ureq::AgentBuilder::new()
            .https_only(true)
            .user_agent("Matter-Launcher/0.1.4")
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(35))
            .build();
        self.authorize(root, &agent)?;
        self.line(pick(
            "License verified. Downloading Minecraft 26.4.1…",
            "Лицензия подтверждена. Загрузка Minecraft 26.4.1…",
        ));
        let home = root.join("play/downloads");
        let index = home.join("assets/indexes/36.json");
        self.fetch(&agent, INDEX, &index, INDEX_SHA, 626816, "Index")?;
        self.fetch(
            &agent,
            JAR,
            &home.join("versions/26.4.1/26.4.1.jar"),
            JAR_SHA,
            42629497,
            "Minecraft",
        )?;
        let data: serde_json::Value =
            serde_json::from_slice(&fs::read(index).map_err(err)?).map_err(err)?;
        let mut files = BTreeMap::new();
        for entry in data["objects"].as_object().ok_or("Missing index")?.values() {
            let hash = entry["hash"].as_str().ok_or("Missing hash")?;
            if hash.len() != 40 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
                return Err("Bad object id".into());
            }
            files.insert(hash, entry["size"].as_u64().ok_or("Missing size")? as usize);
        }
        let files: Vec<_> = files.into_iter().collect();
        let total = files.len();
        if total == 0 {
            return Err("Empty asset index".into());
        }
        let _ = self.tx.send(Event::Assets(0, total));
        let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let failed = AtomicBool::new(false);
        let folder = home.join("assets/objects");
        std::thread::scope(|scope| -> Result<()> {
            let mut workers = Vec::new();
            for _ in 0..6 {
                workers.push(scope.spawn(|| -> Result<()> {
                    while !failed.load(Ordering::Relaxed) {
                        self.check()?;
                        let Some(&(hash, size)) = files.get(next.fetch_add(1, Ordering::Relaxed))
                        else {
                            break;
                        };
                        let path = format!("{}/{hash}", &hash[..2]);
                        if let Err(e) = self.fetch(
                            &agent,
                            &format!("https://resources.download.minecraft.net/{path}"),
                            &folder.join(&path),
                            hash,
                            size,
                            "",
                        ) {
                            failed.store(true, Ordering::Relaxed);
                            return Err(e);
                        }
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if n == 1 || n % 8 == 0 || n == total {
                            let _ = self.tx.send(Event::Assets(n, total));
                        }
                        if n == 1 || n % 64 == 0 || n == total {
                            self.line(format!(
                                "{} {n}/{total} · {}%",
                                pick("Assets", "Ресурсы"),
                                100 * n / total
                            ))
                        }
                    }
                    Ok(())
                }));
            }
            for worker in workers {
                worker.join().map_err(|_| "Worker error")??
            }
            Ok(())
        })?;
        self.check()?;
        let _ = self.tx.send(Event::Installing);
        self.line(pick("Importing resources…", "Импорт ресурсов…"));
        commit(&home.join("complete-26.4.1"), INDEX_SHA.as_bytes())?;
        crate::bundle::prepare(root)?;
        self.line(pick("Ready to play.", "Можно играть."));
        Ok(())
    }
}
