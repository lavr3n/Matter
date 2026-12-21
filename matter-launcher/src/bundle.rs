use flate2::read::GzDecoder;
use sha2::{Digest,Sha256};
use std::{fs,io,path::{Path,PathBuf},process::Command};
use std::os::windows::process::CommandExt;

const ID: &str = include_str!("../../bundle/horizon-client.exe.sha");
pub fn client(root: &Path) -> PathBuf {
    root.join("play/bin").join(&ID[..16]).join("horizon-client.exe")
}
// Keep the two halves of the GPU buffer layout together for every launcher build.
const SOLVER: &[u8] = include_bytes!("../../matter-gpu/src/solver.wgsl");
const LIQUID: &[u8] = include_bytes!("../../horizon/crates/horizon-client-render/src/matter_liquid.wgsl");
pub fn shaders(root: &Path) -> PathBuf {
    let id = Sha256::new().chain_update(SOLVER).chain_update(LIQUID).finalize();
    client(root).parent().unwrap().join(format!("fluid-{:x}", id))
}
fn install_shaders(root: &Path) -> io::Result<()> {
    let dir = shaders(root);
    fs::create_dir_all(&dir)?;
    for (name, source) in [("solver.wgsl", SOLVER), ("liquid.wgsl", LIQUID)] {
        let path = dir.join(name);
        if fs::read(&path).is_ok_and(|data| data == source) { continue; }
        let tmp = path.with_extension(format!("{}.part", std::process::id()));
        fs::write(&tmp, source)?;
        fs::rename(tmp, path)?;
    }
    Ok(())
}
pub fn prepared(out:&Path)->bool {
    ["horizon-prepare.json", "horizon-resources.json", "assets/minecraft/textures/gui/title/minecraft.png"].iter().all(|f|out.join(f).is_file())
}
pub(crate) fn valid(path: &Path, hash: &str) -> bool {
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
    install_shaders(root).map_err(fail)?;
    let out = root.join("horizon/.local/horizon-client/26.4.1");
    if prepared(&out) { return Ok(()) }
    let jar = "versions/26.4.1/26.4.1.jar";
    let index = "assets/indexes/36.json";
    let downloaded=root.join("play/downloads");
    let mc = [downloaded.join("complete-26.4.1").is_file().then_some(downloaded), std::env::var_os("HORIZON_MINECRAFT_DIR").map(PathBuf::from),Some(root.join("minecraft")),
        root.parent().map(|p|p.join(".minecraft")),std::env::var_os("APPDATA").map(|p|PathBuf::from(p).join(".minecraft"))]
        .into_iter().flatten().find(|p|p.join(jar).is_file() && p.join(index).is_file())
        .ok_or(crate::locale::pick("Minecraft 26.4.1 requires a Microsoft account that owns Java Edition.", "Для загрузки нужен аккаунт Microsoft с лицензией Minecraft Java Edition."))?;
    let helper = dir.join("horizon-prepare.exe");
    install(&helper,include_bytes!("../../bundle/horizon-prepare.exe.gz"),include_str!("../../bundle/horizon-prepare.exe.sha")).map_err(fail)?;
    let facts = dir.join("facts.zip");
    fs::write(&facts,include_bytes!("../../bundle/facts.zip")).map_err(fail)?;
    fs::create_dir_all(&out).map_err(fail)?;
    let result=Command::new(helper).current_dir(dir).env("TMP",&tmp).env("TEMP",&tmp)
        .arg("assemble").arg("--root").arg(root.join("horizon")).arg("--facts").arg(facts)
        .arg("--client-jar").arg(mc.join(jar)).arg("--asset-index").arg(mc.join(index))
        .arg("--output").arg(&out).creation_flags(0x08000000).output().map_err(fail)?;
    if !result.status.success() || !prepared(&out) {
        let _ = fs::write(root.join("play/prepare.log"),[result.stdout,result.stderr].concat());
        return Err(crate::locale::pick("Minecraft 26.4.1 import failed. See play/prepare.log", "Ошибка импорта Minecraft 26.4.1. См. play/prepare.log").into());
    }
    Ok(())
}
