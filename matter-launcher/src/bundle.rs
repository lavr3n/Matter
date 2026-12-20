use flate2::read::GzDecoder;
use sha2::{Digest,Sha256};
use std::{fs,io,path::{Path,PathBuf},process::Command};
use std::os::windows::process::CommandExt;

const ID: &str = include_str!("../../bundle/horizon-client.exe.sha");
pub fn client(root: &Path) -> PathBuf {
    root.join("play/bin").join(&ID[..16]).join("horizon-client.exe")
}
fn valid(path: &Path, hash: &str) -> bool {
    let Ok(mut f) = fs::File::open(path) else { return false };
    let mut h = Sha256::new();
    io::copy(&mut f, &mut h).is_ok() && format!("{:x}",h.finalize()) == hash
}
fn install(path: &Path, packed: &[u8], hash: &str) -> io::Result<()> {
    if valid(path,hash) {return Ok(())}
    let tmp = path.with_extension(format!("{}.part",std::process::id()));
    let mut file = fs::File::create(&tmp)?;
    io::copy(&mut GzDecoder::new(packed),&mut file)?;
    drop(file);
    if !valid(&tmp,hash) {return Err(io::Error::other(crate::locale::pick("Damaged Matter file", "Повреждён файл Matter")))}
    fs::rename(tmp,path)
}
pub fn prepare(root: &Path) -> Result<(),String> {
    let bin = client(root);
    let dir = bin.parent().unwrap();
    let tmp = root.join("play/tmp");
    let fail = |e:io::Error| localized!("Preparing Matter: {e}", "Подготовка Matter: {e}");
    fs::create_dir_all(dir).map_err(fail)?;
    fs::create_dir_all(&tmp).map_err(fail)?;
    install(&bin,include_bytes!("../../bundle/horizon-client.exe.gz"),ID).map_err(fail)?;
    let out = root.join("horizon/.local/horizon-client/26.4.1");
    if out.join("horizon-resources.json").is_file() && out.join("assets/minecraft/textures/gui/title/minecraft.png").is_file() { return Ok(()) }
    let jar = "versions/26.4.1/26.4.1.jar";
    let index = "assets/indexes/36.json";
    let mc = [std::env::var_os("HORIZON_MINECRAFT_DIR").map(PathBuf::from),Some(root.join("minecraft")),
        root.parent().map(|p|p.join(".minecraft")),std::env::var_os("APPDATA").map(|p|PathBuf::from(p).join(".minecraft"))]
        .into_iter().flatten().find(|p|p.join(jar).is_file() && p.join(index).is_file())
        .ok_or(crate::locale::pick("Run Minecraft Java 26.4.1 once, then reopen Matter", "Запусти Minecraft Java 26.4.1 один раз и открой Matter заново"))?;
    let helper = dir.join("horizon-prepare.exe");
    install(&helper,include_bytes!("../../bundle/horizon-prepare.exe.gz"),include_str!("../../bundle/horizon-prepare.exe.sha")).map_err(fail)?;
    let facts = dir.join("facts.zip");
    fs::write(&facts,include_bytes!("../../bundle/facts.zip")).map_err(fail)?;
    fs::create_dir_all(&out).map_err(fail)?;
    let result=Command::new(helper).current_dir(dir).env("TMP",&tmp).env("TEMP",&tmp)
        .arg("assemble").arg("--root").arg(root.join("horizon")).arg("--facts").arg(facts)
        .arg("--client-jar").arg(mc.join(jar)).arg("--asset-index").arg(mc.join(index))
        .arg("--output").arg(out).creation_flags(0x08000000).output().map_err(fail)?;
    if !result.status.success() {
        let _ = fs::write(root.join("play/prepare.log"),[result.stdout,result.stderr].concat());
        return Err(crate::locale::pick("Minecraft 26.4.1 import failed. See play/prepare.log", "Ошибка импорта Minecraft 26.4.1. См. play/prepare.log").into());
    }
    Ok(())
}
