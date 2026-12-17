use base64::Engine;
use netin::{Server, serve};
use std::path::PathBuf;
fn fresh() -> [u8; 32] {
    let mut k = [0; 32];
    getrandom::fill(&mut k).unwrap();
    k
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let home = PathBuf::from(std::env::var_os("NETIN_HOME").unwrap_or_else(|| ".netin".into()));
    let conf = home.join("private");
    std::fs::create_dir_all(&conf)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&conf, std::fs::Permissions::from_mode(0o700))?;
    }
    let keyfile = conf.join("dev-key");
    if !keyfile.try_exists()? {
        std::fs::write(&keyfile, fresh())?
    }
    let key = std::fs::read(keyfile)?
        .try_into()
        .map_err(|_| std::io::Error::other("dev-key"))?;
    let setup = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(fresh());
    let bin = std::env::current_exe()?.parent().unwrap().join("providers");
    let server = Server::open(
        conf.clone(),
        home.join("shared"),
        bin,
        key,
        setup.clone(),
        String::new(),
    )?;
    if !conf.join("netin.bin").exists() {
        println!("首次初始化链接，请勿分享 http://127.0.0.1:17787/#setup={setup}")
    } else {
        println!("http://127.0.0.1:17787/")
    }
    serve(server).await
}
