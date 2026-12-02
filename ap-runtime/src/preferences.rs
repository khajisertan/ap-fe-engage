//! Small connection preferences, separate from receipt authority.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub server: String,
    pub slot: String,
    #[serde(default)]
    pub password: Option<String>,
    pub trusted_ca_der: Option<String>,
}
pub fn load(path: &Path) -> io::Result<Preferences> {
    let mut bytes = vec![];
    fs::File::open(path)?.take(16385).read_to_end(&mut bytes)?;
    if bytes.len() > 16384 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "preferences_too_large",
        ));
    }
    Ok(serde_json::from_slice(&bytes)?)
}
pub fn save(path: &Path, value: &Preferences) -> io::Result<()> {
    let body = serde_json::to_vec_pretty(value)?;
    if body.len() > 16384 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "preferences_too_large",
        ));
    }
    // Switch rename cannot replace an existing destination. Preferences may be
    // rewritten directly: a partial write falls back to defaults, never receipts.
    let mut file = fs::File::create(path)?;
    file.write_all(&body)?;
    file.sync_all()
}

// Only authenticated bindings may create this association; endpoint is not identity.
pub fn profile_path(root:&Path,identity:&str)->io::Result<std::path::PathBuf>{
 if identity.len()!=64||!identity.bytes().all(|b|b.is_ascii_hexdigit()){return Err(io::Error::new(io::ErrorKind::InvalidInput,"profile_identity_invalid"));}
 Ok(root.join("connection-profiles").join(format!("{identity}.json")))
}
pub fn remember(root:&Path,identity:&str,value:&Preferences)->io::Result<()>{
 let path=profile_path(root,identity)?;fs::create_dir_all(path.parent().unwrap())?;save(&path,value)
}
pub fn associated(root:&Path,identity:&str)->io::Result<Preferences>{load(&profile_path(root,identity)?)}
